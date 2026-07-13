use crate::{
    core::traits::{MoveList, Position, TacticalPlanner},
    game::gomoku::{
        bitboard::GomokuPosition,
        types::{BOARD_SIZE, GomokuMove, Player, STRIDE},
    },
};

const VCF_MAX_NODES: u64 = 10_000;
const VCF_SEARCH_LIMIT_DEPTH: u8 = 20;

#[derive(Clone, Copy)]
pub struct GomokuVcfPlanner {
    pub max_depth: u8,
    pub max_nodes: u64,
}

impl Default for GomokuVcfPlanner {
    fn default() -> Self {
        Self {
            max_depth: 10,
            max_nodes: VCF_MAX_NODES,
        }
    }
}

impl TacticalPlanner<GomokuPosition> for GomokuVcfPlanner {
    fn try_search(&self, pos: &GomokuPosition) -> Option<GomokuMove> {
        let limit = self.max_depth.min(VCF_SEARCH_LIMIT_DEPTH);
        let mut solver = VcfSolver::new(self.max_nodes);
        solver.solve(pos, limit)
    }
}

struct VcfSolver {
    nodes: u64,
    max_nodes: u64,
}

impl VcfSolver {
    fn new(max_nodes: u64) -> Self {
        Self {
            nodes: 0,
            max_nodes,
        }
    }

    fn solve(&mut self, pos: &GomokuPosition, max_depth: u8) -> Option<GomokuMove> {
        for d in 1..=max_depth {
            if self.nodes >= self.max_nodes {
                break;
            }
            if let Some(m) = self.vcf_attack(pos, d) {
                return Some(m);
            }
        }
        None
    }

    fn vcf_attack(&mut self, pos: &GomokuPosition, depth: u8) -> Option<GomokuMove> {
        self.nodes += 1;
        if self.nodes > self.max_nodes {
            return None;
        }

        let opponent = pos.current_player().other();
        let opponent_has_threat = check_any_immediate_win(pos, opponent);

        let moves = self.generate_attacking_moves(pos);

        for &m in moves.iter() {
            let mut next_pos = pos.clone();
            next_pos.make_move(m);

            if next_pos.check_win(pos.current_player()) {
                return Some(m);
            }

            if opponent_has_threat {
                continue;
            }

            if depth <= 1 {
                continue;
            }

            if self.opponent_defend(&next_pos, depth - 1) {
                return Some(m);
            }
        }
        None
    }

    fn opponent_defend(&mut self, pos: &GomokuPosition, depth: u8) -> bool {
        self.nodes += 1;
        if self.nodes > self.max_nodes {
            return false;
        }

        let defensive_moves = self.generate_defensive_moves(pos);

        if defensive_moves.is_empty() {
            return true;
        }

        for &m in defensive_moves.iter() {
            let mut next_pos = pos.clone();
            next_pos.make_move(m);

            if next_pos.check_win(pos.current_player()) {
                return false;
            }

            if self.vcf_attack(&next_pos, depth - 1).is_none() {
                return false;
            }
        }

        true
    }

    fn generate_attacking_moves(&self, pos: &GomokuPosition) -> MoveList<GomokuMove> {
        let mut moves = MoveList::new();
        let player = pos.current_player();

        let occupied = pos.black.merge(&pos.white);
        let my_bb = match player {
            Player::Black => &pos.black,
            Player::White => &pos.white,
        };
        let candidates = my_bb.expand(1).and_not(&occupied);

        for idx in candidates.iter_ones() {
            if !GomokuPosition::is_valid_idx(idx) {
                continue;
            }

            if is_move_forming_threat(pos, idx, player) {
                moves.push(GomokuMove { index: idx });
            }
        }
        moves
    }

    fn generate_defensive_moves(&self, pos: &GomokuPosition) -> MoveList<GomokuMove> {
        let mut moves = MoveList::new();
        let attacker = pos.current_player().other();

        let occupied = pos.black.merge(&pos.white);
        let attacker_bb = match attacker {
            Player::Black => &pos.black,
            Player::White => &pos.white,
        };
        let candidates = attacker_bb.expand(1).and_not(&occupied);

        for idx in candidates.iter_ones() {
            if !GomokuPosition::is_valid_idx(idx) {
                continue;
            }

            if check_move_makes_five(pos, idx, attacker) {
                moves.push(GomokuMove { index: idx });
            }
        }
        moves
    }
}

fn check_any_immediate_win(pos: &GomokuPosition, player: Player) -> bool {
    let occupied = pos.black.merge(&pos.white);
    let my_bb = match player {
        Player::Black => &pos.black,
        Player::White => &pos.white,
    };
    let candidates = my_bb.expand(1).and_not(&occupied);

    for idx in candidates.iter_ones() {
        if !GomokuPosition::is_valid_idx(idx) {
            continue;
        }

        if check_move_makes_five(pos, idx, player) {
            return true;
        }
    }
    false
}

fn is_move_forming_threat(pos: &GomokuPosition, idx: u16, player: Player) -> bool {
    let (r, c) = idx_to_rc(idx);
    let my_bb = match player {
        Player::Black => &pos.black,
        Player::White => &pos.white,
    };

    for &(dr, dc) in &[(1, 0), (0, 1), (1, 1), (1, -1)] {
        let count = count_consecutive(my_bb, r, c, dr, dc);

        if count >= 5 {
            return true;
        }
        if count == 4 && !is_line_fully_blocked(pos, r, c, dr, dc, count) {
            return true;
        }
    }
    false
}

fn check_move_makes_five(pos: &GomokuPosition, idx: u16, player: Player) -> bool {
    let (r, c) = idx_to_rc(idx);
    let my_bb = match player {
        Player::Black => &pos.black,
        Player::White => &pos.white,
    };
    for &(dr, dc) in &[(1, 0), (0, 1), (1, 1), (1, -1)] {
        if count_consecutive(my_bb, r, c, dr, dc) >= 5 {
            return true;
        }
    }
    false
}

fn count_consecutive(
    bb: &crate::game::gomoku::bitboard::BitBoard256,
    r: i16,
    c: i16,
    dr: i16,
    dc: i16,
) -> i32 {
    let mut count = 1;

    let mut tr = r + dr;
    let mut tc = c + dc;
    while is_on_board(tr, tc) {
        let idx = rc_to_idx(tr, tc);
        if bb.has(idx) {
            count += 1;
        } else {
            break;
        }
        tr += dr;
        tc += dc;
    }

    tr = r - dr;
    tc = c - dc;
    while is_on_board(tr, tc) {
        let idx = rc_to_idx(tr, tc);
        if bb.has(idx) {
            count += 1;
        } else {
            break;
        }
        tr -= dr;
        tc -= dc;
    }
    count
}

fn is_line_fully_blocked(pos: &GomokuPosition, r: i16, c: i16, dr: i16, dc: i16, len: i32) -> bool {
    let my_bb = match pos.current_player() {
        Player::Black => &pos.black,
        Player::White => &pos.white,
    };

    let mut start_r = r;
    let mut start_c = c;
    while is_on_board(start_r - dr, start_c - dc) {
        let pr = start_r - dr;
        let pc = start_c - dc;
        let pidx = rc_to_idx(pr, pc);
        if my_bb.has(pidx) {
            start_r = pr;
            start_c = pc;
        } else {
            break;
        }
    }

    let end_r = start_r + dr * (len as i16 - 1);
    let end_c = start_c + dc * (len as i16 - 1);

    let pre_r = start_r - dr;
    let pre_c = start_c - dc;
    let pre_blocked = !is_spot_empty(pos, pre_r, pre_c);

    let next_r = end_r + dr;
    let next_c = end_c + dc;
    let next_blocked = !is_spot_empty(pos, next_r, next_c);

    pre_blocked && next_blocked
}

#[inline(always)]
fn is_on_board(r: i16, c: i16) -> bool {
    r >= 0 && r < BOARD_SIZE as i16 && c >= 0 && c < BOARD_SIZE as i16
}

#[inline(always)]
fn idx_to_rc(idx: u16) -> (i16, i16) {
    ((idx / STRIDE as u16) as i16, (idx % STRIDE as u16) as i16)
}

#[inline(always)]
fn rc_to_idx(r: i16, c: i16) -> u16 {
    (r as u16) * STRIDE as u16 + (c as u16)
}

#[inline(always)]
fn is_spot_empty(pos: &GomokuPosition, r: i16, c: i16) -> bool {
    if !is_on_board(r, c) {
        return false;
    }
    let idx = rc_to_idx(r, c);
    !pos.black.has(idx) && !pos.white.has(idx)
}
