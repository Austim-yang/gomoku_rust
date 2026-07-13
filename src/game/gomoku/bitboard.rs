use crate::core::traits::{GameStatus, Move, MoveList, Position};
use crate::game::gomoku::{
    eval::Evaluator,
    types::{BOARD_SIZE, GomokuMove, Player, STRIDE},
};
use std::fmt::{self, Debug, Formatter};
use std::hash::Hash;

#[cfg(target_arch = "x86_64")]
use core::arch::x86_64::*;

const TOTAL_CELLS_PADDED: usize = BOARD_SIZE * STRIDE;
const ZOBRIST_SIZE: usize = TOTAL_CELLS_PADDED;

static mut ZOBRIST_KEYS: [[u64; 2]; ZOBRIST_SIZE] = [[0; 2]; ZOBRIST_SIZE];
static mut ZOBRIST_SIDE: u64 = 0;
static INIT: std::sync::Once = std::sync::Once::new();

fn init_zobrist() {
    INIT.call_once(|| unsafe {
        let mut seed: u64 = 0x9E3779B97F4A7C15;
        let mut next_rand = || -> u64 {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            seed
        };

        for i in 0..ZOBRIST_SIZE {
            ZOBRIST_KEYS[i][0] = next_rand(); // Black
            ZOBRIST_KEYS[i][1] = next_rand(); // White
        }
        ZOBRIST_SIDE = next_rand();
    });
}

#[derive(Copy, Clone)]
#[repr(C, align(32))]
pub struct BitBoard256 {
    pub parts: [u64; 4],
}

impl PartialEq for BitBoard256 {
    fn eq(&self, other: &Self) -> bool {
        self.parts == other.parts
    }
}
impl Eq for BitBoard256 {}
impl Hash for BitBoard256 {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.parts.hash(state);
    }
}

impl Debug for BitBoard256 {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "BB({:016x}{:016x}{:016x}{:016x})",
            self.parts[3], self.parts[2], self.parts[1], self.parts[0]
        )
    }
}

impl BitBoard256 {
    pub const EMPTY: Self = Self { parts: [0; 4] };

    #[inline(always)]
    pub fn is_empty(&self) -> bool {
        (self.parts[0] | self.parts[1] | self.parts[2] | self.parts[3]) == 0
    }

    #[inline(always)]
    pub fn set(&mut self, idx: u16) {
        let part_idx = (idx as usize) >> 6;
        let bit_idx = idx & 63;
        unsafe {
            *self.parts.get_unchecked_mut(part_idx) |= 1u64 << bit_idx;
        }
    }

    #[inline(always)]
    pub fn clear(&mut self, idx: u16) {
        let part_idx = (idx as usize) >> 6;
        let bit_idx = idx & 63;
        unsafe {
            *self.parts.get_unchecked_mut(part_idx) &= !(1u64 << bit_idx);
        }
    }

    #[inline(always)]
    pub fn has(&self, idx: u16) -> bool {
        let part_idx = (idx as usize) >> 6;
        let bit_idx = idx & 63;
        unsafe { (*self.parts.get_unchecked(part_idx) >> bit_idx) & 1 == 1 }
    }

    #[inline(always)]
    #[cfg(all(target_arch = "x86_64", target_feature = "avx2"))]
    fn as_m256i(&self) -> __m256i {
        unsafe { _mm256_load_si256(self.parts.as_ptr() as *const __m256i) }
    }

    #[inline(always)]
    #[cfg(all(target_arch = "x86_64", target_feature = "avx2"))]
    fn from_m256i(val: __m256i) -> Self {
        let mut res = Self::EMPTY;
        unsafe { _mm256_store_si256(res.parts.as_mut_ptr() as *mut __m256i, val) };
        res
    }

    #[inline(always)]
    pub fn bit_and(&self, other: &Self) -> Self {
        #[cfg(all(target_arch = "x86_64", target_feature = "avx2"))]
        unsafe {
            let a = self.as_m256i();
            let b = other.as_m256i();
            Self::from_m256i(_mm256_and_si256(a, b))
        }
        #[cfg(not(all(target_arch = "x86_64", target_feature = "avx2")))]
        {
            Self {
                parts: [
                    self.parts[0] & other.parts[0],
                    self.parts[1] & other.parts[1],
                    self.parts[2] & other.parts[2],
                    self.parts[3] & other.parts[3],
                ],
            }
        }
    }

    #[inline(always)]
    pub fn bit_or(&self, other: &Self) -> Self {
        #[cfg(all(target_arch = "x86_64", target_feature = "avx2"))]
        unsafe {
            let a = self.as_m256i();
            let b = other.as_m256i();
            Self::from_m256i(_mm256_or_si256(a, b))
        }
        #[cfg(not(all(target_arch = "x86_64", target_feature = "avx2")))]
        {
            Self {
                parts: [
                    self.parts[0] | other.parts[0],
                    self.parts[1] | other.parts[1],
                    self.parts[2] | other.parts[2],
                    self.parts[3] | other.parts[3],
                ],
            }
        }
    }

    #[inline(always)]
    pub fn bit_xor(&self, other: &Self) -> Self {
        #[cfg(all(target_arch = "x86_64", target_feature = "avx2"))]
        unsafe {
            let a = self.as_m256i();
            let b = other.as_m256i();
            Self::from_m256i(_mm256_xor_si256(a, b))
        }
        #[cfg(not(all(target_arch = "x86_64", target_feature = "avx2")))]
        {
            Self {
                parts: [
                    self.parts[0] ^ other.parts[0],
                    self.parts[1] ^ other.parts[1],
                    self.parts[2] ^ other.parts[2],
                    self.parts[3] ^ other.parts[3],
                ],
            }
        }
    }

    #[inline(always)]
    pub fn not(&self) -> Self {
        #[cfg(all(target_arch = "x86_64", target_feature = "avx2"))]
        unsafe {
            // XOR with all 1s to invert
            let all_ones = _mm256_set1_epi64x(-1);
            let a = self.as_m256i();
            Self::from_m256i(_mm256_xor_si256(a, all_ones))
        }
        #[cfg(not(all(target_arch = "x86_64", target_feature = "avx2")))]
        {
            Self {
                parts: [
                    !self.parts[0],
                    !self.parts[1],
                    !self.parts[2],
                    !self.parts[3],
                ],
            }
        }
    }

    #[inline(always)]
    pub fn and_not(&self, other: &Self) -> Self {
        #[cfg(all(target_arch = "x86_64", target_feature = "avx2"))]
        unsafe {
            let a = self.as_m256i();
            let b = other.as_m256i();
            // and_not(a, b) = a & !b = and_not_si256(b, a) in AVX logic (dest = !src1 & src2)
            Self::from_m256i(_mm256_andnot_si256(b, a))
        }
        #[cfg(not(all(target_arch = "x86_64", target_feature = "avx2")))]
        {
            Self {
                parts: [
                    self.parts[0] & !other.parts[0],
                    self.parts[1] & !other.parts[1],
                    self.parts[2] & !other.parts[2],
                    self.parts[3] & !other.parts[3],
                ],
            }
        }
    }

    #[inline]
    pub fn shl(&self, shift: u16) -> Self {
        if shift == 0 {
            return *self;
        }
        #[cfg(all(target_arch = "x86_64", target_feature = "avx2"))]
        if shift < 64 {
            unsafe {
                let a = self.as_m256i();
                let count = _mm_cvtsi32_si128(shift as i32);
                let shifted = _mm256_sll_epi64(a, count);

                let inv_count = _mm_cvtsi32_si128((64 - shift) as i32);
                let carry = _mm256_srl_epi64(a, inv_count);

                let carry_rot = _mm256_permute4x64_epi64(carry, 0x93);

                let mask = _mm256_set_epi64x(-1, -1, -1, 0);
                let carry_final = _mm256_and_si256(carry_rot, mask);

                return Self::from_m256i(_mm256_or_si256(shifted, carry_final));
            }
        }

        self.shl_fallback(shift)
    }

    #[inline]
    pub fn shr(&self, shift: u16) -> Self {
        if shift == 0 {
            return *self;
        }
        #[cfg(all(target_arch = "x86_64", target_feature = "avx2"))]
        if shift < 64 {
            unsafe {
                let a = self.as_m256i();

                let count = _mm_cvtsi32_si128(shift as i32);
                let shifted = _mm256_srl_epi64(a, count);

                let inv_count = _mm_cvtsi32_si128((64 - shift) as i32);
                let borrow = _mm256_sll_epi64(a, inv_count);

                let borrow_rot = _mm256_permute4x64_epi64(borrow, 0x39);

                let mask = _mm256_set_epi64x(0, -1, -1, -1);
                let borrow_final = _mm256_and_si256(borrow_rot, mask);

                return Self::from_m256i(_mm256_or_si256(shifted, borrow_final));
            }
        }

        self.shr_fallback(shift)
    }

    fn shl_fallback(&self, shift: u16) -> Self {
        if shift >= 256 {
            return Self::EMPTY;
        }
        let shift_u = shift as usize;
        let word_shift = shift_u / 64;
        let bit_shift = shift_u % 64;
        let mut new_parts = [0u64; 4];

        if bit_shift == 0 {
            for i in word_shift..4 {
                new_parts[i] = self.parts[i - word_shift];
            }
        } else {
            let inv_shift = 64 - bit_shift;
            for i in word_shift..4 {
                let lower = self.parts[i - word_shift];
                let mut val = lower << bit_shift;
                if i > word_shift {
                    val |= self.parts[i - word_shift - 1] >> inv_shift;
                }
                new_parts[i] = val;
            }
        }
        Self { parts: new_parts }
    }

    fn shr_fallback(&self, shift: u16) -> Self {
        if shift >= 256 {
            return Self::EMPTY;
        }
        let shift_u = shift as usize;
        let word_shift = shift_u / 64;
        let bit_shift = shift_u % 64;
        let mut new_parts = [0u64; 4];

        if bit_shift == 0 {
            for i in 0..(4 - word_shift) {
                new_parts[i] = self.parts[i + word_shift];
            }
        } else {
            let inv_shift = 64 - bit_shift;
            for i in 0..(4 - word_shift) {
                let upper = self.parts[i + word_shift];
                let mut val = upper >> bit_shift;
                if i + word_shift + 1 < 4 {
                    val |= self.parts[i + word_shift + 1] << inv_shift;
                }
                new_parts[i] = val;
            }
        }
        Self { parts: new_parts }
    }

    pub fn expand(&self, radius: u8) -> Self {
        let mut result = *self;
        for _ in 0..radius {
            let l = result.shl(1);
            let r = result.shr(1);
            let u = result.shl(STRIDE as u16);
            let d = result.shr(STRIDE as u16);

            let ul = result.shl(STRIDE as u16 + 1);
            let ur = result.shl(STRIDE as u16 - 1);
            let dl = result.shr(STRIDE as u16 - 1);
            let dr = result.shr(STRIDE as u16 + 1);

            let temp1 = l.bit_or(&r);
            let temp2 = u.bit_or(&d);
            let temp3 = ul.bit_or(&ur);
            let temp4 = dl.bit_or(&dr);

            let m1 = temp1.bit_or(&temp2);
            let m2 = temp3.bit_or(&temp4);

            result = result.bit_or(&m1).bit_or(&m2);
        }
        result
    }

    #[inline]
    fn has_five_in_a_row(&self, shift_amount: u16) -> bool {
        let mut temp = *self;
        for _ in 0..4 {
            temp = temp.bit_and(&temp.shl(shift_amount));
        }
        !temp.is_empty()
    }

    #[inline(always)]
    pub fn merge(&self, other: &Self) -> Self {
        self.bit_or(other)
    }

    #[inline]
    pub fn iter_ones(&self) -> BitIter {
        BitIter { parts: self.parts }
    }
}

pub struct BitIter {
    parts: [u64; 4],
}

impl Iterator for BitIter {
    type Item = u16;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.parts[0] != 0 {
            let tz = self.parts[0].trailing_zeros();
            self.parts[0] &= !(1u64 << tz);
            return Some(tz as u16);
        }
        if self.parts[1] != 0 {
            let tz = self.parts[1].trailing_zeros();
            self.parts[1] &= !(1u64 << tz);
            return Some((64 + tz) as u16);
        }
        if self.parts[2] != 0 {
            let tz = self.parts[2].trailing_zeros();
            self.parts[2] &= !(1u64 << tz);
            return Some((128 + tz) as u16);
        }
        if self.parts[3] != 0 {
            let tz = self.parts[3].trailing_zeros();
            self.parts[3] &= !(1u64 << tz);
            return Some((192 + tz) as u16);
        }
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GomokuPosition {
    pub black: BitBoard256,
    pub white: BitBoard256,
    pub current: Player,
    pub hash: u64,
    pub last_move: GomokuMove,
    pub move_count: u16,
    pub psq_scores: [i32; 2],
}

impl GomokuPosition {
    pub fn new() -> Self {
        init_zobrist();
        Self {
            black: BitBoard256::EMPTY,
            white: BitBoard256::EMPTY,
            current: Player::Black,
            hash: 0,
            last_move: GomokuMove::null(),
            move_count: 0,
            psq_scores: [0, 0],
        }
    }

    pub fn check_win(&self, player: Player) -> bool {
        let bb = match player {
            Player::Black => &self.black,
            Player::White => &self.white,
        };

        bb.has_five_in_a_row(1)
            || bb.has_five_in_a_row(STRIDE as u16)
            || bb.has_five_in_a_row(STRIDE as u16 + 1)
            || bb.has_five_in_a_row(STRIDE as u16 - 1)
    }

    #[inline(always)]
    pub fn is_valid_idx(idx: u16) -> bool {
        let col = idx % (STRIDE as u16);
        col < BOARD_SIZE as u16
    }

    fn static_move_score(m: &GomokuMove) -> i32 {
        let (r, c) = m.to_coords();
        let center = 7;
        let dist = (r as i32 - center).abs().max((c as i32 - center).abs());
        7 - dist
    }
}

impl Position for GomokuPosition {
    type Move = GomokuMove;
    type Player = Player;

    #[inline(always)]
    fn current_player(&self) -> Self::Player {
        self.current
    }

    #[inline(always)]
    fn zobrist_key(&self) -> u64 {
        self.hash
    }

    fn generate_moves(&self, list: &mut MoveList<Self::Move>) {
        list.clear();

        let occupied = self.black.merge(&self.white);
        if occupied.is_empty() {
            list.push(GomokuMove::new(7, 7));
            return;
        }

        let candidates = occupied.expand(2).and_not(&occupied);

        for idx in candidates.iter_ones() {
            if idx < TOTAL_CELLS_PADDED as u16 && Self::is_valid_idx(idx) {
                list.push(GomokuMove { index: idx });
            }
        }
        list.as_slice_mut().sort_by(|a, b| {
            let score_a = Self::static_move_score(a);
            let score_b = Self::static_move_score(b);
            score_b.cmp(&score_a)
        });
    }

    fn generate_moves_staged(&self, stage: u8, list: &mut MoveList<Self::Move>) -> bool {
        list.clear();

        let occupied = self.black.merge(&self.white);
        if occupied.is_empty() {
            if stage == 0 {
                list.push(GomokuMove::new(7, 7));
                return false;
            }
            return false;
        }

        match stage {
            0 => {
                let candidates = occupied.expand(1).and_not(&occupied);
                for idx in candidates.iter_ones() {
                    if idx < TOTAL_CELLS_PADDED as u16 && Self::is_valid_idx(idx) {
                        list.push(GomokuMove { index: idx });
                    }
                }
                true
            }
            1 => {
                let radius1 = occupied.expand(1);
                let candidates = occupied.expand(2).and_not(&radius1);

                for idx in candidates.iter_ones() {
                    if idx < TOTAL_CELLS_PADDED as u16 && Self::is_valid_idx(idx) {
                        list.push(GomokuMove { index: idx });
                    }
                }
                false
            }
            _ => false,
        }
    }

    fn last_move_index(&self) -> usize {
        if self.last_move.is_null() {
            0xFFFF
        } else {
            self.last_move.index as usize
        }
    }

    fn make_move(&mut self, m: Self::Move) -> bool {
        if m.is_null() {
            self.make_null_move();
            return true;
        }

        let idx = m.index;

        if self.black.has(idx) || self.white.has(idx) {
            return false;
        }

        let side_idx = match self.current {
            Player::Black => 0,
            Player::White => 1,
        };

        match self.current {
            Player::Black => self.black.set(idx),
            Player::White => self.white.set(idx),
        }

        unsafe {
            self.hash ^= ZOBRIST_KEYS[idx as usize][side_idx];
            self.hash ^= ZOBRIST_SIDE;
        }

        let pos_score = Self::static_move_score(&m);
        self.psq_scores[side_idx] += pos_score;
        self.current = self.current.other();
        self.last_move = m;
        self.move_count += 1;

        true
    }

    fn undo_move(&mut self, m: Self::Move) {
        if m.is_null() {
            self.undo_null_move();
            return;
        }

        let prev_player = self.current.other();
        let idx = m.index;
        let side_idx = match prev_player {
            Player::Black => 0,
            Player::White => 1,
        };

        unsafe {
            self.hash ^= ZOBRIST_SIDE;
            self.hash ^= ZOBRIST_KEYS[idx as usize][side_idx];
        }

        match prev_player {
            Player::Black => self.black.clear(idx),
            Player::White => self.white.clear(idx),
        }

        let pos_score = Self::static_move_score(&m);
        self.psq_scores[side_idx] -= pos_score;
        self.current = prev_player;
        self.move_count -= 1;
    }

    fn make_null_move(&mut self) {
        unsafe {
            self.hash ^= ZOBRIST_SIDE;
        }
        self.current = self.current.other();
        self.last_move = GomokuMove::null();
    }

    fn undo_null_move(&mut self) {
        self.make_null_move();
    }

    fn game_status(&self) -> GameStatus<Self::Player> {
        let prev_player = self.current.other();

        if self.check_win(prev_player) {
            return GameStatus::Won(prev_player);
        }

        if self.move_count >= (BOARD_SIZE * BOARD_SIZE) as u16 {
            return GameStatus::Draw;
        }

        GameStatus::Ongoing
    }

    fn evaluate(&self) -> i32 {
        Evaluator::evaluate(self)
    }
}

impl Default for GomokuPosition {
    fn default() -> Self {
        Self::new()
    }
}
