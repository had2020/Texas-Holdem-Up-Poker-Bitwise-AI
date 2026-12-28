use crate::helpers::*;

#[inline(always)]
pub fn hand_rank_eval(flop0: u16, flop1: u16, flop2: u16, hole0: u16, hole1: u16) -> u16 {
    // https://officialpokerrules.com/hand-rankings/

    const NUM_MASK: u16 = 0b1_1111_1111_1111;
    const SYMBOL_MASK: u16 = 0b0_0000_0000_0000_011;

    // Royal Flush
    {
        let f0_ace = (((flop0 & NUM_MASK) ^ CardNum::Ace as u16) == 0) as u16;
        let f0_king = (((flop0 & NUM_MASK) ^ CardNum::King as u16) == 0) as u16;
        let f0_queen = (((flop0 & NUM_MASK) ^ CardNum::Queen as u16) == 0) as u16;
        let f0_jack = (((flop0 & NUM_MASK) ^ CardNum::Jack as u16) == 0) as u16;
        let f0_ten = (((flop0 & NUM_MASK) ^ CardNum::Ten as u16) == 0) as u16;
        let f0_sym = flop0 & SYMBOL_MASK;

        let f1_ace = (((flop1 & NUM_MASK) ^ CardNum::Ace as u16) == 0) as u16;
        let f1_king = (((flop1 & NUM_MASK) ^ CardNum::King as u16) == 0) as u16;
        let f1_queen = (((flop1 & NUM_MASK) ^ CardNum::Queen as u16) == 0) as u16;
        let f1_jack = (((flop1 & NUM_MASK) ^ CardNum::Jack as u16) == 0) as u16;
        let f1_ten = (((flop1 & NUM_MASK) ^ CardNum::Ten as u16) == 0) as u16;
        let f1_sym = flop1 & SYMBOL_MASK;

        let f2_ace = (((flop2 & NUM_MASK) ^ CardNum::Ace as u16) == 0) as u16;
        let f2_king = (((flop2 & NUM_MASK) ^ CardNum::King as u16) == 0) as u16;
        let f2_queen = (((flop2 & NUM_MASK) ^ CardNum::Queen as u16) == 0) as u16;
        let f2_jack = (((flop2 & NUM_MASK) ^ CardNum::Jack as u16) == 0) as u16;
        let f2_ten = (((flop2 & NUM_MASK) ^ CardNum::Ten as u16) == 0) as u16;
        let f2_sym = flop2 & SYMBOL_MASK;

        let h0_ace = (((hole0 & NUM_MASK) ^ CardNum::Ace as u16) == 0) as u16;
        let h0_king = (((hole0 & NUM_MASK) ^ CardNum::King as u16) == 0) as u16;
        let h0_queen = (((hole0 & NUM_MASK) ^ CardNum::Queen as u16) == 0) as u16;
        let h0_jack = (((hole0 & NUM_MASK) ^ CardNum::Jack as u16) == 0) as u16;
        let h0_ten = (((hole0 & NUM_MASK) ^ CardNum::Ten as u16) == 0) as u16;
        let h0_sym = hole0 & SYMBOL_MASK;

        let h1_ace = (((hole1 & NUM_MASK) ^ CardNum::Ace as u16) == 0) as u16;
        let h1_king = (((hole1 & NUM_MASK) ^ CardNum::King as u16) == 0) as u16;
        let h1_queen = (((hole1 & NUM_MASK) ^ CardNum::Queen as u16) == 0) as u16;
        let h1_jack = (((hole1 & NUM_MASK) ^ CardNum::Jack as u16) == 0) as u16;
        let h1_ten = (((hole1 & NUM_MASK) ^ CardNum::Ten as u16) == 0) as u16;
        let h1_sym = hole1 & SYMBOL_MASK;

        let has_ace = f0_ace | f1_ace | f2_ace | h0_ace | h1_ace;
        let has_king = f0_king | f1_king | f2_king | h0_king | h1_king;
        let has_queen = f0_queen | f1_queen | f2_queen | h0_queen | h1_queen;
        let has_jack = f0_jack | f1_jack | f2_jack | h0_jack | h1_jack;
        let has_ten = f0_ten | f1_ten | f2_ten | h0_ten | h1_ten;
        let same_sym =
            (f0_sym ^ f1_sym) | (f0_sym ^ f2_sym) | (f0_sym ^ h0_sym) | (f0_sym ^ h1_sym);

        let royal_flush = has_ace | has_king | has_queen | has_jack | has_ten | same_sym;
        if royal_flush == 0 {
            return 0b111_1111_11;
        } else {
            //Stright Flush

            let f0_z = (flop0 & NUM_MASK).count_ones();
            let f1_z = (flop1 & NUM_MASK).count_ones();
            let f2_z = (flop2 & NUM_MASK).count_ones();
            let h0_z = (hole0 & NUM_MASK).count_ones();
            let h1_z = (hole1 & NUM_MASK).count_ones();

            let pass: u64 =
                (1u64 << f0_z) | (1u64 << f1_z) | (1u64 << f2_z) | (1u64 << h0_z) | (1u64 << h1_z);

            if ((pass >> pass.trailing_zeros()) == 0b1_1111) && (same_sym == 0) {
                return 0b111_1111_10;
            } else {
                // Four Of a Kind
                let mut nums_acc = [1_u8; 17];
                nums_acc[flop0.count_zeros() as usize] <<= 1;
                nums_acc[flop1.count_zeros() as usize] <<= 1;
                nums_acc[flop2.count_zeros() as usize] <<= 1;
                nums_acc[hole0.count_zeros() as usize] <<= 1;
                nums_acc[hole1.count_zeros() as usize] <<= 1;

                let mut four_kind: bool = false;
                for i in 0..13 {
                    if nums_acc[i] > 3 {
                        four_kind = true;
                    }
                }
                if four_kind {
                    return 0b111_1111_00;
                } else {
                    // Full House
                    let mut three_kind: bool = false;
                    let mut two_kind: bool = false;
                    for i in 0..13 {
                        if nums_acc[i] == 3 {
                            three_kind = true;
                        } else if nums_acc[i] == 2 {
                            two_kind = true;
                        }
                    }
                    if three_kind && two_kind {
                        return 0b111_1110_00;
                    } else {
                        // Flush
                        if same_sym == 0 {
                            return 0b111_1100_00;
                        } else {
                            // Straight
                            let f0_z = (flop0 & NUM_MASK).count_ones();
                            let f1_z = (flop1 & NUM_MASK).count_ones();
                            let f2_z = (flop2 & NUM_MASK).count_ones();
                            let h0_z = (hole0 & NUM_MASK).count_ones();
                            let h1_z = (hole1 & NUM_MASK).count_ones();

                            let pass: u64 = (1u64 << f0_z)
                                | (1u64 << f1_z)
                                | (1u64 << f2_z)
                                | (1u64 << h0_z)
                                | (1u64 << h1_z);

                            if (pass >> pass.trailing_zeros()) == 0b1_1111 {
                                return 0b111_1000_00;
                            } else {
                                // Three Of a Kind
                                let mut three_kind: bool = false;
                                for i in 0..13 {
                                    if nums_acc[i] > 2 {
                                        three_kind = true;
                                    }
                                }
                                if three_kind {
                                    return 0b111_0000_00;
                                } else {
                                    // Two Pair
                                    let mut two_kind = 0;
                                    for i in 0..13 {
                                        if nums_acc[i] > 1 {
                                            two_kind += 1;
                                        }
                                    }
                                    if two_kind == 2 {
                                        return 0b110_0000_00;
                                    } else {
                                        // One Pair
                                        let mut two_kind: bool = false;
                                        for i in 0..13 {
                                            if nums_acc[i] > 1 {
                                                two_kind = true;
                                            }
                                        }
                                        if two_kind {
                                            return 0b100_0000_00;
                                        } else {
                                            // High Card
                                            return 0;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn best_set_of_seven_cards(
    flop0: u16,
    flop1: u16,
    flop2: u16,
    hole0: u16,
    hole1: u16,
    turn: u16,
    river: u16,
) -> u16 {
    let cards: [u16; 7] = [flop0, flop1, flop2, hole0, hole1, turn, river];
    let mut best_rank = 0;
    let mut best_combo = 0;

    for combo in 0..3125 {
        let i0 = combo % 7;
        let i1 = (combo / 7) % 7;
        let i2 = (combo / 49) % 7;
        let i3 = (combo / 343) % 7;
        let i4 = (combo / 2401) % 7;

        let unique_mask = (1u8 << i0) | (1u8 << i1) | (1u8 << i2) | (1u8 << i3) | (1u8 << i4);
        if unique_mask.count_ones() != 5 {
            continue;
        }

        let rank = hand_rank_eval(cards[i0], cards[i1], cards[i2], cards[i3], cards[i4]);
        if rank > best_rank {
            best_rank = rank;
            best_combo = combo;
        }
    }
    let i0 = (best_combo % 7) as u16;
    let i1 = ((best_combo / 7) % 7) as u16;
    let i2 = ((best_combo / 49) % 7) as u16;
    let i3 = ((best_combo / 343) % 7) as u16;
    let i4 = ((best_combo / 2401) % 7) as u16;
    return hand_rank_eval(i0, i1, i2, i3, i4);
}
