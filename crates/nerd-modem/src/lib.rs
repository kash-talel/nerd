//! The modem: tones, chirps, framing and the receiver, as pure functions over sample buffers.
//!
//! Implements sections 1 to 4, 6 and 7 of the Air Book (`docs/spec/air-book.md`); the error
//! correction of section 5 comes from `nerd-fec`. Explained in the `docs/learn` chapters 30 to 33;
//! `docs/learn/README.md` lists them.
//!
//! The crate does no I/O: no devices, files, clocks or threads, so it can be tested with plain
//! sample buffers. Nothing is implemented yet.
