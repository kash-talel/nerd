//! Named channels: whole pipelines that stand for a situation.
//!
//! Each function returns a new [`Channel`] for a seed; the same seed gives the same recording. The
//! values are plausible choices, not measurements of particular rooms or machines.
//!
//! The stages are in the order the sound meets them: an unknown start, the sender's clock, the
//! speaker and microphone, the room, hiss, sudden noises, and then what the recording machine does to
//! the samples. Hiss comes before the bursts, so that they do not count as signal when
//! [`Awgn`] measures it.
//!
//! Every preset ends with a [`Clip`] at 1, as a recording cannot hold a larger sample.
//!
//! A test that sweeps the noise or the clocks takes a preset from [`ADJUSTABLE`] and gives it other
//! [`Conditions`]. Everything else about the situation stays.

use crate::{
    Agc, Awgn, Bursts, Channel, Clip, ClockDrift, Gain, LaptopResponse, NoiseSuppressor, Offset,
    RoomEcho,
};

/// A preset: the channel for a seed.
pub type Preset = fn(u64) -> Channel;

/// Every preset with its name, for tests and tools that run them all.
pub const ALL: [(&str, Preset); 6] = [
    ("quiet_desk", quiet_desk),
    ("office", office),
    ("cafe", cafe),
    ("echoey_kitchen", echoey_kitchen),
    ("laptop_to_laptop_1m", laptop_to_laptop_1m),
    ("hostile", hostile),
];

/// The two numbers of a preset that a test may want to vary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Conditions {
    /// The signal-to-noise ratio of the preset's hiss, as [`Awgn::snr_db`].
    pub snr_db: f64,
    /// How far the sender's clock is ahead, as [`ClockDrift::ppm`]. At 0 the preset has no such stage.
    pub drift_ppm: f64,
}

/// A preset for a seed, with other [`Conditions`] than its usual ones.
pub type Adjustable = fn(u64, Conditions) -> Channel;

/// Every preset with its name, the conditions that stand for its situation, and the channel for any
/// others. The names and their order are those of [`ALL`].
pub const ADJUSTABLE: [(&str, Conditions, Adjustable); 6] = [
    ("quiet_desk", QUIET_DESK, quiet_desk_in),
    ("office", OFFICE, office_in),
    ("cafe", CAFE, cafe_in),
    ("echoey_kitchen", ECHOEY_KITCHEN, echoey_kitchen_in),
    ("laptop_to_laptop_1m", LAPTOPS, laptop_to_laptop_1m_in),
    ("hostile", HOSTILE, hostile_in),
];

const fn conditions(snr_db: f64, drift_ppm: f64) -> Conditions {
    Conditions { snr_db, drift_ppm }
}

const QUIET_DESK: Conditions = conditions(30.0, 0.0);
const OFFICE: Conditions = conditions(20.0, 20.0);
const CAFE: Conditions = conditions(10.0, 40.0);
const ECHOEY_KITCHEN: Conditions = conditions(25.0, 0.0);
const LAPTOPS: Conditions = conditions(25.0, 100.0);
const HOSTILE: Conditions = conditions(6.0, -150.0);

/// Up to a second before the message and up to half a second after it.
fn unknown_start(seed: u64) -> Channel {
    Channel::new(seed).then(Offset {
        leading_silence: 0..=48_000,
        trailing_silence: 4_800..=24_000,
    })
}

/// [`unknown_start`], then the sender's clock, if it differs at all.
fn sender(seed: u64, drift_ppm: f64) -> Channel {
    let channel = unknown_start(seed);
    if drift_ppm == 0.0 {
        channel
    } else {
        channel.then(ClockDrift { ppm: drift_ppm })
    }
}

/// The easiest one. Two devices close together on a desk in a quiet, soft room: a short echo
/// ([`RoomEcho::dry`]) and faint hiss, 30 dB SNR. No clock drift.
#[must_use]
pub fn quiet_desk(seed: u64) -> Channel {
    quiet_desk_in(seed, QUIET_DESK)
}

fn quiet_desk_in(seed: u64, conditions: Conditions) -> Channel {
    sender(seed, conditions.drift_ppm)
        .then(RoomEcho::dry())
        .then(Awgn {
            snr_db: conditions.snr_db,
        })
        .then(Clip { level: 1.0 })
}

/// A furnished office: clocks 20 ppm apart, the echo of [`RoomEcho::living_room`], hiss at 20 dB SNR
/// (ventilation and computers) and somebody typing nearby, 4 clicks a second.
#[must_use]
pub fn office(seed: u64) -> Channel {
    office_in(seed, OFFICE)
}

fn office_in(seed: u64, conditions: Conditions) -> Channel {
    sender(seed, conditions.drift_ppm)
        .then(RoomEcho::living_room())
        .then(Awgn {
            snr_db: conditions.snr_db,
        })
        .then(Bursts {
            rate_hz: 4.0,
            duration_ms: 15.0,
            level_db: -24.0,
        })
        .then(Clip { level: 1.0 })
}

/// A café: clocks 40 ppm apart, a room that rings for 0.6 s, loud background at 10 dB SNR and cups
/// and spoons once a second. The background is hiss: voices and music are **not** modelled.
#[must_use]
pub fn cafe(seed: u64) -> Channel {
    cafe_in(seed, CAFE)
}

fn cafe_in(seed: u64, conditions: Conditions) -> Channel {
    sender(seed, conditions.drift_ppm)
        .then(RoomEcho {
            rt60_s: 0.6,
            direct_to_reverb_db: 3.0,
            early_reflections: 6,
        })
        .then(Awgn {
            snr_db: conditions.snr_db,
        })
        .then(Bursts {
            rate_hz: 1.0,
            duration_ms: 40.0,
            level_db: -14.0,
        })
        .then(Clip { level: 1.0 })
}

/// A kitchen with hard surfaces: the echo of [`RoomEcho::kitchen`], little hiss (25 dB SNR) and now
/// and then a cupboard door or a pan.
#[must_use]
pub fn echoey_kitchen(seed: u64) -> Channel {
    echoey_kitchen_in(seed, ECHOEY_KITCHEN)
}

fn echoey_kitchen_in(seed: u64, conditions: Conditions) -> Channel {
    sender(seed, conditions.drift_ppm)
        .then(RoomEcho::kitchen())
        .then(Awgn {
            snr_db: conditions.snr_db,
        })
        .then(Bursts {
            rate_hz: 0.3,
            duration_ms: 150.0,
            level_db: -10.0,
        })
        .then(Clip { level: 1.0 })
}

/// The normal use: one laptop sends to another a metre away. Clocks 100 ppm apart, the small speaker
/// and microphone of [`LaptopResponse`], the echo of a furnished room with a weaker direct sound, hiss
/// at 25 dB SNR.
#[must_use]
pub fn laptop_to_laptop_1m(seed: u64) -> Channel {
    laptop_to_laptop_1m_in(seed, LAPTOPS)
}

fn laptop_to_laptop_1m_in(seed: u64, conditions: Conditions) -> Channel {
    sender(seed, conditions.drift_ppm)
        .then(LaptopResponse)
        .then(RoomEcho {
            rt60_s: 0.4,
            direct_to_reverb_db: 3.0,
            early_reflections: 5,
        })
        .then(Awgn {
            snr_db: conditions.snr_db,
        })
        .then(Clip { level: 1.0 })
}

/// Everything at once, worse than any room a user should expect: a slow sender clock (-150 ppm), the
/// laptop's speaker and microphone, a tiled bathroom, a quieter signal (-6 dB), hiss at 6 dB SNR, two
/// loud noises a second, clipping at 0.6, and an operating system that rides the gain and suppresses
/// steady sounds. Every stage but [`Mix`](crate::Mix), which needs a signal from the test. A receiver
/// is not promised to decode this.
#[must_use]
pub fn hostile(seed: u64) -> Channel {
    hostile_in(seed, HOSTILE)
}

fn hostile_in(seed: u64, conditions: Conditions) -> Channel {
    sender(seed, conditions.drift_ppm)
        .then(LaptopResponse)
        .then(RoomEcho::bathroom())
        .then(Gain { db: -6.0 })
        .then(Awgn {
            snr_db: conditions.snr_db,
        })
        .then(Bursts {
            rate_hz: 2.0,
            duration_ms: 50.0,
            level_db: -8.0,
        })
        .then(Clip { level: 0.6 })
        .then(Agc {
            attack_ms: 5.0,
            release_ms: 300.0,
            target_db: -18.0,
        })
        .then(NoiseSuppressor {
            after_ms: 500.0,
            attenuation_db: 18.0,
        })
        .then(Clip { level: 1.0 })
}

#[cfg(test)]
mod tests;
