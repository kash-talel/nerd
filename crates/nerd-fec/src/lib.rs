//! Error correction: GF(256), Reed-Solomon and the interleaved two-code scheme (CIRC-lite).
//!
//! Implements section 5 of the Air Book (`docs/spec/air-book.md`). Explained in the `docs/learn`
//! chapters 10 to 12; `docs/learn/README.md` lists them.
//!
//! The crate is `no_std` with `alloc` and has no dependencies. So far it has the field
//! arithmetic ([`gf`]), polynomials ([`poly`]) and Reed-Solomon encoding and correction of errors
//! and erasures ([`rs`]); the interleaver comes next.

#![no_std]

extern crate alloc;

pub mod gf;
pub mod poly;
pub mod rs;
