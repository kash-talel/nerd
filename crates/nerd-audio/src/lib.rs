//! Sound in and out: audio devices and WAV files.
//!
//! Carries the signal of section 1 of the Air Book (`docs/spec/air-book.md`). The big picture is
//! in `docs/learn/00-big-picture.md`; testing a real speaker and microphone is `docs/learn`
//! chapter 50.
//!
//! [`wav`] reads and writes files; the devices are not implemented yet. Automated runs never play
//! audio or open a microphone.

pub mod wav;
