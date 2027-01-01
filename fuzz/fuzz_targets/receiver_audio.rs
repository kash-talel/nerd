//! Any samples in pieces of any size, NaN and infinity included, alone and on top of a message: the
//! pieces do not change the events, and the events keep to what a header may claim.

#![no_main]

use std::sync::{LazyLock, Mutex};

use libfuzzer_sys::fuzz_target;
use nerd_fuzz::Recording;
use nerd_modem::frame::{FrameError, Kind, encode_frame, sound};
use nerd_modem::profile::Profile;
use nerd_modem::{Event, Receiver};

const PROFILE: Profile = Profile::AUDIBLE;

/// Made once: that takes longer than listening. `finish` makes it as good as new, which this tests too.
static RECEIVER: LazyLock<Mutex<Receiver>> = LazyLock::new(|| Mutex::new(Receiver::new(&PROFILE)));

static MESSAGE: LazyLock<Vec<f32>> = LazyLock::new(|| {
    let symbols = encode_frame(Kind::M1, &PROFILE, b"hello nerd");
    symbols.map_or_else(|_| Vec::new(), |symbols| sound(&symbols, &PROFILE))
});

fuzz_target!(|input: &[u8]| {
    // `start` is the length of a piece here.
    let Some(Recording { start, samples }) = Recording::parse(input) else {
        return;
    };
    // The samples once, then over and over on top of a message.
    let noise = samples
        .iter()
        .copied()
        .cycle()
        .chain(std::iter::repeat(0.0));
    let covered = MESSAGE.iter().zip(noise).map(|(a, b)| a + b);
    let stream: Vec<f32> = samples
        .iter()
        .copied()
        .take(50_000)
        .chain(covered)
        .collect();

    let whole = receive(&stream, stream.len());
    // At least 16, because a call for every sample is slow with the checks of the fuzzer.
    assert_eq!(receive(&stream, start.max(16)), whole);

    let mut expected = None;
    for event in whole {
        match event {
            Event::Searching { level_db } => assert!((-120.0..=0.0).contains(&level_db)),
            Event::Locked { sync } => {
                assert!(sync.sample_index + PROFILE.lead_in.len <= stream.len());
                expected = None;
            }
            Event::HeaderDecoded { len, .. } => {
                assert!(len <= PROFILE.max_body_len);
                expected = Some(len);
            }
            Event::Progress {
                symbols_done,
                symbols_total,
            } => assert!(symbols_done <= symbols_total && symbols_total <= 384),
            Event::Frame(body) => assert_eq!(Some(body.body.len()), expected),
            Event::Failed(error) => {
                assert_eq!(error == FrameError::BodyUncorrectable, expected.is_some());
            }
        }
    }
});

fn receive(stream: &[f32], piece: usize) -> Vec<Event> {
    let Ok(mut receiver) = RECEIVER.lock() else {
        return Vec::new();
    };
    let mut events = Vec::new();
    for piece in stream.chunks(piece) {
        events.extend(receiver.push(piece));
    }
    events.extend(receiver.finish());
    events
}
