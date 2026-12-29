//! Any samples, NaN and infinity included: every symbol inside the recording gives four half bytes and
//! confidences within their range, and a symbol that is not completely inside gives an error.

#![no_main]

use libfuzzer_sys::fuzz_target;
use nerd_fuzz::Recording;
use nerd_modem::demodulate::{AudioTooShort, MAX_CONFIDENCE, demodulate};
use nerd_modem::profile::Profile;

/// Two symbols, one for each grid of tones.
const LEN: usize = 2 * Profile::AUDIBLE.symbol_len();

fuzz_target!(|input: &[u8]| {
    let Some(Recording { start, samples }) = Recording::parse(input) else {
        return;
    };
    // Empty if there are no samples to repeat.
    let samples: Vec<f32> = samples.into_iter().cycle().take(LEN).collect();
    let fits = |start: usize| start + Profile::AUDIBLE.tone_len <= samples.len();

    match demodulate(&samples, &[0, start], &Profile::AUDIBLE) {
        Ok(symbols) => {
            assert!(fits(0) && fits(start));
            assert_eq!(symbols.len(), 2);
            for symbol in symbols {
                assert!(symbol.nibbles.iter().all(|&nibble| nibble < 16));
                assert!(
                    symbol
                        .confidence
                        .iter()
                        .all(|confidence| (1.0..=MAX_CONFIDENCE).contains(confidence))
                );
            }
        }
        Err(AudioTooShort { symbol: 0 }) => assert!(!fits(0)),
        Err(AudioTooShort { symbol }) => assert!(symbol == 1 && fits(0) && !fits(start)),
    }
});
