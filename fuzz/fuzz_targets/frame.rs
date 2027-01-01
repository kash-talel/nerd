//! Any symbols: a header is accepted exactly if every field is valid, and never asks for more than the
//! cap. A body has the length that the header says, or there is an error. Doubts
//! change a body that can be recovered without them only into one that is nearer to the received bytes.

#![no_main]

use libfuzzer_sys::fuzz_target;
use nerd_fec::{circ, header};
use nerd_fuzz::{Frame, heard, unsure};
use nerd_modem::demodulate::SoftSymbol;
use nerd_modem::frame::{FrameError, HEADER_SYMBOLS, decode_body, decode_header, encode_frame};
use nerd_modem::profile::Profile;

const PROFILE: Profile = Profile::AUDIBLE;

fuzz_target!(|input: &[u8]| {
    let Some(Frame { data, area }) = Frame::parse(input) else {
        return;
    };
    // As they are: any symbols, and any number of them.
    let symbols = heard(area);
    check(&symbols[..symbols.len().min(HEADER_SYMBOLS)], area);

    // Then the header data in a valid codeword, so that the checks after the code are reached.
    let accepted = check(&heard(&header::encode(data)), area);
    let len = usize::from(u16::from_be_bytes([data[6], data[7]]));
    let valid = data[..4] == [0x6E, 0x64, 1, 1]
        && [0x01, 0x02, 0x11, 0x12, 0x13].contains(&data[4])
        && data[5] == 0
        && len <= circ::MAX_BODY_LEN;
    assert_eq!(accepted, valid);
});

/// Reads the header in `symbols` and, if it is accepted, a body from `area`. Says if it was accepted.
fn check(symbols: &[SoftSymbol], area: &[u8]) -> bool {
    let header = match decode_header(symbols, &PROFILE) {
        Ok(header) => header,
        Err(error) => {
            assert_ne!(error, FrameError::BodyUncorrectable);
            return false;
        }
    };
    assert_eq!(symbols.len(), HEADER_SYMBOLS);
    assert!(header.body_len() <= circ::MAX_BODY_LEN && header.body_symbols() <= 384);

    // As many symbols as there are, then as many as there should be.
    let received = heard(area);
    let result = decode_body(&header, &received);
    assert!(result.is_err() || received.len() == header.body_symbols());
    let area_len = 2 * header.body_symbols();
    let confidences = area.get(area_len..).unwrap_or_default();
    let mut area = area.to_vec();
    area.resize(area_len, 0);
    let sure = decode_body(&header, &heard(&area));
    let doubted = decode_body(&header, &unsure(heard(&area), confidences));
    for result in [&sure, &doubted] {
        match result {
            Ok(body) => {
                assert_eq!(body.body.len(), header.body_len());
                assert!(encode_frame(header.kind(), &PROFILE, &body.body).is_ok());
            }
            Err(error) => assert_eq!(*error, FrameError::BodyUncorrectable),
        }
    }
    if let Ok(sure) = &sure
        && doubted.as_ref() != Ok(sure)
    {
        let Ok(doubted) = &doubted else {
            panic!("the doubts lost a body");
        };
        assert!(distance(&doubted.body, &area) < distance(&sure.body, &area));
    }
    true
}

/// The number of bytes in which `area` differs from the program area that sends `body`.
fn distance(body: &[u8], area: &[u8]) -> usize {
    let Ok(sent) = circ::encode(body) else {
        panic!("a decoded body was too long");
    };
    sent.iter()
        .zip(area)
        .filter(|(sent, got)| sent != got)
        .count()
}
