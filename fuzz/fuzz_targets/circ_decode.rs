//! Any received bytes and doubts: CIRC-lite decoding returns a body of the asked length or an error,
//! and doubts never cost a body that can be recovered without them. A short burst is always repaired.

#![no_main]

use libfuzzer_sys::fuzz_target;
use nerd_fec::circ;
use nerd_fuzz::Area;

fuzz_target!(|input: &[u8]| {
    let Some(Area {
        body_len,
        air,
        doubt,
    }) = Area::parse(input)
    else {
        return;
    };
    // As it is: any body length, and lengths of bytes and doubts that need not belong to it.
    check(air, doubt, body_len);

    // Then with a length in range and matching sizes, so that the two codes are reached.
    let body_len = body_len % (circ::MAX_BODY_LEN + 1);
    let Ok(expected) = circ::program_area_len(body_len) else {
        return;
    };
    let mut air = air.to_vec();
    air.resize(expected, 0);
    let mut doubt = doubt.to_vec();
    doubt.resize(expected, 0);
    check(&air, &doubt, body_len);
    check_burst(&air[..body_len], &doubt);
});

/// Sends `body` with a burst of the length that is always repaired: 2 bytes for each C1 codeword (Air
/// Book, section 5.2). `doubt` gives the place and the changes, and is also passed on as it is.
fn check_burst(body: &[u8], doubt: &[u8]) {
    let Ok(mut air) = circ::encode(body) else {
        panic!("a body of valid length was rejected");
    };
    let burst = air.len() / 16;
    if let [low, high, ..] = doubt {
        let start = usize::from(u16::from_le_bytes([*low, *high])) % (air.len() - burst + 1);
        for (byte, change) in air[start..start + burst].iter_mut().zip(doubt) {
            *byte ^= change;
        }
    }
    match circ::decode(&air, doubt, body.len()) {
        Ok(decoded) => assert_eq!(decoded.body, body),
        Err(error) => panic!("a short burst was not repaired: {error}"),
    }
}

fn check(air: &[u8], doubt: &[u8], body_len: usize) {
    let with = circ::decode(air, doubt, body_len);
    if let Ok(decoded) = &with {
        assert_eq!(decoded.body.len(), body_len);
    }
    let without = circ::decode(air, &vec![0; air.len()], body_len);
    if without.is_ok() && doubt.len() == air.len() {
        assert_eq!(with, without);
    }
}
