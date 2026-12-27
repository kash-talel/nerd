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

/// Up to a second before the message and up to half a second after it.
fn unknown_start(seed: u64) -> Channel {
    Channel::new(seed).then(Offset {
        leading_silence: 0..=48_000,
        trailing_silence: 4_800..=24_000,
    })
}

/// The easiest one. Two devices close together on a desk in a quiet, soft room: a short echo
/// ([`RoomEcho::dry`]) and faint hiss, 30 dB SNR. No clock drift.
#[must_use]
pub fn quiet_desk(seed: u64) -> Channel {
    unknown_start(seed)
        .then(RoomEcho::dry())
        .then(Awgn { snr_db: 30.0 })
        .then(Clip { level: 1.0 })
}

/// A furnished office: clocks 20 ppm apart, the echo of [`RoomEcho::living_room`], hiss at 20 dB SNR
/// (ventilation and computers) and somebody typing nearby, 4 clicks a second.
#[must_use]
pub fn office(seed: u64) -> Channel {
    unknown_start(seed)
        .then(ClockDrift { ppm: 20.0 })
        .then(RoomEcho::living_room())
        .then(Awgn { snr_db: 20.0 })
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
    unknown_start(seed)
        .then(ClockDrift { ppm: 40.0 })
        .then(RoomEcho {
            rt60_s: 0.6,
            direct_to_reverb_db: 3.0,
            early_reflections: 6,
        })
        .then(Awgn { snr_db: 10.0 })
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
    unknown_start(seed)
        .then(RoomEcho::kitchen())
        .then(Awgn { snr_db: 25.0 })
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
    unknown_start(seed)
        .then(ClockDrift { ppm: 100.0 })
        .then(LaptopResponse)
        .then(RoomEcho {
            rt60_s: 0.4,
            direct_to_reverb_db: 3.0,
            early_reflections: 5,
        })
        .then(Awgn { snr_db: 25.0 })
        .then(Clip { level: 1.0 })
}

/// Everything at once, worse than any room a user should expect: a slow sender clock (-150 ppm), the
/// laptop's speaker and microphone, a tiled bathroom, a quieter signal (-6 dB), hiss at 6 dB SNR, two
/// loud noises a second, clipping at 0.6, and an operating system that rides the gain and suppresses
/// steady sounds. Every stage but [`Mix`](crate::Mix), which needs a signal from the test. A receiver
/// is not promised to decode this.
#[must_use]
pub fn hostile(seed: u64) -> Channel {
    unknown_start(seed)
        .then(ClockDrift { ppm: -150.0 })
        .then(LaptopResponse)
        .then(RoomEcho::bathroom())
        .then(Gain { db: -6.0 })
        .then(Awgn { snr_db: 6.0 })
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
