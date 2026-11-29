//! nerd. — acoustic air-gap transceiver.
//!
//! Nothing is implemented yet. The protocol is specified first in `docs/spec/protocol.md`;
//! code follows the spec, never the other way round.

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
