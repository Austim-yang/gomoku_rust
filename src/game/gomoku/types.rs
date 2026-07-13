use crate::core::traits::{Indexable, Move};
use std::fmt::{self, Debug, Formatter};

pub const BOARD_SIZE: usize = 15;
pub const STRIDE: usize = 16;

#[derive(Copy, Clone, PartialEq, Eq, Hash)]
pub enum Player {
    Black = 0,
    White = 1,
}

impl Indexable for Player {
    fn index(&self) -> usize {
        *self as usize
    }
}

impl Debug for Player {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Player::Black => write!(f, "Black"),
            Player::White => write!(f, "White"),
        }
    }
}

impl Player {
    #[inline(always)]
    pub fn other(&self) -> Self {
        match self {
            Player::Black => Player::White,
            Player::White => Player::Black,
        }
    }
}

#[derive(Copy, Clone, PartialEq, Eq, Hash)]
pub struct GomokuMove {
    pub index: u16,
}

impl Indexable for GomokuMove {
    fn index(&self) -> usize {
        self.index as usize
    }
}

impl GomokuMove {
    #[inline(always)]
    pub fn new(row: u8, col: u8) -> Self {
        Self {
            index: (row as u16) * (STRIDE as u16) + (col as u16),
        }
    }

    #[inline(always)]
    pub fn to_coords(&self) -> (u8, u8) {
        let r = (self.index / STRIDE as u16) as u8;
        let c = (self.index % STRIDE as u16) as u8;
        (r, c)
    }
}

impl Debug for GomokuMove {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        if self.is_null() {
            write!(f, "Null")
        } else {
            let (r, c) = self.to_coords();
            let col_char = (b'A' + c) as char;
            write!(f, "{}{}", col_char, r + 1)
        }
    }
}

impl Move for GomokuMove {
    #[inline(always)]
    fn is_null(&self) -> bool {
        self.index == 0xFFFF
    }

    #[inline(always)]
    fn null() -> Self {
        Self { index: 0xFFFF }
    }

    #[inline(always)]
    fn as_u16(&self) -> u16 {
        self.index
    }

    #[inline(always)]
    fn from_u16(val: u16) -> Self {
        Self { index: val }
    }
}
