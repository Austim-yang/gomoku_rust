use crate::game::gomoku::bitboard::{BitBoard256, GomokuPosition};
use crate::game::gomoku::types::Player;

const SCORE_FIVE: i32 = 10_000_000;
const SCORE_OPEN_FOUR: i32 = 1_000_000;
const SCORE_DEAD_FOUR: i32 = 10_000;
const SCORE_OPEN_THREE: i32 = 10_000;
const SCORE_DEAD_THREE: i32 = 1_000;
const SCORE_OPEN_TWO: i32 = 100;
const SCORE_DEAD_TWO: i32 = 10;

pub struct Evaluator;

impl Evaluator {
    pub fn evaluate(pos: &GomokuPosition) -> i32 {
        let (my_bb, op_bb, my_pos_score, op_pos_score) = match pos.current {
            Player::Black => (&pos.black, &pos.white, pos.psq_scores[0], pos.psq_scores[1]),
            Player::White => (&pos.white, &pos.black, pos.psq_scores[1], pos.psq_scores[0]),
        };

        let my_pattern_score = evaluate_bitboard(my_bb, op_bb);
        let op_pattern_score = evaluate_bitboard(op_bb, my_bb);

        (my_pattern_score - op_pattern_score * 12 / 10) + (my_pos_score - op_pos_score)
    }
}

fn evaluate_bitboard(my: &BitBoard256, op: &BitBoard256) -> i32 {
    let mut score = 0;

    let directions = [1, 16, 17, 15];

    for &shift in &directions {
        score += evaluate_direction(my, op, shift);
    }

    score
}

#[inline]
fn evaluate_direction(my: &BitBoard256, op: &BitBoard256, shift: u16) -> i32 {
    let mut score = 0;

    let my_l1 = my.shl(shift);
    let my_l2 = my.shl(shift * 2);
    let my_l3 = my.shl(shift * 3);
    let my_l4 = my.shl(shift * 4);

    let occupied = my.bit_or(op);
    let empty = occupied.not();

    let empty_l1 = empty.shl(shift);
    let empty_l2 = empty.shl(shift * 2);
    let empty_l3 = empty.shl(shift * 3);
    let empty_l4 = empty.shl(shift * 4);

    let empty_r1 = empty.shr(shift);
    let empty_r2 = empty.shr(shift * 2);

    let five = my
        .bit_and(&my_l1)
        .bit_and(&my_l2)
        .bit_and(&my_l3)
        .bit_and(&my_l4);

    if !five.is_empty() {
        return SCORE_FIVE;
    }

    let four = my.bit_and(&my_l1).bit_and(&my_l2).bit_and(&my_l3);

    let empty_left = empty_r1;
    let empty_right = empty_l4;

    let open_four = four.bit_and(&empty_left).bit_and(&empty_right);

    let dead_four_left = four.bit_and(&empty_left).and_not(&open_four);
    let dead_four_right = four.bit_and(&empty_right).and_not(&open_four);

    let gap_four_1 = my
        .bit_and(&empty_l1)
        .bit_and(&my_l2)
        .bit_and(&my_l3)
        .bit_and(&my_l4);

    let gap_four_2 = my
        .bit_and(&my_l1)
        .bit_and(&empty_l2)
        .bit_and(&my_l3)
        .bit_and(&my_l4);

    score += open_four.iter_ones().count() as i32 * SCORE_OPEN_FOUR;
    score += (dead_four_left.iter_ones().count() as i32
        + dead_four_right.iter_ones().count() as i32
        + gap_four_1.iter_ones().count() as i32
        + gap_four_2.iter_ones().count() as i32)
        * SCORE_DEAD_FOUR;

    let three = my.bit_and(&my_l1).bit_and(&my_l2);

    let gap_three_1011 = my.bit_and(&empty_l1).bit_and(&my_l2).bit_and(&my_l3);
    let gap_three_1101 = my.bit_and(&my_l1).bit_and(&empty_l2).bit_and(&my_l3);

    let empty_right_3 = empty_l3;
    let open_three_pure = three.bit_and(&empty_left).bit_and(&empty_right_3);
    let dead_three_left = three.bit_and(&empty_left).and_not(&open_three_pure);
    let dead_three_right = three.bit_and(&empty_right_3).and_not(&open_three_pure);

    let empty_right_4 = empty_l4;

    let open_gap_1011 = gap_three_1011.bit_and(&empty_left).bit_and(&empty_right_4);
    let dead_gap_1011 = gap_three_1011
        .bit_and(&empty_left.bit_or(&empty_right_4))
        .and_not(&open_gap_1011);

    let open_gap_1101 = gap_three_1101.bit_and(&empty_left).bit_and(&empty_right_4);
    let dead_gap_1101 = gap_three_1101
        .bit_and(&empty_left.bit_or(&empty_right_4))
        .and_not(&open_gap_1101);

    let open_three_count = open_three_pure.iter_ones().count()
        + open_gap_1011.iter_ones().count()
        + open_gap_1101.iter_ones().count();

    let dead_three_count = dead_three_left.iter_ones().count()
        + dead_three_right.iter_ones().count()
        + dead_gap_1011.iter_ones().count()
        + dead_gap_1101.iter_ones().count();

    score += open_three_count as i32 * SCORE_OPEN_THREE;
    score += dead_three_count as i32 * SCORE_DEAD_THREE;

    let two = my.bit_and(&my_l1);
    let empty_right_2 = empty_l2;
    let open_two = two.bit_and(&empty_left).bit_and(&empty_right_2);
    let dead_two = two
        .bit_and(&empty_left.bit_or(&empty_right_2))
        .and_not(&open_two);

    score += open_two.iter_ones().count() as i32 * SCORE_OPEN_TWO;
    score += dead_two.iter_ones().count() as i32 * SCORE_DEAD_TWO;

    score
}
