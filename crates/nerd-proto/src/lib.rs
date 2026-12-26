//! Identities, the key file, pairing, transfers and payload records.
//!
//! Implements `docs/spec/protocol.md`, sections 2 to 9. Explained in the `docs/learn` chapters 40
//! to 42; `docs/learn/README.md` lists them.
//!
//! Nothing is implemented yet except the version number. The protocol is specified first; code
//! follows the spec, never the other way round.

/// Version of the over-the-air frame format this build speaks. Bumped by the protocol spec.
pub const PROTOCOL_VERSION: u8 = 0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_version_is_draft() {
        assert_eq!(PROTOCOL_VERSION, 0);
    }
}
