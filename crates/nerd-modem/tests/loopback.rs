//! The whole modem in a loop: a random body goes through `encode_frame`, `sound`, a preset of the
//! channel simulator and the [`Receiver`], and must come out again. No audio hardware is involved.
//!
//! Each row of a table is a preset with its noise and clock drift, a body length, and the least share of
//! its trials that must succeed. A trial is fixed by its seed: it makes the body, the silence before
//! the message and everything else the channel does.
//!
//! There are two tiers:
//!
//! ```sh
//! cargo test -p nerd-modem --test loopback                 # fast: runs by default, and in CI
//! cargo test -p nerd-modem --test loopback -- --ignored    # slow: many more trials, some minutes
//! ```
//!
//! A failing row prints, for each failed trial, a command that runs that trial alone and shows what the
//! receiver reported. It sets `NERD_LOOPBACK_TRIAL` to `preset,snr_db,drift_ppm,len,seed`.
//!
//! The minimum rates are regression floors for these seeds, measured on this receiver. They are not a
//! promise about real rooms.

use std::env;

use nerd_channel::presets::{ADJUSTABLE, Conditions};
use nerd_modem::frame::{Kind, encode_frame, sound};
use nerd_modem::profile::Profile;
use nerd_modem::{Event, Receiver};
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{RngCore, SeedableRng};

const FAST_TRIALS: u64 = 8;
const SLOW_TRIALS: u64 = 50;
const TRIAL_VARIABLE: &str = "NERD_LOOPBACK_TRIAL";

#[derive(Clone, Copy)]
struct Row {
    preset: &'static str,
    conditions: Conditions,
    len: usize,
    min_percent: u64,
}

const fn row(
    preset: &'static str,
    snr_db: f64,
    drift_ppm: f64,
    len: usize,
    min_percent: u64,
) -> Row {
    Row {
        preset,
        conditions: Conditions { snr_db, drift_ppm },
        len,
        min_percent,
    }
}

/// For each preset: its usual conditions, the three drifts, and much more noise than usual.
///
/// `hostile` is the exception. No receiver is promised to decode it, and only the empty body, which is a
/// header alone, always arrives.
#[rustfmt::skip]
const FAST: &[Row] = &[
    row("quiet_desk", 30.0, 0.0, 48, 100),
    row("quiet_desk", 30.0, 0.0, 560, 100),
    row("quiet_desk", 30.0, -100.0, 84, 100),
    row("quiet_desk", 30.0, 100.0, 84, 100),
    row("quiet_desk", 12.0, 0.0, 48, 100),

    row("office", 20.0, 20.0, 48, 100),
    row("office", 20.0, 20.0, 560, 100),
    row("office", 20.0, -100.0, 84, 100),
    row("office", 20.0, 0.0, 84, 100),
    row("office", 20.0, 100.0, 84, 100),
    row("office", 5.0, 20.0, 48, 100),

    row("cafe", 10.0, 40.0, 48, 100),
    row("cafe", 10.0, 40.0, 560, 100),
    row("cafe", 10.0, -100.0, 84, 100),
    row("cafe", 10.0, 0.0, 84, 100),
    row("cafe", 10.0, 100.0, 84, 100),
    row("cafe", -2.0, 40.0, 48, 100),

    row("echoey_kitchen", 25.0, 0.0, 48, 100),
    row("echoey_kitchen", 25.0, 0.0, 560, 100),
    row("echoey_kitchen", 25.0, -100.0, 84, 100),
    row("echoey_kitchen", 25.0, 100.0, 84, 100),
    row("echoey_kitchen", 7.0, 0.0, 48, 100),

    row("laptop_to_laptop_1m", 25.0, 100.0, 48, 100),
    row("laptop_to_laptop_1m", 25.0, 100.0, 560, 100),
    row("laptop_to_laptop_1m", 25.0, -100.0, 84, 100),
    row("laptop_to_laptop_1m", 25.0, 0.0, 84, 100),
    row("laptop_to_laptop_1m", 25.0, 100.0, 84, 100),
    row("laptop_to_laptop_1m", 10.0, 100.0, 48, 100),

    row("hostile", 6.0, -150.0, 0, 100),
    row("hostile", 6.0, -150.0, 48, 50),
    row("hostile", 6.0, -100.0, 84, 50),
    row("hostile", 6.0, 0.0, 84, 50),
    row("hostile", 6.0, 100.0, 84, 50),
];

/// The body lengths of the slow tier: none, M1, a short M2 and the longest.
const LENGTHS: [usize; 4] = [0, 48, 84, 560];
const DRIFTS: [f64; 3] = [-100.0, 0.0, 100.0];

/// A preset at one noise level, with the least percentage for each of the [`LENGTHS`]. The slow tier
/// runs every length with every one of the [`DRIFTS`].
#[rustfmt::skip]
const SLOW: &[(&str, f64, [u64; 4])] = &[
    ("quiet_desk", 30.0, [100, 100, 100, 100]),
    ("quiet_desk", 12.0, [95, 95, 95, 95]),
    ("office", 20.0, [95, 95, 95, 95]),
    ("office", 5.0, [95, 95, 95, 95]),
    ("cafe", 10.0, [95, 95, 95, 95]),
    ("cafe", -2.0, [90, 90, 90, 90]),
    ("cafe", -8.0, [90, 60, 60, 60]),
    ("echoey_kitchen", 25.0, [95, 95, 95, 95]),
    ("echoey_kitchen", 7.0, [95, 95, 95, 95]),
    ("laptop_to_laptop_1m", 25.0, [95, 90, 90, 90]),
    ("laptop_to_laptop_1m", 7.0, [95, 85, 85, 85]),
    ("hostile", 6.0, [95, 55, 50, 35]),
];

/// Runs one trial. Gives the events, and whether the body and nothing else came out.
fn trial(receiver: &mut Receiver, row: &Row, seed: u64) -> (Vec<Event>, bool) {
    let profile = Profile::AUDIBLE;
    let mut body = vec![0; row.len];
    ChaCha8Rng::seed_from_u64(seed).fill_bytes(&mut body);
    let frame = encode_frame(Kind::M2, &profile, &body);
    assert!(frame.is_ok(), "a body of {} bytes is too long", row.len);
    let message = sound(&frame.unwrap_or_default(), &profile);

    let channel = ADJUSTABLE.iter().find(|(name, ..)| *name == row.preset);
    assert!(channel.is_some(), "no preset {}", row.preset);
    let Some((_, _, channel)) = channel else {
        unreachable!();
    };
    let heard = channel(seed, row.conditions).run(&message);

    let mut events: Vec<Event> = heard
        .chunks(4_800)
        .flat_map(|piece| receiver.push(piece))
        .collect();
    events.extend(receiver.finish());

    let mut frames = events.iter().filter_map(|event| match event {
        Event::Frame(frame) => Some(&frame.body),
        _ => None,
    });
    let delivered = frames.next() == Some(&body) && frames.next().is_none();
    (events, delivered)
}

/// Runs the rows and fails with all of those that stay below their minimum.
fn check(rows: impl IntoIterator<Item = Row>, trials: u64) {
    let mut receiver = Receiver::new(&Profile::AUDIBLE);
    let mut report = String::new();
    for row in rows {
        let failed: Vec<u64> = (0..trials)
            .filter(|&seed| !trial(&mut receiver, &row, seed).1)
            .collect();
        let succeeded = trials - failed.len() as u64;
        if succeeded * 100 >= row.min_percent * trials {
            continue;
        }
        let Row {
            preset,
            conditions: Conditions { snr_db, drift_ppm },
            len,
            min_percent,
        } = row;
        report += &format!(
            "\npreset {preset}, SNR {snr_db} dB, drift {drift_ppm} ppm, {len} bytes: \
             {succeeded} of {trials} trials succeeded, at least {min_percent} % must\n"
        );
        for seed in failed {
            report += &format!(
                "  seed {seed}: {TRIAL_VARIABLE}={preset},{snr_db},{drift_ppm},{len},{seed} \
                 cargo test -p nerd-modem --test loopback one_trial -- --nocapture\n"
            );
        }
    }
    assert!(report.is_empty(), "{report}");
}

fn fast_rows(preset: &str) -> impl Iterator<Item = Row> {
    FAST.iter().copied().filter(move |row| row.preset == preset)
}

fn slow_rows(preset: &'static str) -> impl Iterator<Item = Row> {
    let levels = SLOW.iter().filter(move |level| level.0 == preset);
    levels.flat_map(|&(preset, snr_db, minima)| {
        LENGTHS.into_iter().zip(minima).flat_map(move |(len, min)| {
            DRIFTS.map(|drift_ppm| row(preset, snr_db, drift_ppm, len, min))
        })
    })
}

/// A test for each preset in each tier, so that they run beside each other.
macro_rules! tiers {
    ($($preset:ident),*) => {
        const TESTED: &[&str] = &[$(stringify!($preset)),*];

        mod fast {
            $(
                #[test]
                fn $preset() {
                    super::check(super::fast_rows(stringify!($preset)), super::FAST_TRIALS);
                }
            )*
        }

        mod slow {
            $(
                #[test]
                #[ignore = "slow: 50 trials for every noise level, length and drift"]
                fn $preset() {
                    super::check(super::slow_rows(stringify!($preset)), super::SLOW_TRIALS);
                }
            )*
        }
    };
}

tiers!(
    quiet_desk,
    office,
    cafe,
    echoey_kitchen,
    laptop_to_laptop_1m,
    hostile
);

#[test]
fn every_preset_is_tested_and_succeeds_every_time_at_its_usual_conditions() {
    let names: Vec<&str> = ADJUSTABLE.iter().map(|preset| preset.0).collect();
    assert_eq!(TESTED, names);
    for (name, usual, _) in ADJUSTABLE {
        assert!(
            fast_rows(name).any(|row| row.conditions == usual && row.min_percent == 100),
            "{name} has no row at {usual:?} that must always succeed"
        );
        assert!(slow_rows(name).next().is_some(), "{name} has no slow rows");
    }
}

/// In this trial the steps of the Air Book give a wrong body, and only the doubts of the demodulator
/// lead to the sent one.
#[test]
fn doubts_outvote_a_wrong_body_between_laptops() {
    let row = row("laptop_to_laptop_1m", 25.0, 100.0, 84, 100);
    let (events, delivered) = trial(&mut Receiver::new(&Profile::AUDIBLE), &row, 17);
    assert!(delivered, "{events:?}");
}

/// Runs the trial that `NERD_LOOPBACK_TRIAL` names, and does nothing without it.
#[test]
fn one_trial() {
    let Ok(text) = env::var(TRIAL_VARIABLE) else {
        return;
    };
    let fields: Vec<&str> = text.split(',').collect();
    let parsed = match fields[..] {
        [preset, snr_db, drift_ppm, len, seed] => ADJUSTABLE
            .iter()
            .find(|known| known.0 == preset)
            .and_then(|known| {
                let conditions = (snr_db.parse().ok()?, drift_ppm.parse().ok()?);
                let row = row(known.0, conditions.0, conditions.1, len.parse().ok()?, 100);
                Some((row, seed.parse::<u64>().ok()?))
            }),
        _ => None,
    };
    assert!(
        parsed.is_some(),
        "{TRIAL_VARIABLE} is not preset,snr_db,drift_ppm,len,seed: {text}"
    );
    let Some((row, seed)) = parsed else {
        unreachable!();
    };
    let (events, delivered) = trial(&mut Receiver::new(&Profile::AUDIBLE), &row, seed);
    for event in events {
        if !matches!(event, Event::Searching { .. } | Event::Progress { .. }) {
            println!("{event:?}");
        }
    }
    assert!(delivered, "the body did not arrive: {text}");
}
