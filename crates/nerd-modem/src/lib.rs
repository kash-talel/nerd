//! The modem: tones, chirps, framing and the receiver, as pure functions over sample buffers.
//!
//! Implements sections 1 to 4, 6 and 7 of the Air Book (`docs/spec/air-book.md`); the error
//! correction of section 5 comes from `nerd-fec`. Explained in the `docs/learn` chapters 30 to 33;
//! `docs/learn/README.md` lists them.
//!
//! The crate does no I/O: no devices, files, clocks or threads, so it can be tested with plain
//! sample buffers. So far it has the numbers of the air format ([`profile`]), the sender's tones
//! ([`modulate`]), the receiver's measurement of them ([`demodulate`], [`goertzel`]), the chirps that
//! mark the start and the end of a message ([`sync`]), the header and body between them ([`frame`]), and the
//! [`Receiver`], which puts the receiving side together for a stream of samples ([`receiver`]).

pub mod demodulate;
pub mod frame;
pub mod goertzel;
pub mod input;
pub mod modulate;
pub mod profile;
pub mod receiver;
pub mod sync;

pub use receiver::{Event, Receiver};
