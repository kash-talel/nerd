//! The two byte orders of the Air Book (section 5.2): the interleaver between the codes C2 and C1
//! (step 3) and the transmission order after C1 (step 5).
//!
//! Both see the bytes as a matrix with one codeword per row and send it column by column, so bytes
//! that are neighbours on the air belong to different codewords. The ideas are explained in
//! `docs/learn/12-erasures-and-interleaving.md`, part 2.
//!
//! ```
//! use nerd_fec::interleave::{deinterleave, interleave, to_air_order};
//!
//! let rows = *b"abcdABCD"; // two rows of four
//! assert_eq!(interleave(&rows, 4), b"aAbBcCdD");
//! assert_eq!(deinterleave(b"aAbBcCdD", 4), rows);
//!
//! // The transmission order goes through every second column backwards.
//! assert_eq!(to_air_order(&rows, 4), b"aABbcCDd");
//! ```
//!
//! The functions work on any `Copy` type, so that marks can take the same way as the bytes they belong
//! to.
//!
//! **The caller passes whole rows**: a length that is a multiple of `row_len`, as [`circ`](crate::circ)
//! has checked. With any other length nothing panics and the result holds the same items, but the
//! inverse function does not restore their order.

use alloc::vec::Vec;

/// Reads a matrix, stored row by row with `row_len` items in each row, column by column.
pub fn interleave<T: Copy>(rows: &[T], row_len: usize) -> Vec<T> {
    // No row is longer than the whole matrix. This also bounds the loop, and `step_by` needs 1.
    let row_len = row_len.clamp(1, rows.len().max(1));
    (0..row_len)
        .flat_map(|column| rows.iter().skip(column).step_by(row_len).copied())
        .collect()
}

/// Undoes [`interleave`] with the same `row_len`.
pub fn deinterleave<T: Copy>(columns: &[T], row_len: usize) -> Vec<T> {
    // The columns are the rows of the transposed matrix.
    interleave(columns, column_len(columns, row_len))
}

/// Like [`interleave`], but goes through columns 1, 3, 5, … from the last row to the first.
pub fn to_air_order<T: Copy>(rows: &[T], row_len: usize) -> Vec<T> {
    let mut columns = interleave(rows, row_len);
    reverse_odd_columns(&mut columns, row_len);
    columns
}

/// Undoes [`to_air_order`] with the same `row_len`.
pub fn from_air_order<T: Copy>(air: &[T], row_len: usize) -> Vec<T> {
    let mut columns = air.to_vec();
    reverse_odd_columns(&mut columns, row_len);
    deinterleave(&columns, row_len)
}

/// The number of rows, but at least 1, because no function here can step by 0.
fn column_len<T>(items: &[T], row_len: usize) -> usize {
    items.len().checked_div(row_len).unwrap_or(0).max(1)
}

fn reverse_odd_columns<T>(columns: &mut [T], row_len: usize) {
    let column_len = column_len(columns, row_len);
    for column in columns.chunks_exact_mut(column_len).skip(1).step_by(2) {
        column.reverse();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compares every position with the formulas of the Air Book, section 5.2, steps 3 and 5.
    #[test]
    fn orders_match_the_air_book_formulas() {
        for n in 0..=24 {
            for width in [28, 32] {
                let rows: Vec<usize> = (0..n * width).collect();
                let interleaved = interleave(&rows, width);
                let air = to_air_order(&rows, width);
                assert_eq!((interleaved.len(), air.len()), (rows.len(), rows.len()));
                for c in 0..width {
                    for k in 0..n {
                        assert_eq!(interleaved[c * n + k], rows[k * width + c]);
                        let j = if c % 2 == 0 { k } else { n - 1 - k };
                        assert_eq!(air[c * n + k], rows[j * width + c]);
                    }
                }
                assert_eq!(deinterleave(&interleaved, width), rows);
                assert_eq!(from_air_order(&air, width), rows);
            }
        }
    }

    #[test]
    fn uneven_rows_keep_every_item() {
        for len in 0..=20 {
            let items: Vec<usize> = (0..len).collect();
            for row_len in (0..=21).chain([usize::MAX]) {
                for reorder in [interleave, deinterleave, to_air_order, from_air_order] {
                    let mut result = reorder(&items, row_len);
                    result.sort_unstable();
                    assert_eq!(result, items, "{len} items in rows of {row_len}");
                }
            }
        }
    }
}
