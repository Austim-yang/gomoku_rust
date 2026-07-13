use crate::{
    core::traits::{SearchInfo, SearchLimits, Searcher},
    engine::{alpha_beta::AlphaBetaSearcher, tt::TranspositionTable},
    game::gomoku::{bitboard::GomokuPosition, types::GomokuMove, vcf::GomokuVcfPlanner},
};
use parking_lot::{Condvar, Mutex};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    thread::{self, JoinHandle},
};

pub enum ExecutorEvent {
    SearchInfo(SearchInfo<GomokuMove>),
    BestMove(GomokuMove),
}

pub enum ExecutorCommand {
    Start(GomokuPosition, SearchLimits),
    Stop,
    Quit,
}

pub struct SearchExecutor {
    cmd_tx: Sender<ExecutorCommand>,
    _manager_handle: JoinHandle<()>,
}

#[derive(Clone)]
enum WorkerTask {
    Idle,
    Start(Box<GomokuPosition>, SearchLimits),
    Quit,
}

struct PoolState {
    task: WorkerTask,
    generation: u64,
}

impl SearchExecutor {
    pub fn new(event_tx: Sender<ExecutorEvent>) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();

        let manager_handle = thread::spawn(move || {
            Self::manager_loop(cmd_rx, event_tx);
        });

        Self {
            cmd_tx,
            _manager_handle: manager_handle,
        }
    }

    pub fn start(&self, pos: GomokuPosition, limits: SearchLimits) {
        let _ = self.cmd_tx.send(ExecutorCommand::Start(pos, limits));
    }

    pub fn stop(&self) {
        let _ = self.cmd_tx.send(ExecutorCommand::Stop);
    }

    fn manager_loop(cmd_rx: Receiver<ExecutorCommand>, event_tx: Sender<ExecutorEvent>) {
        let tt = Arc::new(TranspositionTable::<GomokuMove>::new(64));
        let stop_signal = Arc::new(AtomicBool::new(false));
        let global_node_count = Arc::new(AtomicU64::new(0));

        let pool_state = Arc::new(Mutex::new(PoolState {
            task: WorkerTask::Idle,
            generation: 0,
        }));
        let pool_cond = Arc::new(Condvar::new());

        let num_threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .max(1);

        let mut workers = Vec::with_capacity(num_threads);

        for thread_idx in 0..num_threads {
            let tt = tt.clone();
            let stop_signal = stop_signal.clone();
            let node_count = global_node_count.clone();
            let pool_state = pool_state.clone();
            let pool_cond = pool_cond.clone();
            let event_tx = event_tx.clone();

            workers.push(thread::spawn(move || {
                let planner = GomokuVcfPlanner::default();
                let mut searcher = AlphaBetaSearcher::<GomokuPosition, GomokuVcfPlanner>::new(
                    tt,
                    stop_signal,
                    node_count,
                    planner,
                    thread_idx,
                    num_threads,
                );
                let mut last_gen = 0;

                loop {
                    let task = {
                        let mut state = pool_state.lock();
                        pool_cond.wait_while(&mut state, |s| {
                            s.generation == last_gen && !matches!(s.task, WorkerTask::Quit)
                        });
                        last_gen = state.generation;
                        state.task.clone()
                    };

                    match task {
                        WorkerTask::Start(pos, limits) => {
                            if thread_idx == 0 {
                                let tx_clone = event_tx.clone();
                                let best_move = searcher.search(&*pos, limits, |info| {
                                    let _ = tx_clone.send(ExecutorEvent::SearchInfo(info));
                                });
                                let _ = event_tx.send(ExecutorEvent::BestMove(best_move));
                            } else {
                                searcher.search(&pos, limits, |_| {});
                            }
                        }
                        WorkerTask::Quit => break,
                        WorkerTask::Idle => {}
                    }
                }
            }));
        }

        while let Ok(cmd) = cmd_rx.recv() {
            match cmd {
                ExecutorCommand::Start(pos, limits) => {
                    stop_signal.store(false, Ordering::Relaxed);
                    global_node_count.store(0, Ordering::Relaxed);

                    {
                        let mut state = pool_state.lock();
                        state.task = WorkerTask::Start(Box::new(pos), limits);
                        state.generation += 1;
                    }
                    pool_cond.notify_all();
                }
                ExecutorCommand::Stop => {
                    stop_signal.store(true, Ordering::Relaxed);
                }
                ExecutorCommand::Quit => {
                    stop_signal.store(true, Ordering::Relaxed);
                    {
                        let mut state = pool_state.lock();
                        state.task = WorkerTask::Quit;
                        state.generation += 1;
                    }
                    pool_cond.notify_all();
                    break;
                }
            }
        }
        for w in workers {
            let _ = w.join();
        }
    }
}
