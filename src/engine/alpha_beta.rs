use crate::{
    core::traits::{
        GameStatus, Indexable, Move, MoveList, Position, SearchInfo, SearchLimits, Searcher,
        TacticalPlanner,
    },
    engine::tt::{NodeType, TranspositionTable},
    game::gomoku::types::Player,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};
use std::time::{Duration, Instant};

const INFINITY: i32 = 2_000_000_000;
const MATE_SCORE: i32 = 1_000_000_000;
const MAX_KILLERS: usize = 2;
const HISTORY_SIZE: usize = 15 * 16;

const LMR_LIMIT_DEPTH: u8 = 3;
const LMR_LIMIT_MOVES: usize = 3;
const FUTILITY_MARGIN_BASE: i32 = 20_000;
const FUTILITY_MARGIN_PER_DEPTH: i32 = 10_000;

#[derive(Copy, Clone, PartialEq, Eq)]
enum PickerStage {
    TtMove,
    Killer1,
    Killer2,
    GenerateStage(u8),
    IteratingStage(u8),
    Finished,
}

struct MovePicker<M: Move> {
    tt_move: M,
    killers: [Option<M>; MAX_KILLERS],
    stage: PickerStage,
    moves: MoveList<M>,
    move_idx: usize,
    counter_move: Option<M>,
    has_next_stage: bool,
    thread_id: usize,
    num_threads: usize,
    ply: u8,
}

impl<M: Move + Indexable> MovePicker<M> {
    fn new(
        tt_move: M,
        killers: [Option<M>; MAX_KILLERS],
        counter_move: Option<M>,
        thread_id: usize,
        num_threads: usize,
        ply: u8,
    ) -> Self {
        Self {
            tt_move,
            killers,
            stage: PickerStage::TtMove,
            moves: MoveList::new(),
            move_idx: 0,
            counter_move,
            has_next_stage: false,
            thread_id,
            num_threads,
            ply,
        }
    }

    fn next<P>(&mut self, pos: &P, history: &[[i32; HISTORY_SIZE]; 2]) -> Option<M>
    where
        P: Position<Move = M>,
        P::Player: Indexable,
    {
        loop {
            match self.stage {
                PickerStage::TtMove => {
                    self.stage = PickerStage::Killer1;
                    if !self.tt_move.is_null() {
                        return Some(self.tt_move);
                    }
                }
                PickerStage::Killer1 => {
                    self.stage = PickerStage::Killer2;
                    if let Some(k) = self.killers[0] {
                        if k != self.tt_move {
                            return Some(k);
                        }
                    }
                }
                PickerStage::Killer2 => {
                    self.stage = PickerStage::GenerateStage(0);
                    if let Some(k) = self.killers[1] {
                        if k != self.tt_move && Some(k) != self.killers[0] {
                            return Some(k);
                        }
                    }
                }
                PickerStage::GenerateStage(stage_idx) => {
                    self.has_next_stage = pos.generate_moves_staged(stage_idx, &mut self.moves);
                    self.score_and_sort(pos, history);
                    self.move_idx = 0;
                    self.stage = PickerStage::IteratingStage(stage_idx);
                }
                PickerStage::IteratingStage(stage_idx) => {
                    while self.move_idx < self.moves.len() {
                        let m = self.moves[self.move_idx];
                        self.move_idx += 1;

                        if m == self.tt_move
                            || Some(m) == self.killers[0]
                            || Some(m) == self.killers[1]
                        {
                            continue;
                        }
                        return Some(m);
                    }
                    if self.has_next_stage {
                        self.stage = PickerStage::GenerateStage(stage_idx + 1);
                    } else {
                        self.stage = PickerStage::Finished;
                    }
                }
                PickerStage::Finished => return None,
            }
        }
    }

    fn score_and_sort<P>(&mut self, pos: &P, history: &[[i32; HISTORY_SIZE]; 2])
    where
        P: Position,
        P::Player: Indexable,
    {
        let player_idx = pos.current_player().index();
        let h_table = &history[player_idx];
        let counter = self.counter_move;

        let thread_id = self.thread_id;
        let num_threads = self.num_threads;
        let ply = self.ply;

        self.moves.as_slice_mut().sort_by_cached_key(|&m| {
            let mut score: i64 = 0;

            if Some(m) == counter {
                score = 200_000_000;
            } else {
                let idx = m.index();
                if idx < HISTORY_SIZE {
                    score = h_table[idx] as i64;
                }
            }

            if ply == 0 && num_threads > 1 {
                if (m.index() % num_threads) == thread_id {
                    score += 2_000_000_000;
                }
            }

            std::cmp::Reverse(score)
        });
    }
}

pub struct AlphaBetaSearcher<P: Position, TP: TacticalPlanner<P>> {
    pub tt: Arc<TranspositionTable<P::Move>>,
    pub stop_signal: Arc<AtomicBool>,
    pub global_node_count: Arc<AtomicU64>,
    pub planner: TP,
    killer_moves: Vec<[Option<P::Move>; MAX_KILLERS]>,
    history: [[i32; HISTORY_SIZE]; 2],
    counter_moves: [Option<P::Move>; 256],
    lmr_table: [[u8; 64]; 64],
    nodes: u64,
    start_time: Instant,
    time_limit: Option<Duration>,
    soft_time_limit: Option<Duration>,
    age: u8,
    pub thread_id: usize,
    pub num_threads: usize,
}

impl<P: Position, TP: TacticalPlanner<P>> AlphaBetaSearcher<P, TP>
where
    P::Move: Indexable,
    P::Player: Indexable,
{
    pub fn new(
        tt: Arc<TranspositionTable<P::Move>>,
        stop_signal: Arc<AtomicBool>,
        global_node_count: Arc<AtomicU64>,
        planner: TP,
        thread_id: usize,
        num_threads: usize,
    ) -> Self {
        let mut lmr_table = [[0; 64]; 64];
        for d in 1..64 {
            for i in 1..64 {
                let r = 0.7 + (d as f64).ln() * (i as f64).ln() / 2.2;
                lmr_table[d][i] = r.round() as u8;
            }
        }
        Self {
            tt,
            stop_signal,
            global_node_count,
            planner,
            killer_moves: Vec::new(),
            history: [[0; HISTORY_SIZE]; 2],
            counter_moves: [None; 256],
            lmr_table,
            nodes: 0,
            start_time: Instant::now(),
            time_limit: None,
            soft_time_limit: None,
            age: 0,
            thread_id,
            num_threads,
        }
    }

    fn initialize_search(&mut self, limits: SearchLimits) {
        self.start_time = Instant::now();
        self.nodes = 0;
        self.stop_signal.store(false, Ordering::Relaxed);
        self.age = self.age.wrapping_add(1);

        for p in 0..2 {
            for i in 0..HISTORY_SIZE {
                self.history[p][i] /= 8;
            }
        }
        self.killer_moves.clear();
        self.killer_moves.reserve(64);
        self.counter_moves = [None; 256];
        // self.tt.clear();

        if let Some(hard) = limits.max_time {
            self.time_limit = Some(hard);
            self.soft_time_limit = Some(hard.mul_f32(0.6));
        } else {
            self.time_limit = None;
            self.soft_time_limit = None;
        }
    }

    fn check_single_move(&self, pos: &P) -> Option<P::Move> {
        let mut moves = MoveList::new();
        pos.generate_moves(&mut moves);
        if moves.len() == 1 {
            return Some(moves[0]);
        }
        if moves.is_empty() {
            return Some(P::Move::null());
        }
        None
    }

    fn search_root_depth(&mut self, pos: &mut P, depth: u8, prev_score: i32) -> i32 {
        let mut score = prev_score;

        if depth > 4 {
            let mut window = 25;
            loop {
                let alpha_bound = score - window;
                let beta_bound = score + window;

                let cur_score = self.negamax(pos, alpha_bound, beta_bound, depth, 0);

                if self.stop_signal.load(Ordering::Relaxed) {
                    return score;
                }

                if cur_score <= alpha_bound {
                    window *= 2;
                } else if cur_score >= beta_bound {
                    window *= 2;
                } else {
                    return cur_score;
                }
            }
        } else {
            return self.negamax(pos, -INFINITY, INFINITY, depth, 0);
        }
    }

    fn should_stop_early(&self, score: i32, depth: u8, time_scale: f32) -> bool {
        let elapsed = self.start_time.elapsed();

        if score.abs() > MATE_SCORE - 1000 {
            return true;
        }

        if let Some(soft) = self.soft_time_limit {
            let dynamic_soft = soft.mul_f32(time_scale);

            if elapsed > dynamic_soft {
                return true;
            }

            let next_depth_estimation = elapsed * 2;
            if let Some(hard) = self.time_limit {
                if elapsed + next_depth_estimation > hard && depth >= 6 {
                    return true;
                }
            }
        }

        false
    }

    fn report_search_info<F>(&self, on_info: &mut F, depth: u8, score: i32, pv_line: Vec<P::Move>)
    where
        F: FnMut(SearchInfo<P::Move>),
    {
        let elapsed = self.start_time.elapsed();
        let total_nodes = self.global_node_count.load(Ordering::Relaxed);
        let nps = if elapsed.as_micros() > 0 {
            (total_nodes as u128 * 1_000_000 / elapsed.as_micros()) as u64
        } else {
            0
        };

        on_info(SearchInfo {
            depth,
            sel_depth: depth,
            score,
            nodes: total_nodes,
            nps,
            hashfull: self.tt.hashfull(),
            best_line: pv_line,
            time_elapsed: elapsed,
        });
    }

    #[inline(always)]
    fn check_hard_time_limit(&mut self) -> bool {
        if self.stop_signal.load(Ordering::Relaxed) {
            return true;
        }
        if self.nodes & 2047 == 0 {
            self.global_node_count.fetch_add(2048, Ordering::Relaxed);
            if let Some(limit) = self.time_limit {
                if self.start_time.elapsed() > limit {
                    self.stop_signal.store(true, Ordering::Relaxed);
                    return true;
                }
            }
        }
        false
    }

    fn negamax(&mut self, pos: &mut P, mut alpha: i32, mut beta: i32, depth: u8, ply: u8) -> i32 {
        if self.check_hard_time_limit() {
            return 0;
        }

        self.nodes += 1;
        let is_pv_node = beta > alpha + 1;

        match pos.game_status() {
            GameStatus::Won(_) => return -MATE_SCORE + ply as i32,
            GameStatus::Draw => return 0,
            GameStatus::Ongoing => {}
        }

        if depth == 0 {
            let score = pos.evaluate();

            if score > 900_000 && score < MATE_SCORE {
                if let Some(_) = self.planner.try_search(pos) {
                    return MATE_SCORE - ply as i32;
                }
            }

            return score;
        }

        let mut tt_move = P::Move::null();
        if let Some(entry) = self.tt.probe(pos.zobrist_key()) {
            tt_move = entry.move_obj;
            if entry.depth >= depth {
                match entry.node_type {
                    NodeType::Exact => return entry.score,
                    NodeType::LowerBound => alpha = alpha.max(entry.score),
                    NodeType::UpperBound => beta = beta.min(entry.score),
                }
                if alpha >= beta {
                    if !tt_move.is_null() {
                        self.update_history(pos.current_player(), tt_move, depth);
                    }
                    return entry.score;
                }
            }
        }

        if depth >= 6 && tt_move.is_null() && is_pv_node {
            let iid_depth = depth - 2;
            self.negamax(pos, alpha, beta, iid_depth, ply);
            if let Some(entry) = self.tt.probe(pos.zobrist_key()) {
                tt_move = entry.move_obj;
            }
        }

        if depth >= 3 && beta.abs() < MATE_SCORE && !tt_move.is_null() && !is_pv_node {
            let static_eval = pos.evaluate();
            if static_eval >= beta {
                pos.make_null_move();
                let r = 3 + depth / 6;
                let nmp_depth = depth.saturating_sub(r);

                let score = -self.negamax(pos, -beta, -beta + 1, nmp_depth, ply + 1);
                pos.undo_null_move();

                if self.stop_signal.load(Ordering::Relaxed) {
                    return 0;
                }
                if score >= beta {
                    return beta;
                }
            }
        }

        if depth <= 2
            && !is_pv_node
            && beta.abs() < MATE_SCORE
            && alpha.abs() < MATE_SCORE
            && tt_move.is_null()
        {
            let static_eval = pos.evaluate();

            let margin = FUTILITY_MARGIN_BASE + (depth as i32) * FUTILITY_MARGIN_PER_DEPTH;

            if static_eval + margin <= alpha {
                return static_eval;
            }
        }

        let mut best_score = -INFINITY;
        let mut best_move = tt_move;
        let mut node_type = NodeType::UpperBound;

        let killers = if (ply as usize) < self.killer_moves.len() {
            self.killer_moves[ply as usize]
        } else {
            [None; MAX_KILLERS]
        };

        let prev_idx = pos.last_move_index();
        let counter_move = if prev_idx < 256 {
            self.counter_moves[prev_idx]
        } else {
            None
        };

        let mut picker = MovePicker::new(
            tt_move,
            killers,
            counter_move,
            self.thread_id,
            self.num_threads,
            ply,
        );
        let mut moves_count = 0;
        let lmp_limit = 4 + (depth as usize) * (depth as usize);
        let mut has_legal_moves = false;

        while let Some(m) = picker.next(pos, &self.history) {
            if !pos.make_move(m) {
                continue;
            }

            self.tt.prefetch(pos.zobrist_key());
            has_legal_moves = true;
            moves_count += 1;

            if !is_pv_node && moves_count >= lmp_limit && depth < 8 {
                pos.undo_move(m);
                break;
            }

            let mut score;
            if moves_count == 1 {
                score = -self.negamax(pos, -beta, -alpha, depth - 1, ply + 1);
            } else {
                let mut search_depth = depth - 1;
                if depth >= LMR_LIMIT_DEPTH && moves_count > LMR_LIMIT_MOVES {
                    let d_idx = (depth as usize).min(63);
                    let m_idx = moves_count.min(63);
                    let reduction = self.lmr_table[d_idx][m_idx];
                    search_depth = search_depth.saturating_sub(reduction).max(1);
                }

                score = -self.negamax(pos, -alpha - 1, -alpha, search_depth, ply + 1);

                if score > alpha {
                    if search_depth < depth - 1 {
                        score = -self.negamax(pos, -alpha - 1, -alpha, depth - 1, ply + 1);
                    }
                    if score > alpha && score < beta {
                        score = -self.negamax(pos, -beta, -alpha, depth - 1, ply + 1);
                    }
                }
            }

            pos.undo_move(m);

            if self.stop_signal.load(Ordering::Relaxed) {
                return 0;
            }

            if score > best_score {
                best_score = score;
                best_move = m;

                if score > alpha {
                    alpha = score;
                    node_type = NodeType::Exact;
                }

                if alpha >= beta {
                    self.tt.store(
                        pos.zobrist_key(),
                        depth,
                        score,
                        NodeType::LowerBound,
                        m,
                        self.age,
                    );
                    self.update_history(pos.current_player(), m, depth);
                    self.store_killer(ply, m);
                    let prev_idx = pos.last_move_index();
                    if prev_idx < 256 {
                        self.counter_moves[prev_idx] = Some(m);
                    }
                    return score;
                }
            }
        }

        if !has_legal_moves {
            return pos.evaluate();
        }

        self.tt.store(
            pos.zobrist_key(),
            depth,
            best_score,
            node_type,
            best_move,
            self.age,
        );
        best_score
    }

    fn update_history(&mut self, player: P::Player, m: P::Move, depth: u8) {
        let player_idx = player.index();
        let idx = m.index();
        if idx < HISTORY_SIZE {
            let bonus = (depth as i32) * (depth as i32);
            let val = &mut self.history[player_idx][idx];
            *val = val.saturating_add(bonus);

            if *val > 100_000_000 {
                for i in 0..HISTORY_SIZE {
                    self.history[player_idx][i] /= 2;
                }
            }
        }
    }

    fn store_killer(&mut self, ply: u8, m: P::Move) {
        let ply = ply as usize;
        while self.killer_moves.len() <= ply {
            self.killer_moves.push([None; MAX_KILLERS]);
        }
        let killers = &mut self.killer_moves[ply];
        if killers[0] == Some(m) {
            return;
        }
        killers[1] = killers[0];
        killers[0] = Some(m);
    }

    fn get_pv_line(&self, pos: &P, depth: u8) -> Vec<P::Move> {
        let mut pv = Vec::new();
        let mut curr_pos = pos.clone();
        let mut seen = std::collections::HashSet::new();

        for _ in 0..depth {
            let key = curr_pos.zobrist_key();
            if seen.contains(&key) {
                break;
            }
            seen.insert(key);

            if let Some(entry) = self.tt.probe(key) {
                if !entry.move_obj.is_null() && curr_pos.make_move(entry.move_obj) {
                    pv.push(entry.move_obj);
                } else {
                    break;
                }
            } else {
                break;
            }
        }
        pv
    }
}

impl<P: Position, TP: TacticalPlanner<P>> Searcher<P> for AlphaBetaSearcher<P, TP>
where
    P::Move: Indexable,
    P::Player: Indexable,
{
    fn new_game(&mut self) {
        self.tt.clear();
        self.history = [[0; HISTORY_SIZE]; 2];
        self.counter_moves = [None; 256];
        self.age = 0;
    }

    fn search<F>(&mut self, pos: &P, limits: SearchLimits, mut on_info: F) -> P::Move
    where
        F: FnMut(SearchInfo<P::Move>),
    {
        self.initialize_search(limits);

        if let Some(m) = self.check_single_move(pos) {
            return m;
        }

        let mut root_pos = pos.clone();
        let mut best_move = P::Move::null();
        let mut score = 0;
        let mut last_best_move = P::Move::null();
        let mut stability = 0;

        let max_depth = limits.max_depth.unwrap_or(64);
        for depth in 1..=max_depth {
            score = self.search_root_depth(&mut root_pos, depth, score);

            if self.stop_signal.load(Ordering::Relaxed) {
                break;
            }

            let pv_line = self.get_pv_line(&root_pos, depth);
            if let Some(&m) = pv_line.first() {
                best_move = m;
                if best_move == last_best_move {
                    stability += 1;
                } else {
                    stability = 0;
                }
                last_best_move = best_move;
            }

            self.report_search_info(&mut on_info, depth, score, pv_line);

            let mut time_scale = 1.0;

            if stability == 0 {
                time_scale = 1.5;
            } else if stability >= 4 {
                time_scale = 0.5;
            }

            if self.should_stop_early(score, depth, time_scale) {
                break;
            }
        }

        if best_move.is_null() {
            let mut moves = MoveList::new();
            pos.generate_moves(&mut moves);
            if !moves.is_empty() {
                best_move = moves[0];
            }
        }

        best_move
    }

    fn stop(&mut self) {
        self.stop_signal.store(true, Ordering::Relaxed);
    }
}
