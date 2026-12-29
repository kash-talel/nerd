//! The worked example of the Air Book, round trips, and headers that no honest sender makes.

use nerd_channel::{Awgn, Channel, Gain};
use proptest::prelude::*;
use proptest::test_runner::RngSeed;
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{RngCore, SeedableRng};

use super::*;
use crate::demodulate::demodulate;
use crate::sync::Detector;

const AUDIBLE: Profile = Profile::AUDIBLE;
const BODY_SEED: u64 = 29;
const NOISE_SEED: u64 = 30;
const PROPTEST_SEED: u64 = 0x6672_616D;

/// The data bytes of the worked example (Air Book, section 9).
const EXAMPLE: [u8; 8] = [0x6E, 0x64, 0x01, 0x01, 0x01, 0x00, 0x00, 0x0A];

/// The bytes of all 32 symbols of the worked example.
#[rustfmt::skip]
const EXAMPLE_BYTES: [u8; 64] = [
    0x6E, 0x64, 0x01, 0x01, 0x01, 0x00, 0x00, 0x0A, 0x40, 0x87, 0xB3, 0x07, 0xD8, 0x69, 0xA1, 0x5F,
    0xEE, 0x88, 0xDB, 0xCE, 0x51, 0x83, 0x29, 0xFE, 0x05, 0x40, 0x4C, 0x8F, 0x19, 0x2F, 0xF6, 0x0D,
    0x68, 0x65, 0x6C, 0x6C, 0x6F, 0x20, 0x6E, 0x65, 0x72, 0x64, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x4D, 0x19, 0xBA, 0xB1, 0x00, 0x00, 0x00, 0x00,
];

fn random_body(len: usize) -> Vec<u8> {
    let mut body = vec![0; len];
    ChaCha8Rng::seed_from_u64(BODY_SEED).fill_bytes(&mut body);
    body
}

/// What a perfect receiver hears when `bytes` are sent.
fn heard(bytes: &[u8]) -> Vec<SoftSymbol> {
    bytes
        .chunks_exact(2)
        .map(|pair| SoftSymbol {
            nibbles: [pair[0] >> 4, pair[0] & 0x0F, pair[1] >> 4, pair[1] & 0x0F],
            confidence: [10.0; 4],
        })
        .collect()
}

/// The bytes on the air for a frame.
fn sent(kind: Kind, body: &[u8]) -> Vec<u8> {
    encode_frame(kind, &AUDIBLE, body)
        .unwrap()
        .into_iter()
        .flat_map(|symbol| {
            let [a, b, c, d] = symbol.tones().map(|tone| tone ^ (tone >> 1));
            [(a << 4) | b, (c << 4) | d]
        })
        .collect()
}

/// Reads a header with these data bytes, correctly encoded.
fn read_header(data: [u8; 8]) -> Result<Header, FrameError> {
    decode_header(&heard(&header::encode(data)), &AUDIBLE)
}

/// Reads a whole frame from the bytes on the air.
fn read_frame(air: &[u8]) -> Result<(Header, Body), FrameError> {
    let symbols = heard(air);
    let (first, rest) = symbols.split_at(HEADER_SYMBOLS);
    let header = decode_header(first, &AUDIBLE)?;
    Ok((header, decode_body(&header, rest)?))
}

#[test]
fn air_book_worked_example() {
    assert_eq!(sent(Kind::M1, b"hello nerd"), EXAMPLE_BYTES);
    let (header, body) = read_frame(&EXAMPLE_BYTES).unwrap();
    assert_eq!((header.kind(), header.body_len()), (Kind::M1, 10));
    assert_eq!(header.body_symbols(), 16);
    assert_eq!(body.body, b"hello nerd");

    let symbols = encode_frame(Kind::M1, &AUDIBLE, b"hello nerd").unwrap();
    let samples = sound(&symbols, &AUDIBLE);
    assert_eq!(samples.len(), 93_600);
    assert_eq!(samples[..12_000], lead_in(&AUDIBLE));
    assert_eq!(samples[88_800..], lead_out(&AUDIBLE));
}

#[test]
fn every_kind_and_length_makes_the_round_trip() {
    let longest = random_body(AUDIBLE.max_body_len);
    for kind in Kind::ALL {
        for len in 0..=AUDIBLE.max_body_len {
            let body = &longest[..len];
            let air = sent(kind, body);
            assert_eq!(air.len(), 32 + 32 * len.div_ceil(24));
            let (header, decoded) = read_frame(&air).unwrap();
            assert_eq!((header.kind(), header.body_len()), (kind, len));
            assert_eq!(decoded.body, body, "{kind:?} with {len} bytes");
        }
    }
}

#[test]
fn kinds_have_the_bytes_of_the_air_book() {
    let bytes = Kind::ALL.map(Kind::byte);
    assert_eq!(bytes, [0x01, 0x02, 0x11, 0x12, 0x13]);
}

/// Each header fails one check and all the checks after it, so this also tests their order.
#[test]
fn checks_fail_in_the_order_of_the_air_book() {
    for (data, error) in [
        ([0x6E, 0x65, 2, 2, 3, 1, 0xFF, 0xFF], FrameError::BadMagic),
        ([0x6F, 0x64, 2, 2, 3, 1, 0xFF, 0xFF], FrameError::BadMagic),
        (
            [0x6E, 0x64, 2, 2, 3, 1, 0xFF, 0xFF],
            FrameError::UnsupportedVersion,
        ),
        (
            [0x6E, 0x64, 1, 2, 3, 1, 0xFF, 0xFF],
            FrameError::UnknownProfile,
        ),
        (
            [0x6E, 0x64, 1, 1, 3, 1, 0xFF, 0xFF],
            FrameError::UnknownKind,
        ),
        (
            [0x6E, 0x64, 1, 1, 1, 1, 0xFF, 0xFF],
            FrameError::ReservedFlags,
        ),
        (
            [0x6E, 0x64, 1, 1, 1, 0, 0xFF, 0xFF],
            FrameError::LengthOverCap,
        ),
    ] {
        assert_eq!(read_header(data), Err(error), "{data:02X?}");
    }
}

#[test]
fn every_other_value_of_a_field_is_rejected() {
    let with = |index: usize, value: u8| {
        let mut data = EXAMPLE;
        data[index] = value;
        read_header(data)
    };
    for value in 0..=u8::MAX {
        for (index, error) in [
            (0, FrameError::BadMagic),
            (1, FrameError::BadMagic),
            (2, FrameError::UnsupportedVersion),
            (3, FrameError::UnknownProfile),
            (5, FrameError::ReservedFlags),
        ] {
            let result = with(index, value).map(|_| ());
            let expected = if value == EXAMPLE[index] {
                Ok(())
            } else {
                Err(error)
            };
            assert_eq!(result, expected, "byte {index} = {value:#04X}");
        }
        let kind = Kind::ALL.into_iter().find(|kind| kind.byte() == value);
        assert_eq!(
            with(4, value).map(|header| header.kind()),
            kind.ok_or(FrameError::UnknownKind)
        );
    }
}

/// Only an accepted header gives a `Header`, and only that has a size to allocate. So it is enough that
/// none of these gives one, and that no accepted one asks for more than the cap.
#[test]
fn a_length_over_the_cap_never_gives_a_size() {
    for len in 0..=u16::MAX {
        let [high, low] = len.to_be_bytes();
        let result = read_header([0x6E, 0x64, 1, 1, 2, 0, high, low]);
        if len <= 560 {
            let header = result.unwrap();
            assert_eq!(header.body_len(), usize::from(len));
            assert_eq!(header.body_symbols(), 16 * usize::from(len).div_ceil(24));
            assert!(header.body_symbols() <= 384);
        } else {
            assert_eq!(result, Err(FrameError::LengthOverCap), "{len}");
        }
    }
}

#[test]
fn a_profile_cannot_raise_the_cap_of_the_body_code() {
    let generous = Profile {
        max_body_len: usize::MAX,
        ..AUDIBLE
    };
    let header = header::encode([0x6E, 0x64, 1, 1, 2, 0, 0x02, 0x31]); // 561 bytes
    assert_eq!(
        decode_header(&heard(&header), &generous),
        Err(FrameError::LengthOverCap)
    );
    for len in [561, 65_536] {
        assert_eq!(
            encode_frame(Kind::M2, &generous, &vec![0; len]),
            Err(FrameError::LengthOverCap)
        );
    }
}

#[test]
fn a_profile_can_lower_the_cap() {
    let short = Profile {
        max_body_len: 9,
        ..AUDIBLE
    };
    assert_eq!(
        encode_frame(Kind::M1, &short, b"hello nerd"),
        Err(FrameError::LengthOverCap)
    );
    assert_eq!(
        decode_header(&heard(&header::encode(EXAMPLE)), &short),
        Err(FrameError::LengthOverCap)
    );
}

#[test]
fn a_body_over_the_cap_is_not_sent() {
    for len in [561, 65_535, 65_536, 65_546] {
        assert_eq!(
            encode_frame(Kind::M2, &AUDIBLE, &vec![0; len]),
            Err(FrameError::LengthOverCap)
        );
    }
}

#[test]
fn a_damaged_header_is_repaired_or_rejected() {
    let mut air = header::encode(EXAMPLE);
    for byte in &mut air[3..15] {
        *byte ^= 0x5A;
    }
    assert!(decode_header(&heard(&air), &AUDIBLE).is_ok());
    air[15] ^= 0x5A;
    assert_eq!(
        decode_header(&heard(&air), &AUDIBLE),
        Err(FrameError::HeaderUncorrectable)
    );
}

/// Silence is 32 zero bytes to the demodulator, and that is a valid codeword. Only the magic stops it.
#[test]
fn silence_is_stopped_by_the_magic() {
    let starts: Vec<usize> = (0..HEADER_SYMBOLS).map(|s| s * 2_400).collect();
    let symbols = demodulate(&[0.0; 38_400], &starts, &AUDIBLE).unwrap();
    assert_eq!(decode_header(&symbols, &AUDIBLE), Err(FrameError::BadMagic));
}

#[test]
fn another_number_of_symbols_is_rejected() {
    let symbols = heard(&EXAMPLE_BYTES);
    for len in [0, 1, 15, 17, 32] {
        assert_eq!(
            decode_header(&symbols[..len], &AUDIBLE),
            Err(FrameError::HeaderUncorrectable)
        );
    }
    let header = decode_header(&symbols[..16], &AUDIBLE).unwrap();
    for body in [&symbols[16..16], &symbols[16..31], &symbols[15..]] {
        assert_eq!(
            decode_body(&header, body),
            Err(FrameError::BodyUncorrectable)
        );
    }
}

#[test]
fn a_damaged_body_is_rejected_as_a_whole() {
    let mut air = sent(Kind::M2, &random_body(200));
    for byte in &mut air[32 + 100..32 + 200] {
        *byte ^= 0x5A;
    }
    assert_eq!(read_frame(&air), Err(FrameError::BodyUncorrectable));
}

#[test]
fn padding_that_is_not_zero_is_rejected() {
    // The program area is that of `hello nerd`, but the header says 9 bytes.
    let mut data = EXAMPLE;
    data[7] = 9;
    let air = [header::encode(data), EXAMPLE_BYTES[32..].to_vec()].concat();
    assert_eq!(read_frame(&air), Err(FrameError::BodyUncorrectable));
}

/// From the sound to the body, with a chirp to find. The channel makes everything 20 dB quieter, so that
/// the noise is not clipped.
#[test]
fn round_trip_through_noise_at_several_snrs() {
    let detector = Detector::new(&AUDIBLE);
    for (snr_db, len) in [(20.0, 560), (0.0, 48), (-6.0, 142), (-12.0, 84)] {
        let body = random_body(len);
        let symbols = encode_frame(Kind::M2, &AUDIBLE, &body).unwrap();
        let message = [vec![0.0; 7_000], sound(&symbols, &AUDIBLE)].concat();
        let recording = Channel::new(NOISE_SEED)
            .then(Gain { db: -20.0 })
            .then(Awgn { snr_db })
            .run(&message);

        let chirp = detector.detect(&recording).unwrap().sample_index;
        let listen = |first: usize, count: usize| {
            let starts: Vec<usize> = (first..first + count)
                .map(|s| chirp + 12_000 + 2_400 * s)
                .collect();
            demodulate(&recording, &starts, &AUDIBLE).unwrap()
        };
        let header = decode_header(&listen(0, HEADER_SYMBOLS), &AUDIBLE).unwrap();
        assert_eq!((header.kind(), header.body_len()), (Kind::M2, len));
        let decoded = decode_body(&header, &listen(HEADER_SYMBOLS, header.body_symbols())).unwrap();
        println!("{snr_db} dB: {:?}", decoded.stats);
        assert_eq!(decoded.body, body, "{snr_db} dB");
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        rng_seed: RngSeed::Fixed(PROPTEST_SEED),
        ..ProptestConfig::default()
    })]

    /// Any header data, encoded as the sender does it: accepted exactly if the Air Book says so.
    #[test]
    fn a_header_is_accepted_only_if_every_field_is_valid(
        damage in any::<[u8; 8]>(),
        mask in any::<[bool; 8]>(),
    ) {
        let mut data = EXAMPLE;
        for ((byte, damage), hit) in data.iter_mut().zip(damage).zip(mask) {
            if hit {
                *byte = damage;
            }
        }
        let len = u16::from_be_bytes([data[6], data[7]]);
        let valid = data[..4] == EXAMPLE[..4]
            && [0x01, 0x02, 0x11, 0x12, 0x13].contains(&data[4])
            && data[5] == 0
            && len <= 560;
        prop_assert_eq!(read_header(data).is_ok(), valid);
    }

    #[test]
    fn a_frame_survives_a_burst(
        body in proptest::collection::vec(any::<u8>(), 0..=560),
        place in any::<u32>(),
        change in 1..=u8::MAX,
    ) {
        let mut air = sent(Kind::P2, &body);
        // 12 bytes of the header, and 2 for each codeword of the body (Air Book, section 5.2).
        let area = air.len() - 32;
        for (first, area, burst) in [(0, 32, 12), (32, area, area / 16)] {
            let start = first + place as usize % (area - burst + 1);
            for byte in &mut air[start..start + burst] {
                *byte ^= change;
            }
        }
        let (_, decoded) = read_frame(&air).unwrap();
        prop_assert_eq!(decoded.body, body);
    }
}
