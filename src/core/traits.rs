use std::ops::{Index, IndexMut};
use std::{fmt::Debug, hash::Hash, time::Duration};

// P: Player Type
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameStatus<P> {
    Ongoing,
    Won(P),
    Draw,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct SearchLimits {
    pub max_time: Option<Duration>,
    pub max_depth: Option<u8>,
    pub max_nodes: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct SearchInfo<M> {
    pub depth: u8,
    pub sel_depth: u8,
    pub score: i32,
    pub nodes: u64,
    pub nps: u64,
    pub hashfull: u16,
    pub best_line: Vec<M>,
    pub time_elapsed: Duration,
}

pub trait Indexable {
    fn index(&self) -> usize;
}

pub trait Move: Copy + Clone + Debug + PartialEq + Eq + Hash + Send + Sync {
    fn is_null(&self) -> bool;
    fn null() -> Self;
    fn as_u16(&self) -> u16;
    fn from_u16(val: u16) -> Self;
}

const MAX_MOVES: usize = 256;

#[derive(Clone, Copy)]
pub struct MoveList<M: Move> {
    moves: [M; MAX_MOVES],
    count: usize,
}

impl<M: Move> MoveList<M> {
    pub fn new() -> Self {
        Self {
            moves: [M::null(); MAX_MOVES],
            count: 0,
        }
    }

    #[inline(always)]
    pub fn push(&mut self, m: M) {
        debug_assert!(self.count < MAX_MOVES);
        unsafe {
            *self.moves.get_unchecked_mut(self.count) = m;
        }
        self.count += 1;
    }

    #[inline(always)]
    pub fn len(&self) -> usize {
        self.count
    }

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    #[inline(always)]
    pub fn clear(&mut self) {
        self.count = 0;
    }

    #[inline(always)]
    pub fn iter(&self) -> std::slice::Iter<'_, M> {
        self.as_slice().iter()
    }

    #[inline(always)]
    pub fn as_slice(&self) -> &[M] {
        &self.moves[..self.count]
    }

    #[inline(always)]
    pub fn as_slice_mut(&mut self) -> &mut [M] {
        &mut self.moves[..self.count]
    }
}

impl<M: Move> Index<usize> for MoveList<M> {
    type Output = M;
    fn index(&self, index: usize) -> &Self::Output {
        &self.moves[index]
    }
}

impl<M: Move> IndexMut<usize> for MoveList<M> {
    fn index_mut(&mut self, index: usize) -> &mut Self::Output {
        &mut self.moves[index]
    }
}

impl<'a, M: Move> IntoIterator for &'a MoveList<M> {
    type Item = &'a M;
    type IntoIter = std::slice::Iter<'a, M>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

pub trait Position: Clone + Debug + Hash + Eq + Send + Sync {
    type Move: Move;
    type Player: Copy + Clone + Debug + PartialEq + Eq + Hash + Send + Sync;

    fn current_player(&self) -> Self::Player;
    fn zobrist_key(&self) -> u64;
    fn generate_moves(&self, list: &mut MoveList<Self::Move>);
    fn generate_moves_staged(&self, stage: u8, list: &mut MoveList<Self::Move>) -> bool {
        if stage == 0 {
            self.generate_moves(list);
            false
        } else {
            false
        }
    }
    fn make_move(&mut self, m: Self::Move) -> bool;
    fn undo_move(&mut self, m: Self::Move);
    fn make_null_move(&mut self);
    fn undo_null_move(&mut self);
    fn game_status(&self) -> GameStatus<Self::Player>;
    fn evaluate(&self) -> i32;
    fn last_move_index(&self) -> usize;
}

pub trait TacticalPlanner<P: Position>: Clone + Send + Sync {
    fn try_search(&self, pos: &P) -> Option<P::Move>;
}

#[derive(Clone, Copy, Default)]
pub struct NoOpPlanner;

impl<P: Position> TacticalPlanner<P> for NoOpPlanner {
    fn try_search(&self, _pos: &P) -> Option<P::Move> {
        None
    }
}

pub trait Searcher<P: Position> {
    fn new_game(&mut self);
    fn search<F>(&mut self, pos: &P, limits: SearchLimits, on_info: F) -> P::Move
    where
        F: FnMut(SearchInfo<P::Move>);
    fn stop(&mut self);
}

pub trait Game {
    type P: Position;

    fn position(&self) -> &Self::P;
    fn history(&self) -> &[<Self::P as Position>::Move];

    fn play(&mut self, m: <Self::P as Position>::Move) -> bool;

    fn undo(&mut self) -> Option<<Self::P as Position>::Move>;

    fn reset(&mut self);

    fn undo_until_player(&mut self, player: <Self::P as Position>::Player);
}
