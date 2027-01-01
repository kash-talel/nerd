//! The receiver for a stream: samples in pieces of any size, events out (Air Book, section 7).
//!
//! It does what [`Detector::detect`], [`demodulate`](crate::demodulate::demodulate),
//! [`decode_header`] and [`decode_body`] do with a whole recording, one after the other, but it takes the
//! sound as a sound card delivers it. How the sound is cut into pieces does not change the events.
//!
//! ```
//! use nerd_modem::frame::{Kind, encode_frame, sound};
//! use nerd_modem::profile::Profile;
//! use nerd_modem::{Event, Receiver};
//!
//! let profile = Profile::AUDIBLE;
//! let samples = sound(&encode_frame(Kind::M1, &profile, b"hello nerd")?, &profile);
//!
//! let mut receiver = Receiver::new(&profile);
//! let mut bodies = Vec::new();
//! for piece in samples.chunks(1_000) {
//!     for event in receiver.push(piece) {
//!         if let Event::Frame(body) = event {
//!             bodies.push(body.body);
//!         }
//!     }
//! }
//! assert_eq!(bodies, [b"hello nerd"]);
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! # States
//!
//! ```text
//! searching --chirp--> header --7 checks pass--> body --decoded--> searching, from the end of the body
//!                         |                        |
//!                         +--------failure---------+-------------> searching, from just after the chirp
//! ```
//!
//! After a failure the receiver goes **back** in the sound: what it took for a message may have been a
//! false alarm or a forgery that covers a real one. So it keeps the sound since the chirp until the
//! message is complete. Each search starts later than the one before, so this ends.
//!
//! # Memory
//!
//! Everything is allocated in [`Receiver::new`] and never grows, whatever is heard. Most of it is the
//! sound after the chirp of the longest message: 20.05 s, or 3.9 MB, for [`Profile::AUDIBLE`]. With the
//! buffers of the chirp search and the symbols, it is **less than 6 MB**, and the tables of the FFT
//! library add about 1 MB. Besides that, there are only the events that a call returns, and a few kB while
//! a body is decoded.

use std::collections::VecDeque;
use std::fmt;

use nerd_fec::circ;

use crate::demodulate::{SoftSymbol, listen};
use crate::frame::{Body, FrameError, HEADER_SYMBOLS, Header, Kind, decode_body, decode_header};
use crate::input::clean;
use crate::profile::Profile;
use crate::sync::{Detector, SyncPoint, Workspace};

/// The lowest [`level_db`](Event::Searching::level_db), for silence.
pub const MIN_LEVEL_DB: f64 = -120.0;

/// Something that the [`Receiver`] noticed. Everything in it comes from the air and is untrusted.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Another 100 ms of sound arrived, and the receiver is looking for a message.
    Searching {
        /// How loud these 100 ms were: their average power in dB. 0 is the most that samples can have; a
        /// sine wave that reaches from -1 to 1 has -3. At least [`MIN_LEVEL_DB`].
        level_db: f64,
    },
    /// The chirp of a lead-in was found. Its header comes next.
    Locked {
        /// Where the chirp is. `sample_index` counts from the first sample that was pushed (on a 32-bit
        /// system, it starts again at 0 after a day).
        sync: SyncPoint,
    },
    /// The header passed all checks. The body comes next.
    HeaderDecoded {
        /// What the message claims to be.
        kind: Kind,
        /// The number of bytes in the body: at most [`Profile::max_body_len`].
        len: usize,
    },
    /// Another symbol of the body was heard. It may turn out to be wrong.
    Progress {
        /// The number of body symbols so far, from 1.
        symbols_done: usize,
        /// The number of symbols in the body.
        symbols_total: usize,
    },
    /// The body of the last [`HeaderDecoded`](Self::HeaderDecoded), complete.
    Frame(Body),
    /// There is no message after the last [`Locked`](Self::Locked), or it has too much damage.
    Failed(FrameError),
}

/// What the receiver is waiting for. Positions count from the first sample that is kept.
#[derive(Clone, Copy, Debug)]
enum State {
    /// A chirp. Silence is assumed before the first sample that is kept.
    Searching {
        /// The next position where a chirp may start. All before it have been judged.
        next: usize,
    },
    /// The next symbol of the header. The first sample that is kept is the one after the chirp.
    Header,
    /// The next symbol of the body. The first sample that is kept is the one after the chirp.
    Body(Header),
}

/// Finds and decodes the messages in a stream of samples. See the [module](self) text.
///
/// Making one is slow and takes all the memory it will ever need, so keep it.
pub struct Receiver {
    profile: Profile,
    detector: Detector,
    work: Workspace,
    state: State,
    /// The sound that may still be needed, clean.
    samples: VecDeque<f32>,
    /// How many samples were pushed before the first one in `samples`.
    dropped: usize,
    /// The symbols of the header or of the body, as far as they were heard.
    symbols: Vec<SoftSymbol>,
    /// The memory for listening to one symbol.
    block: Vec<f64>,
    level: Level,
}

impl Receiver {
    /// A receiver for messages in `profile`, which has heard nothing yet.
    #[must_use]
    pub fn new(profile: &Profile) -> Self {
        let detector = Detector::new(profile);
        let max_body_len = profile.max_body_len.min(circ::MAX_BODY_LEN);
        // There is no error below the cap.
        let max_body_symbols = circ::program_area_len(max_body_len).map_or(0, |bytes| bytes / 2);
        // The longest wait of each state, see `needed`.
        let longest_message =
            profile.lead_in_silence + (HEADER_SYMBOLS + max_body_symbols) * profile.symbol_len();
        Self {
            work: detector.workspace(),
            samples: VecDeque::with_capacity(longest_message.max(detector.block_len())),
            symbols: Vec::with_capacity(HEADER_SYMBOLS.max(max_body_symbols)),
            block: Vec::with_capacity(profile.tone_len),
            level: Level::new(profile),
            state: State::Searching { next: 0 },
            dropped: 0,
            profile: profile.clone(),
            detector,
        }
    }

    /// Takes the next samples of the stream and tells what happened in them.
    ///
    /// `samples` may be anything: they are [cleaned](clean) first. Pieces of any size give the same events
    /// in the same order, and only the call that returns them differs. An event comes as soon as the sound
    /// that it needs is there: a chirp is reported at most 0.4 s after its end ([`Profile::AUDIBLE`]).
    ///
    /// The work is at most a constant amount for each sample, averaged over the stream, but it is not
    /// spread evenly: after a failure, one call may have to search the last 20 s of sound. So do not call this in
    /// the callback of a sound card. There are about 20 events for each second of sound, and more when
    /// older sound is searched; the caller limits them by pushing small pieces.
    pub fn push(&mut self, mut samples: &[f32]) -> Vec<Event> {
        let mut events = Vec::new();
        // Each round stops at the next place where something can happen, never at the end of a piece that
        // lies further on. That makes the events independent of the pieces.
        while !samples.is_empty() {
            // After `advance`, at least one sample is missing. The `max` makes sure that the loop ends.
            let missing = self.needed().saturating_sub(self.samples.len()).max(1);
            let count = missing.min(self.level.missing()).min(samples.len());
            let (now, later) = samples.split_at(count);
            samples = later;
            self.samples.extend(now.iter().copied().map(clean));
            if let Some(level_db) = self.level.add(now) {
                if matches!(self.state, State::Searching { .. }) {
                    events.push(Event::Searching { level_db });
                }
            }
            while self.advance(false, &mut events) {}
        }
        events
    }

    /// Ends the stream, as at the end of a WAV file, and tells what is still in it.
    ///
    /// A message whose sound ends too early fails now, and the sound after its chirp is searched once more.
    /// The receiver is then as good as new, for another stream.
    pub fn finish(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        while self.advance(true, &mut events) {}
        self.samples.clear();
        self.symbols.clear();
        self.state = State::Searching { next: 0 };
        self.dropped = 0;
        self.level = Level::new(&self.profile);
        events
    }

    /// How many samples must be kept before the next step is possible. Never more than the capacity of
    /// `samples`.
    fn needed(&self) -> usize {
        match self.state {
            // The whole block that starts `reach` before `next`. As `next` is at most `reach`, this is at
            // most the length of a block.
            State::Searching { next } => next + self.detector.block_len() - self.detector.reach(),
            // The guard after the tones is not needed.
            State::Header => self.symbol_start(self.symbols.len()) + self.profile.tone_len,
            State::Body(_) => {
                self.symbol_start(HEADER_SYMBOLS + self.symbols.len()) + self.profile.tone_len
            }
        }
    }

    /// Where symbol number `index` of the message starts.
    const fn symbol_start(&self, index: usize) -> usize {
        self.profile.lead_in_silence + index * self.profile.symbol_len()
    }

    /// Takes the next step if there is enough sound for it, and says if it did. With `ended`, no more sound
    /// will come.
    fn advance(&mut self, ended: bool, events: &mut Vec<Event>) -> bool {
        let complete = self.samples.len() >= self.needed();
        if !complete && !ended {
            return false;
        }
        match self.state {
            State::Searching { next } => return self.search(next, events),
            State::Header if !complete => {
                self.fail(FrameError::HeaderUncorrectable, events);
            }
            State::Header => {
                self.hear(self.symbols.len());
                if self.symbols.len() == HEADER_SYMBOLS {
                    self.read_header(events);
                }
            }
            State::Body(_) if !complete => {
                self.fail(FrameError::BodyUncorrectable, events);
            }
            State::Body(header) => {
                self.hear(HEADER_SYMBOLS + self.symbols.len());
                events.push(Event::Progress {
                    symbols_done: self.symbols.len(),
                    symbols_total: header.body_symbols(),
                });
                if self.symbols.len() == header.body_symbols() {
                    self.read_body(&header, events);
                }
            }
        }
        true
    }

    /// Judges the positions from `next` on that one block can judge. Says if there were any.
    fn search(&mut self, next: usize, events: &mut Vec<Event>) -> bool {
        let chirp_len = self.detector.chirp_len();
        let Some(last) = self.samples.len().checked_sub(chirp_len) else {
            return false;
        };
        if next > last {
            return false;
        }
        let reach = self.detector.reach();
        let judged = self.detector.step().min(last - next + 1);
        let found = if chirp_len == 0 {
            None
        } else {
            self.detector.search_block(
                reach.saturating_sub(next),
                self.samples.range(next.saturating_sub(reach)..).copied(),
                judged,
                &mut self.work,
            )
        };
        if let Some(point) = found {
            let start = next + point.sample_index;
            events.push(Event::Locked {
                sync: SyncPoint {
                    sample_index: self.dropped.wrapping_add(start),
                    ..point
                },
            });
            self.drop_first(start + chirp_len);
            self.state = State::Header;
        } else {
            // The next block still needs the samples just before its first position.
            let next = next + judged;
            let done = next.saturating_sub(reach);
            self.drop_first(done);
            self.state = State::Searching { next: next - done };
        }
        true
    }

    /// Listens to symbol number `index` of the message. Its tones must be there.
    fn hear(&mut self, index: usize) {
        let start = self.symbol_start(index);
        let tones = self.samples.iter().skip(start).copied();
        let symbol = listen(tones, index, &self.profile, &mut self.block);
        self.symbols.push(symbol);
    }

    fn read_header(&mut self, events: &mut Vec<Event>) {
        match decode_header(&self.symbols, &self.profile) {
            Ok(header) => {
                events.push(Event::HeaderDecoded {
                    kind: header.kind(),
                    len: header.body_len(),
                });
                self.symbols.clear();
                self.state = State::Body(header);
                if header.body_symbols() == 0 {
                    self.read_body(&header, events);
                }
            }
            Err(error) => self.fail(error, events),
        }
    }

    fn read_body(&mut self, header: &Header, events: &mut Vec<Event>) {
        match decode_body(header, &self.symbols) {
            Ok(body) => {
                events.push(Event::Frame(body));
                // To the end of the last tone.
                let last = HEADER_SYMBOLS + header.body_symbols() - 1;
                self.search_from(self.symbol_start(last) + self.profile.tone_len);
            }
            Err(error) => self.fail(error, events),
        }
    }

    /// Gives the message up, and searches again from just after its chirp (Air Book, section 7.4).
    fn fail(&mut self, error: FrameError, events: &mut Vec<Event>) {
        events.push(Event::Failed(error));
        self.search_from(0);
    }

    fn search_from(&mut self, position: usize) {
        self.drop_first(position);
        self.symbols.clear();
        self.state = State::Searching { next: 0 };
    }

    fn drop_first(&mut self, count: usize) {
        let count = count.min(self.samples.len());
        self.samples.drain(..count);
        self.dropped = self.dropped.wrapping_add(count);
    }
}

/// Shows the state, but nothing that was heard.
impl fmt::Debug for Receiver {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Receiver")
            .field("state", &self.state)
            .field("samples_kept", &self.samples.len())
            .finish_non_exhaustive()
    }
}

/// Measures the loudness of every 100 ms of the stream.
struct Level {
    window: usize,
    count: usize,
    energy: f64,
}

impl Level {
    fn new(profile: &Profile) -> Self {
        Self {
            window: (profile.sample_rate as usize / 10).max(1),
            count: 0,
            energy: 0.0,
        }
    }

    /// The number of samples until the window is full: at least 1.
    const fn missing(&self) -> usize {
        self.window - self.count
    }

    /// Adds at most [`missing`](Self::missing) samples. Gives the level if that fills the window.
    fn add(&mut self, samples: &[f32]) -> Option<f64> {
        for &x in samples {
            self.energy += f64::from(clean(x)).powi(2);
        }
        self.count += samples.len();
        if self.count < self.window {
            return None;
        }
        let power = self.energy / self.count as f64;
        (self.count, self.energy) = (0, 0.0);
        Some((10.0 * power.log10()).max(MIN_LEVEL_DB))
    }
}

#[cfg(test)]
mod tests;
