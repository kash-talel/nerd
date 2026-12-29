//! `nerd`, the command-line and terminal interface that joins the other crates.
//!
//! It defines no bytes of its own; how it handles untrusted input and secrets follows sections 5
//! and 6 of `docs/spec/security-model.md`. Explained in `docs/learn/00-big-picture.md`.

use std::io::Write;
use std::process::ExitCode;

fn main() -> ExitCode {
    // `println!` panics when stdout is closed; report that as a failed exit instead.
    match writeln!(std::io::stdout(), "nerd. (under construction)") {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
