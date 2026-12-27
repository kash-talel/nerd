//! Any file: reading it as WAV returns samples within the cap or an error, and samples that were
//! accepted survive writing and reading again bit for bit.

#![no_main]

use std::io::Cursor;

use libfuzzer_sys::fuzz_target;
use nerd_audio::wav;

/// Small, so that an input which declares a long file costs little.
const MAX_SECONDS: u32 = 1;

fuzz_target!(|input: &[u8]| {
    let Ok(samples) = wav::read_from(input, MAX_SECONDS) else {
        return;
    };
    assert!(samples.len() <= (MAX_SECONDS * wav::SAMPLE_RATE) as usize);

    let mut file = Cursor::new(Vec::new());
    assert!(wav::write_to(&mut file, &samples).is_ok());
    let Ok(again) = wav::read_from(file.into_inner().as_slice(), MAX_SECONDS) else {
        panic!("a written file was not read");
    };
    assert!(
        again
            .iter()
            .map(|s| s.to_bits())
            .eq(samples.iter().map(|s| s.to_bits()))
    );
});
