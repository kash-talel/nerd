//! A simulated acoustic channel (noise, echo, clipping, clock drift), so tests never play audio.
//!
//! It defines nothing on the air, so it implements no spec section. It exists to test the receiver
//! rules of section 7 of the Air Book (`docs/spec/air-book.md`). Explained in `docs/learn`
//! chapter 20; `docs/learn/README.md` lists it.
//!
//! For tests and development tools only. Nothing is implemented yet.

#[cfg(test)]
mod conventions;
