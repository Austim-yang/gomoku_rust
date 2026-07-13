use crate::core::traits::{Game, Position};
use crate::game::gomoku::bitboard::GomokuPosition;
use crate::game::gomoku::types::{GomokuMove, Player};

#[derive(Clone)]
pub struct GomokuGame {
    pub pos: GomokuPosition,
    pub history: Vec<GomokuMove>,
}

impl GomokuGame {
    pub fn new() -> Self {
        Self {
            pos: GomokuPosition::new(),
            history: Vec::with_capacity(256),
        }
    }
}

impl Game for GomokuGame {
    type P = GomokuPosition;

    fn position(&self) -> &GomokuPosition {
        &self.pos
    }

    fn history(&self) -> &[GomokuMove] {
        &self.history
    }

    fn play(&mut self, m: GomokuMove) -> bool {
        if self.pos.make_move(m) {
            self.history.push(m);
            return true;
        }
        false
    }

    fn undo(&mut self) -> Option<GomokuMove> {
        if let Some(m) = self.history.pop() {
            self.pos.undo_move(m);
            return Some(m);
        }
        None
    }

    fn reset(&mut self) {
        self.pos = GomokuPosition::new();
        self.history.clear();
    }

    fn undo_until_player(&mut self, player: Player) {
        if self.history.is_empty() {
            return;
        }

        self.undo();

        while !self.history.is_empty() && self.pos.current_player() != player {
            self.undo();
        }
    }
}

impl Default for GomokuGame {
    fn default() -> Self {
        Self::new()
    }
}
