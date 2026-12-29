//! RS(32,8), the code of the header block, as the Air Book defines it (sections 4 and 5.1).
//!
//! The receiver needs the header before it can read anything else, so three quarters of it are parity:
//! 12 of its 32 bytes may be wrong. This module only knows bytes. What they mean, and whether to accept
//! them, is up to the caller: anyone can send a valid header.

use alloc::vec::Vec;
use core::array;

use crate::rs::{DecodeError, ReedSolomon};

/// The number of data bytes in a header.
pub const DATA_LEN: usize = 8;

/// The number of bytes of a header on the air.
pub const ENCODED_LEN: usize = 32;

/// The [`ENCODED_LEN`] bytes to send for a header: `data`, then the parity.
#[must_use]
pub fn encode(data: [u8; DATA_LEN]) -> Vec<u8> {
    code().encode_valid_length(&data)
}

/// Recovers the header from the bytes that arrived, if at most 12 of them are wrong.
///
/// # Errors
///
/// [`DecodeError::Uncorrectable`] if there is too much damage.
pub fn decode(mut received: [u8; ENCODED_LEN]) -> Result<[u8; DATA_LEN], DecodeError> {
    code().decode(&mut received)?;
    Ok(array::from_fn(|i| received[i]))
}

fn code() -> ReedSolomon {
    ReedSolomon::with_valid_parameters(ENCODED_LEN, DATA_LEN)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const DATA: [u8; DATA_LEN] = [0x6E, 0x64, 1, 1, 1, 0, 0, 0x0A];

    #[test]
    fn twelve_wrong_bytes_are_repaired_anywhere() {
        let sent: [u8; ENCODED_LEN] = encode(DATA).try_into().unwrap();
        assert_eq!(decode(sent), Ok(DATA));
        for first in 0..ENCODED_LEN {
            let mut received = sent;
            for i in 0..12 {
                received[(first + 5 * i) % ENCODED_LEN] ^= 0xA5;
            }
            assert_eq!(decode(received), Ok(DATA), "{first}");
            received[(first + 5 * 12) % ENCODED_LEN] ^= 0xA5;
            assert_eq!(decode(received), Err(DecodeError::Uncorrectable), "{first}");
        }
    }
}
