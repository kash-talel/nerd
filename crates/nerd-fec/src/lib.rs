//! Error correction: GF(256), Reed-Solomon and the interleaved two-code scheme (CIRC-lite).
//!
//! Implements section 5 of the Air Book (`docs/spec/air-book.md`). Explained in the `docs/learn`
//! chapters 10 to 12; `docs/learn/README.md` lists them.
//!
//! The crate is `no_std` with `alloc` and has no dependencies. It has the field arithmetic ([`gf`]),
//! polynomials ([`poly`]), Reed-Solomon encoding and correction of errors and erasures ([`rs`]), the
//! byte orders ([`interleave`]) and the complete code for the body of a message ([`circ`]).

#![no_std]

extern crate alloc;

pub mod circ;
pub mod gf;
pub mod interleave;
pub mod poly;
pub mod rs;
