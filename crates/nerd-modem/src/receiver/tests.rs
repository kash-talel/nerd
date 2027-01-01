//! The receiver against the batch functions, for any cut of the stream, and its memory.

use nerd_channel::{Awgn, Channel, Gain};
use nerd_fec::header;
use proptest::prelude::*;
use proptest::test_runner::RngSeed;
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{RngCore, SeedableRng};

use super::*;
use crate::demodulate::demodulate;
use crate::frame::{encode_frame, sound};
use crate::modulate::{render, symbols_from_bytes};
use crate::profile::Chirp;
use crate::sync::{lead_in, lead_out};

const AUDIBLE: Profile = Profile::AUDIBLE;
const NOISE_SEED: u64 = 301;
const CUT_SEED: u64 = 302;
const PROPTEST_SEED: u64 = 0x7374_7265;

/// What the module documentation promises for the buffers.
const MAX_BYTES: usize = 6_000_000;

fn message(kind: Kind, body: &[u8]) -> Vec<f32> {
    sound(&encode_frame(kind, &AUDIBLE, body).unwrap(), &AUDIBLE)
}

/// A lead-in and a header with these data bytes, and nothing after it.
fn forged(data: [u8; 8]) -> Vec<f32> {
    let symbols = symbols_from_bytes(&header::encode(data));
    [lead_in(&AUDIBLE), render(&symbols, &AUDIBLE)].concat()
}

/// A header that promises the longest body.
fn greedy() -> Vec<f32> {
    forged([0x6E, 0x64, 1, 1, 2, 0, 0x02, 0x30])
}

fn noise(seed: u64, len: usize, amplitude: f32) -> Vec<f32> {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    (0..len)
        .map(|_| (rng.next_u32() as f32 / u32::MAX as f32 - 0.5) * 2.0 * amplitude)
        .collect()
}

/// All events of a stream that is pushed in pieces of the lengths `cuts`, over and over.
fn receive(samples: &[f32], cuts: impl IntoIterator<Item = usize>) -> Vec<Event> {
    let mut receiver = Receiver::new(&AUDIBLE);
    let mut events = Vec::new();
    let mut rest = samples;
    for cut in cuts {
        let (now, later) = rest.split_at(cut.min(rest.len()));
        events.extend(receiver.push(now));
        rest = later;
        if rest.is_empty() {
            break;
        }
    }
    assert!(rest.is_empty());
    events.extend(receiver.finish());
    events
}

fn random_cuts(seed: u64) -> impl Iterator<Item = usize> {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    std::iter::repeat_with(move || 1 + rng.next_u32() as usize % 4_096)
}

fn bodies(events: &[Event]) -> Vec<&[u8]> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Frame(body) => Some(&body.body[..]),
            _ => None,
        })
        .collect()
}

/// The events that do not depend on time.
fn results(events: Vec<Event>) -> Vec<Event> {
    events
        .into_iter()
        .filter(|event| !matches!(event, Event::Searching { .. } | Event::Progress { .. }))
        .collect()
}

/// The same with the batch functions on the whole recording.
fn batch(samples: &[f32]) -> Vec<Event> {
    let detector = Detector::new(&AUDIBLE);
    let mut events = Vec::new();
    let mut from = 0;
    while let Some(point) = detector.detect(&samples[from..]) {
        let chirp = from + point.sample_index;
        events.push(Event::Locked {
            sync: SyncPoint {
                sample_index: chirp,
                ..point
            },
        });
        let listen = |first: usize, count: usize| {
            let starts: Vec<usize> = (first..first + count)
                .map(|s| chirp + 12_000 + 2_400 * s)
                .collect();
            demodulate(samples, &starts, &AUDIBLE).unwrap_or_default()
        };
        let result = decode_header(&listen(0, 16), &AUDIBLE).and_then(|header| {
            events.push(Event::HeaderDecoded {
                kind: header.kind(),
                len: header.body_len(),
            });
            let body = decode_body(&header, &listen(16, header.body_symbols()))?;
            Ok((header.body_symbols(), body))
        });
        from = match result {
            Ok((symbols, body)) => {
                events.push(Event::Frame(body));
                chirp + 12_000 + 2_400 * (16 + symbols) - 480
            }
            Err(error) => {
                events.push(Event::Failed(error));
                chirp + 9_600
            }
        };
    }
    events
}

#[test]
fn the_events_of_one_message() {
    let samples = [vec![0.0; 24_000], message(Kind::P1, b"hello nerd")].concat();
    let events = receive(&samples, [usize::MAX]);

    let locked = events
        .iter()
        .position(|event| matches!(event, Event::Locked { .. }))
        .unwrap();
    // The chirp ends after 0.7 s and is reported within 0.4 s.
    assert!((7..=11).contains(&locked), "{locked}");
    for event in &events[..5] {
        assert_eq!(
            *event,
            Event::Searching {
                level_db: MIN_LEVEL_DB
            }
        );
    }
    let Event::Locked { sync } = &events[locked] else {
        unreachable!()
    };
    assert_eq!(sync.sample_index, 24_000);
    assert_eq!(
        events[locked + 1],
        Event::HeaderDecoded {
            kind: Kind::P1,
            len: 10
        }
    );
    for done in 1..=16 {
        assert_eq!(
            events[locked + 1 + done],
            Event::Progress {
                symbols_done: done,
                symbols_total: 16
            }
        );
    }
    assert!(matches!(&events[locked + 18], Event::Frame(body) if body.body == b"hello nerd"));
    // Then only the lead-out.
    assert!(
        events[locked + 19..]
            .iter()
            .all(|event| matches!(event, Event::Searching { .. }))
    );
}

/// Without `finish`, and with nothing after the last tone, not even its guard.
#[test]
fn a_frame_comes_with_its_last_tone() {
    for body in [&[][..], &[7; 24], &[7; 560]] {
        let samples = message(Kind::M2, body);
        let end = samples.len() - 4_800 - 480;
        let mut receiver = Receiver::new(&AUDIBLE);
        assert_eq!(bodies(&receiver.push(&samples[..end - 1])).len(), 0);
        assert_eq!(bodies(&receiver.push(&samples[end - 1..end])), [body]);
    }
}

#[test]
fn level_is_the_average_power() {
    for (amplitude, expected) in [(1.0, 0.0), (0.1, -20.0), (9.0, 0.0), (0.0, MIN_LEVEL_DB)] {
        let events = Receiver::new(&AUDIBLE).push(&[amplitude; 9_600]);
        assert_eq!(events.len(), 2);
        for event in events {
            let Event::Searching { level_db } = event else {
                panic!("{event:?}")
            };
            assert!((level_db - expected).abs() < 1e-4, "{level_db}");
        }
    }
}

#[test]
fn two_frames_back_to_back() {
    let (first, second) = (
        message(Kind::M1, &[1; 48]),
        message(Kind::M2, b"hello nerd"),
    );
    // With the lead-out between them, and without it.
    for end in [first.len(), first.len() - 4_800] {
        let samples = [&first[..end], &second].concat();
        let events = receive(&samples, random_cuts(CUT_SEED));
        assert_eq!(bodies(&events), [&[1; 48][..], b"hello nerd"]);
        assert_eq!(results(events), batch(&samples));
    }
}

#[test]
fn garbage_then_a_frame() {
    let good = message(Kind::M1, b"hello nerd");
    let half = &message(Kind::M2, &[3; 100])[..60_000];
    for (name, garbage) in [
        ("noise", noise(NOISE_SEED, 100_000, 0.5)),
        ("loud", vec![f32::MAX; 50_000]),
        ("not numbers", vec![f32::NAN; 50_000]),
        ("infinite", vec![f32::INFINITY; 50_000]),
        ("a chirp", lead_in(&AUDIBLE)[..9_600].to_vec()),
        ("a lead-out", lead_out(&AUDIBLE)),
        ("an aborted message", half.to_vec()),
        ("a forged header", greedy()),
        ("forged headers", greedy().repeat(3)),
        ("a bad header", forged([0x6E, 0x64, 2, 1, 1, 0, 0, 10])),
    ] {
        let samples = [garbage, good.clone()].concat();
        let events = receive(&samples, random_cuts(CUT_SEED));
        assert_eq!(bodies(&events), [b"hello nerd"], "{name}");
        assert_eq!(results(events), batch(&samples), "{name}");
    }
}

/// The forged message is over only long after the real one. This is where the kept sound is needed.
#[test]
fn a_forged_header_does_not_hide_a_message_in_a_live_stream() {
    let samples = [greedy(), message(Kind::M1, &[5; 48]), vec![0.0; 900_000]].concat();
    let mut receiver = Receiver::new(&AUDIBLE);
    let mut events = Vec::new();
    for piece in samples.chunks(480) {
        events.extend(receiver.push(piece));
    }
    assert_eq!(bodies(&events), [[5; 48]]);
    assert!(events.contains(&Event::Failed(FrameError::BodyUncorrectable)));
}

#[test]
fn a_header_that_fails_a_check_is_named() {
    for (data, error) in [
        ([0x6E, 0x65, 1, 1, 1, 0, 0, 0], FrameError::BadMagic),
        (
            [0x6E, 0x64, 2, 1, 1, 0, 0, 0],
            FrameError::UnsupportedVersion,
        ),
        (
            [0x6E, 0x64, 1, 1, 1, 0, 0x02, 0x31],
            FrameError::LengthOverCap,
        ),
    ] {
        let events = results(receive(&forged(data), [usize::MAX]));
        assert_eq!(events.len(), 2);
        assert_eq!(events[1], Event::Failed(error));
    }
}

#[test]
fn a_stream_that_ends_too_early_fails() {
    let samples = message(Kind::M1, &[9; 48]);
    for (end, error) in [
        (9_600, FrameError::HeaderUncorrectable),
        (30_000, FrameError::HeaderUncorrectable),
        (80_000, FrameError::BodyUncorrectable),
        (126_719, FrameError::BodyUncorrectable),
    ] {
        let events = receive(&samples[..end], [usize::MAX]);
        assert_eq!(events.last(), Some(&Event::Failed(error)), "{end}");
        assert_eq!(results(events), batch(&samples[..end]), "{end}");
    }
}

#[test]
fn finish_makes_it_as_good_as_new() {
    let samples = [vec![0.0; 1_000], message(Kind::M1, b"hello nerd")].concat();
    let fresh = receive(&samples, [usize::MAX]);
    let mut receiver = Receiver::new(&AUDIBLE);
    assert_eq!(receiver.finish(), []);
    for before in [&samples[..777], &samples[..50_000], &samples] {
        receiver.push(before);
        receiver.finish();
        let mut events = receiver.push(&samples);
        events.extend(receiver.finish());
        assert_eq!(events, fresh);
    }
}

/// The capacity of a buffer never shrinks, so looking at the end is enough.
#[test]
fn memory_stays_below_the_bound() {
    let bytes = |receiver: &Receiver| {
        receiver.samples.capacity() * size_of::<f32>()
            + receiver.symbols.capacity() * size_of::<SoftSymbol>()
            + receiver.block.capacity() * size_of::<f64>()
            + receiver.detector.bytes()
            + receiver.work.bytes()
    };
    let mut receiver = Receiver::new(&AUDIBLE);
    let at_first = bytes(&receiver);
    println!("{at_first} bytes");
    assert!(at_first < MAX_BYTES);

    // Ten minutes of noise. Searching never keeps more than one block.
    for second in 0..600 {
        for piece in noise(NOISE_SEED + second, 48_000, 0.3).chunks(1_024) {
            for event in receiver.push(piece) {
                assert!(matches!(event, Event::Searching { .. }), "{event:?}");
            }
            assert!(receiver.samples.len() <= receiver.detector.block_len());
        }
    }
    assert_eq!(bytes(&receiver), at_first);

    // The worst case: a forged header, and then sound that is not its body.
    let mut most = 0;
    let attack = [greedy().repeat(3), noise(NOISE_SEED, 1_200_000, 0.3)].concat();
    for piece in attack.chunks(1_024) {
        receiver.push(piece);
        most = most.max(receiver.samples.len());
    }
    assert!(most > 950_000, "{most}");
    assert_eq!(bytes(&receiver), at_first);
}

#[test]
fn debug_shows_no_sound() {
    let mut receiver = Receiver::new(&AUDIBLE);
    receiver.push(&[0.123; 10]);
    assert_eq!(
        format!("{receiver:?}"),
        "Receiver { state: Searching { next: 0 }, samples_kept: 10, .. }"
    );
}

#[test]
fn unusual_profiles_do_not_panic() {
    for (sample_rate, chirp_len, tone_len, max_body_len) in [
        (48_000, 0, 1_920, 560),
        (48_000, 1, 0, 0),
        (48_000, 10, 1, usize::MAX),
        (0, 300, 100, 24),
    ] {
        let profile = Profile {
            sample_rate,
            tone_len,
            guard_len: 0,
            max_body_len,
            lead_in: Chirp {
                len: chirp_len,
                ..AUDIBLE.lead_in
            },
            lead_in_silence: 0,
            ..AUDIBLE
        };
        let mut receiver = Receiver::new(&profile);
        for samples in [&[][..], &[0.5; 1], &noise(NOISE_SEED, 5_000, 1.0)] {
            receiver.push(samples);
            receiver.finish();
        }
    }
}

/// A part of a stream.
fn part() -> impl Strategy<Value = Vec<f32>> {
    let body = proptest::collection::vec(any::<u8>(), 0..=60);
    prop_oneof![
        (any::<u64>(), 0_usize..40_000, 0.0_f32..1.5).prop_map(|(s, len, a)| noise(s, len, a)),
        body.clone().prop_map(|body| message(Kind::M2, &body)),
        (body, 1_usize..100_000).prop_map(|(body, len)| {
            let mut samples = message(Kind::P2, &body);
            samples.truncate(len);
            samples
        }),
        any::<[u8; 8]>().prop_map(forged),
        Just(greedy()),
        Just(vec![f32::NAN; 3_000]),
    ]
}

proptest! {
    // Each case searches several seconds of sound, so fewer than the usual 256.
    #![proptest_config(ProptestConfig {
        cases: 48,
        rng_seed: RngSeed::Fixed(PROPTEST_SEED),
        ..ProptestConfig::default()
    })]

    #[test]
    fn pieces_of_any_size_give_the_same_events(
        parts in proptest::collection::vec(part(), 1..5),
        seed in any::<u64>(),
        snr_db in -12.0..30.0,
    ) {
        let samples = Channel::new(seed)
            .then(Gain { db: -10.0 })
            .then(Awgn { snr_db })
            .run(&parts.concat());
        // The channel may not keep what is not a number, so one more part is added after it.
        let samples = [samples, vec![f32::NEG_INFINITY; 100], parts[0].clone()].concat();

        let whole = receive(&samples, [usize::MAX]);
        prop_assert_eq!(&receive(&samples, random_cuts(seed)), &whole);
        prop_assert_eq!(results(whole), batch(&samples));
    }
}

#[test]
fn pieces_of_one_sample_give_the_same_events() {
    let samples = [greedy(), message(Kind::M1, b"hello nerd")].concat();
    let whole = receive(&samples, [usize::MAX]);
    assert_eq!(receive(&samples, std::iter::repeat(1)), whole);
}
