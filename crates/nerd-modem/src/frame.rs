//! Frames: a message body with its header, as symbols and back (Air Book, sections 4 to 7).
//!
//! This is where bytes from the air first get a meaning, so everything here expects hostile input. The
//! receiver works in two steps. [`decode_header`] checks the header and gives a [`Header`], which says how
//! many symbols follow. [`decode_body`] then takes exactly that many. A `Header` can only come from
//! `decode_header`, so nobody can use a length that was not checked.
//!
//! The ideas are explained in `docs/learn/33-framing.md`.
//!
//! ```
//! use nerd_modem::demodulate::demodulate;
//! use nerd_modem::frame::{HEADER_SYMBOLS, Kind, decode_body, decode_header, encode_frame, sound};
//! use nerd_modem::profile::Profile;
//! use nerd_modem::sync::lead_in;
//!
//! let profile = Profile::AUDIBLE;
//! let samples = sound(&encode_frame(Kind::M1, &profile, b"hello nerd")?, &profile);
//!
//! let first = lead_in(&profile).len(); // `sync::Detector` finds this place in a recording.
//! let starts: Vec<usize> = (0..32).map(|s| first + s * profile.symbol_len()).collect();
//! let symbols = demodulate(&samples, &starts, &profile)?;
//!
//! let header = decode_header(&symbols[..HEADER_SYMBOLS], &profile)?;
//! assert_eq!((header.kind(), header.body_len()), (Kind::M1, 10));
//! let body = decode_body(&header, &symbols[HEADER_SYMBOLS..][..header.body_symbols()])?;
//! assert_eq!(body.body, b"hello nerd");
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! **A decoded frame is still untrusted.** Anyone can send a valid one. Only the authentication in
//! `docs/spec/protocol.md` shows who sent it.

use std::error::Error;
use std::fmt;

use nerd_fec::{circ, header};

use crate::demodulate::SoftSymbol;
use crate::modulate::{Symbol, render, symbols_from_bytes};
use crate::profile::Profile;
use crate::sync::{lead_in, lead_out};

/// A body that was recovered, and how much repair it took. The body is untrusted.
pub use nerd_fec::circ::Decoded as Body;

/// The version of the air format that this crate speaks.
pub const AIR_VERSION: u8 = 1;

/// The number of bytes that a symbol carries.
const SYMBOL_BYTES: usize = 2;

/// The number of symbols of the header. The program area starts with the symbol of this number.
pub const HEADER_SYMBOLS: usize = header::ENCODED_LEN / SYMBOL_BYTES;

/// The first two bytes of every header: "nd".
const MAGIC: [u8; 2] = [0x6E, 0x64];

/// The flags byte. All of its bits are reserved.
const FLAGS: u8 = 0;

/// A half byte with at least this [confidence](SoftSymbol::confidence) is trusted.
///
/// Anything from 2 to 10 works about equally well, as `docs/learn/12-erasures-and-interleaving.md` shows.
/// Without noise the confidence is 13 or more, so nothing is doubted there.
const CONFIDENT: f64 = 3.0;

/// What a message is. The bodies are defined in `docs/spec/protocol.md`, which also says how long each
/// one may be; this module does not check that.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Kind {
    /// Transfer message 1.
    M1 = 0x01,
    /// Transfer message 2.
    M2 = 0x02,
    /// Pairing message 1.
    P1 = 0x11,
    /// Pairing message 2.
    P2 = 0x12,
    /// Pairing message 3.
    P3 = 0x13,
}

impl Kind {
    /// Every kind that is assigned.
    pub const ALL: [Self; 5] = [Self::M1, Self::M2, Self::P1, Self::P2, Self::P3];

    /// The byte that stands for this kind in the header.
    #[must_use]
    pub const fn byte(self) -> u8 {
        self as u8
    }

    fn from_byte(byte: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.byte() == byte)
    }
}

/// A header that passed all checks. Only [`decode_header`] makes one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    kind: Kind,
    body_len: usize,
    body_symbols: usize,
}

impl Header {
    /// What the message claims to be.
    #[must_use]
    pub const fn kind(&self) -> Kind {
        self.kind
    }

    /// The number of bytes in the body: at most [`Profile::max_body_len`].
    #[must_use]
    pub const fn body_len(&self) -> usize {
        self.body_len
    }

    /// The number of symbols that follow the header: at most 384 for [`Profile::AUDIBLE`].
    #[must_use]
    pub const fn body_symbols(&self) -> usize {
        self.body_symbols
    }
}

/// Why there is no frame. The names are those of the Air Book, section 7. No variant carries anything
/// that was received.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// The header has too much damage, or not all of it arrived.
    HeaderUncorrectable,
    /// The header is not one of nerd.
    BadMagic,
    /// The sender uses another version of the air format.
    UnsupportedVersion,
    /// The message was made for another profile than the one that the receiver listens with.
    UnknownProfile,
    /// The message kind is not assigned.
    UnknownKind,
    /// A reserved flag is set.
    ReservedFlags,
    /// The body is longer than the profile allows.
    LengthOverCap,
    /// The body has too much damage, or not all of it arrived.
    BodyUncorrectable,
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::HeaderUncorrectable => "too much damage to recover the header",
            Self::BadMagic => "this is not a nerd. message",
            Self::UnsupportedVersion => "the message uses an unsupported version of the air format",
            Self::UnknownProfile => "the message uses another sound profile",
            Self::UnknownKind => "the kind of the message is unknown",
            Self::ReservedFlags => "the message sets reserved flags",
            Self::LengthOverCap => "the body is longer than the sound profile allows",
            Self::BodyUncorrectable => "too much damage to recover the body",
        })
    }
}

impl Error for FrameError {}

/// The symbols of a message: [`HEADER_SYMBOLS`] for the header, then the program area.
///
/// # Errors
///
/// [`FrameError::LengthOverCap`] if `body` is longer than [`Profile::max_body_len`].
pub fn encode_frame(kind: Kind, profile: &Profile, body: &[u8]) -> Result<Vec<Symbol>, FrameError> {
    // The cap comes first: it also makes sure that the length fits its two bytes.
    let body_len = u16::try_from(body.len()).map_err(|_| FrameError::LengthOverCap)?;
    if body.len() > profile.max_body_len {
        return Err(FrameError::LengthOverCap);
    }
    let program_area = circ::encode(body).map_err(|_| FrameError::LengthOverCap)?;
    let [m0, m1] = MAGIC;
    let [l0, l1] = body_len.to_be_bytes();
    let data = [m0, m1, AIR_VERSION, profile.id, kind.byte(), FLAGS, l0, l1];
    let mut bytes = header::encode(data);
    bytes.extend(program_area);
    Ok(symbols_from_bytes(&bytes))
}

/// The sound of a whole message: the lead-in, `symbols` as [`encode_frame`] made them, and the lead-out.
#[must_use]
pub fn sound(symbols: &[Symbol], profile: &Profile) -> Vec<f32> {
    [
        lead_in(profile),
        render(symbols, profile),
        lead_out(profile),
    ]
    .concat()
}

/// Reads the header from the first [`HEADER_SYMBOLS`] symbols after a lead-in.
///
/// The checks are those of the Air Book, section 7.2, in the same order, and the first one that fails is
/// the error. Nothing is allocated or awaited because of the length in the header before it has passed
/// the last check.
///
/// The [confidence](SoftSymbol::confidence) is not used: where noise starts to cost headers, bodies are
/// lost long before. So it would only make it easier to take a noise for a header.
///
/// # Errors
///
/// Every [`FrameError`] except [`BodyUncorrectable`](FrameError::BodyUncorrectable). Another number of
/// symbols than [`HEADER_SYMBOLS`] is [`HeaderUncorrectable`](FrameError::HeaderUncorrectable).
pub fn decode_header(symbols: &[SoftSymbol], profile: &Profile) -> Result<Header, FrameError> {
    let symbols: &[SoftSymbol; HEADER_SYMBOLS] = symbols
        .try_into()
        .map_err(|_| FrameError::HeaderUncorrectable)?;
    let mut received = [0; header::ENCODED_LEN];
    for (pair, symbol) in received.chunks_exact_mut(SYMBOL_BYTES).zip(symbols) {
        pair.copy_from_slice(&symbol.bytes());
    }
    let [m0, m1, version, profile_id, kind, flags, l0, l1] =
        header::decode(received).map_err(|_| FrameError::HeaderUncorrectable)?;

    if [m0, m1] != MAGIC {
        return Err(FrameError::BadMagic);
    }
    if version != AIR_VERSION {
        return Err(FrameError::UnsupportedVersion);
    }
    if profile_id != profile.id {
        return Err(FrameError::UnknownProfile);
    }
    let kind = Kind::from_byte(kind).ok_or(FrameError::UnknownKind)?;
    if flags != FLAGS {
        return Err(FrameError::ReservedFlags);
    }
    let body_len = usize::from(u16::from_be_bytes([l0, l1]));
    if body_len > profile.max_body_len {
        return Err(FrameError::LengthOverCap);
    }
    // The code for the body has a cap of its own, in case a changed profile allows more.
    let area_len = circ::program_area_len(body_len).map_err(|_| FrameError::LengthOverCap)?;
    Ok(Header {
        kind,
        body_len,
        body_symbols: area_len / SYMBOL_BYTES,
    })
}

/// Recovers the body from the [`Header::body_symbols`] symbols after the header.
///
/// The body is complete or there is none: an error does not tell how much could be read.
///
/// If the body cannot be recovered otherwise, the bytes with the lowest
/// [confidence](SoftSymbol::confidence) are tried as erasures; see [`circ::decode`].
///
/// # Errors
///
/// [`FrameError::BodyUncorrectable`] if there is too much damage, if the padding after the body is not
/// zero, or if `symbols` has another length than [`Header::body_symbols`].
pub fn decode_body(header: &Header, symbols: &[SoftSymbol]) -> Result<Body, FrameError> {
    decode_body_with(header, symbols, CONFIDENT)
}

/// [`decode_body`] with any threshold instead of [`CONFIDENT`], so that a test can compare them.
fn decode_body_with(
    header: &Header,
    symbols: &[SoftSymbol],
    threshold: f64,
) -> Result<Body, FrameError> {
    // Before anything is allocated for them.
    if symbols.len() != header.body_symbols {
        return Err(FrameError::BodyUncorrectable);
    }
    let air: Vec<u8> = symbols.iter().flat_map(SoftSymbol::bytes).collect();
    let doubt: Vec<u8> = symbols.iter().flat_map(|s| doubts(s, threshold)).collect();
    circ::decode(&air, &doubt, header.body_len).map_err(|_| FrameError::BodyUncorrectable)
}

/// How doubtful each byte of a symbol is, as [`circ::decode`] wants it: 0 if both of its half bytes reach
/// the `threshold`, and otherwise 1 to 255, higher for a lower [confidence](SoftSymbol::confidence).
///
/// A byte is wrong as soon as one half is, so the less certain half counts.
fn doubts(symbol: &SoftSymbol, threshold: f64) -> [u8; SYMBOL_BYTES] {
    // No confidence is below 1. `max` also turns a value that is not a number into 1, the highest doubt.
    let [a, b, c, d] = symbol.confidence.map(|confidence| confidence.max(1.0));
    [a.min(b), c.min(d)].map(|confidence| {
        if confidence >= threshold {
            0
        } else {
            // So the threshold is above 1. The conversion rounds down, and cannot leave 1 to 255.
            (1.0 + 254.0 * (threshold - confidence) / (threshold - 1.0)) as u8
        }
    })
}

#[cfg(test)]
mod tests;
