//! Any samples, NaN and infinity included: a chirp that is found lies inside the recording, starts within
//! half a sample of the reported one and stands out by at least the threshold.

#![no_main]

use std::sync::LazyLock;

use libfuzzer_sys::fuzz_target;
use nerd_fuzz::Recording;
use nerd_modem::profile::Profile;
use nerd_modem::sync::{Detector, THRESHOLD_DB};

/// Made once: that takes longer than a search.
static DETECTOR: LazyLock<Detector> = LazyLock::new(|| Detector::new(&Profile::AUDIBLE));

fuzz_target!(|input: &[u8]| {
    let Some(Recording { start, samples }) = Recording::parse(input) else {
        return;
    };
    // `start` zeros, then the samples, over and over. Long enough for several blocks of the search, each
    // of which judges about 13,500 positions.
    let silence = std::iter::repeat_n(0.0, start);
    let samples: Vec<f32> = silence
        .chain(samples.into_iter().cycle())
        .take(70_000)
        .collect();

    if let Some(point) = DETECTOR.detect(&samples) {
        assert!(point.sample_index + Profile::AUDIBLE.lead_in.len <= samples.len());
        assert!((-0.5..=0.5).contains(&point.fractional_offset));
        assert!(point.peak_to_floor_db >= THRESHOLD_DB && point.peak_to_floor_db.is_finite());
    }
});
