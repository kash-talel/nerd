use std::io::Cursor;

use proptest::prelude::*;
use proptest::test_runner::RngSeed;

use super::*;

const PCM: u16 = 1;
const FLOAT: u16 = 3;
const PROPTEST_SEED: u64 = 0x0057_4156;

/// The fields of a `fmt ` chunk and the data chunk, each as crafted as a test likes.
#[derive(Clone, Copy)]
struct Crafted<'a> {
    tag: u16,
    channels: u16,
    rate: u32,
    /// Bytes of one stored sample.
    width: u16,
    bits: u16,
    /// The length that the data chunk declares; `None` for the true one.
    declared: Option<u32>,
    data: &'a [u8],
}

const MONO_16: Crafted<'static> = Crafted {
    tag: PCM,
    channels: 1,
    rate: SAMPLE_RATE,
    width: 2,
    bits: 16,
    declared: None,
    data: &[0, 0],
};

impl Crafted<'_> {
    fn bytes(&self) -> Vec<u8> {
        wav(&self.fmt(), self.declared, self.data)
    }

    /// The `fmt ` chunk of `length` bytes: the 16 of [`Self::bytes`], `cb_size`, then zeros.
    fn long(&self, length: usize, cb_size: u16) -> Vec<u8> {
        let mut fmt = self.fmt();
        fmt.extend(cb_size.to_le_bytes());
        fmt.resize(length, 0);
        wav(&fmt, self.declared, self.data)
    }

    fn fmt(&self) -> Vec<u8> {
        let align = self.width.wrapping_mul(self.channels);
        let mut fmt = Vec::new();
        fmt.extend(self.tag.to_le_bytes());
        fmt.extend(self.channels.to_le_bytes());
        fmt.extend(self.rate.to_le_bytes());
        fmt.extend(self.rate.wrapping_mul(u32::from(align)).to_le_bytes());
        fmt.extend(align.to_le_bytes());
        fmt.extend(self.bits.to_le_bytes());
        fmt
    }

    /// The `WAVEFORMATEXTENSIBLE` form, with `valid` bits in each container.
    fn extensible(&self, valid: u16) -> Vec<u8> {
        let align = self.width * self.channels;
        let mut fmt = Vec::new();
        fmt.extend(0xfffe_u16.to_le_bytes());
        fmt.extend(self.channels.to_le_bytes());
        fmt.extend(self.rate.to_le_bytes());
        fmt.extend((self.rate * u32::from(align)).to_le_bytes());
        fmt.extend(align.to_le_bytes());
        fmt.extend(self.bits.to_le_bytes());
        fmt.extend(22_u16.to_le_bytes());
        fmt.extend(valid.to_le_bytes());
        fmt.extend(0_u32.to_le_bytes());
        fmt.extend(self.tag.to_le_bytes());
        fmt.extend([0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71]);
        wav(&fmt, self.declared, self.data)
    }
}

fn wav(fmt: &[u8], declared: Option<u32>, data: &[u8]) -> Vec<u8> {
    let mut file = b"RIFF".to_vec();
    file.extend((20 + fmt.len() as u32 + data.len() as u32).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend((fmt.len() as u32).to_le_bytes());
    file.extend(fmt);
    file.extend(b"data");
    file.extend(declared.unwrap_or(data.len() as u32).to_le_bytes());
    file.extend(data);
    file
}

fn decode(file: &[u8]) -> Result<Vec<f32>, Error> {
    read_from(file, DEFAULT_MAX_SECONDS)
}

fn encode(samples: &[f32]) -> Vec<u8> {
    let mut file = Cursor::new(Vec::new());
    assert!(write_to(&mut file, samples).is_ok());
    file.into_inner()
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|sample| sample.to_bits()).collect()
}

#[test]
fn round_trip_through_a_file_is_bit_exact() {
    let samples = [
        0.0,
        -0.0,
        1.0,
        -1.0,
        0.1,
        f32::MIN_POSITIVE,
        f32::MAX,
        f32::INFINITY,
        f32::NAN,
    ];
    let path = std::env::temp_dir().join(format!("nerd-wav-{}.wav", std::process::id()));
    assert!(write(&path, &samples).is_ok());
    let read_back = read(&path, DEFAULT_MAX_SECONDS);
    assert!(std::fs::remove_file(&path).is_ok());
    assert_eq!(read_back.map(|s| bits(&s)).ok(), Some(bits(&samples)));
}

#[test]
fn write_replaces_a_file_and_a_failure_leaves_nothing_behind() {
    let dir = std::env::temp_dir().join(format!("nerd-wav-dir-{}", std::process::id()));
    assert!(std::fs::create_dir_all(&dir).is_ok());
    let entries = || std::fs::read_dir(&dir).map(Iterator::count).ok();

    let path = dir.join("a.wav");
    assert!(write(&path, &[0.5]).is_ok());
    // A leftover of a killed run with the same process id is stepped over.
    let leftover = dir.join(format!("a.wav.{}-0.tmp", std::process::id()));
    assert!(std::fs::write(&leftover, b"old").is_ok());
    assert!(write(&path, &[0.25, 0.5]).is_ok());
    let read_back = read(&path, DEFAULT_MAX_SECONDS).ok();
    let after_replacing = entries();

    // A directory cannot be replaced by a file, so the rename fails.
    let taken = dir.join("taken");
    assert!(std::fs::create_dir(&taken).is_ok());
    assert!(std::fs::write(taken.join("inside"), b"kept").is_ok());
    let failed = write(&taken, &[0.5]);
    let after_failing = entries();
    let kept = std::fs::read(taken.join("inside")).ok();

    assert!(std::fs::remove_dir_all(&dir).is_ok());
    assert_eq!(read_back, Some(vec![0.25, 0.5]));
    assert_eq!(after_replacing, Some(2));
    assert!(matches!(failed, Err(Error::Io(_))), "{failed:?}");
    assert_eq!(after_failing, Some(3));
    assert_eq!(kept.as_deref(), Some(b"kept".as_slice()));
}

// Making a link needs a privilege on Windows.
#[cfg(unix)]
#[test]
fn write_goes_through_links_and_to_devices() {
    let dir = std::env::temp_dir().join(format!("nerd-wav-link-{}", std::process::id()));
    assert!(std::fs::create_dir_all(&dir).is_ok());
    let (target, link) = (dir.join("target.wav"), dir.join("link.wav"));
    assert!(write(&target, &[0.5]).is_ok());
    assert!(std::os::unix::fs::symlink(&target, &link).is_ok());
    let written = write(&link, &[0.25]);
    let still_a_link = std::fs::symlink_metadata(&link).is_ok_and(|entry| entry.is_symlink());
    let read_back = read(&target, DEFAULT_MAX_SECONDS).ok();

    assert!(std::fs::remove_dir_all(&dir).is_ok());
    assert!(written.is_ok());
    assert!(still_a_link);
    assert_eq!(read_back, Some(vec![0.25]));
    assert!(write("/dev/null", &[0.5]).is_ok());
}

#[test]
fn a_file_whose_writer_never_finished_is_refused() {
    let mut file = encode(&[0.5, 0.25]);
    // The lengths that hound writes first: RIFF at 4, data just before the 8 bytes of samples.
    let data_length = file.len() - 12;
    file[4..8].fill(0);
    file[data_length..data_length + 4].fill(0);
    assert!(matches!(decode(&file), Err(Error::Malformed)));
    // An empty signal that was finished is fine.
    assert!(decode(&encode(&[])).is_ok_and(|samples| samples.is_empty()));
}

#[test]
fn writes_48_khz_mono_float() {
    let file = encode(&[0.5]);
    let spec = WavReader::new(file.as_slice()).map(|wav| wav.spec());
    assert_eq!(
        spec.ok(),
        Some(WavSpec {
            channels: 1,
            sample_rate: SAMPLE_RATE,
            bits_per_sample: 32,
            sample_format: SampleFormat::Float,
        })
    );
}

#[test]
fn a_missing_file_is_an_io_error() {
    let path = std::env::temp_dir().join("nerd-no-such-directory/none.wav");
    assert!(matches!(
        read(&path, DEFAULT_MAX_SECONDS),
        Err(Error::Io(_))
    ));
}

// The expected values below are exact in binary, so they are compared as bits.

#[test]
fn integers_are_divided_by_their_full_scale() {
    let data: Vec<u8> = [i16::MIN, -16384, 0, 1, i16::MAX]
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    let file = Crafted {
        data: &data,
        ..MONO_16
    };
    let expected = [-1.0, -0.5, 0.0, 1.0 / 32768.0, 32767.0 / 32768.0];
    assert_eq!(
        decode(&file.bytes()).map(|s| bits(&s)).ok(),
        Some(bits(&expected))
    );

    // -2^23, 2^22 and -1.
    let file = Crafted {
        width: 3,
        bits: 24,
        data: &[0, 0, 0x80, 0, 0, 0x40, 0xff, 0xff, 0xff],
        ..MONO_16
    };
    let expected = [-1.0, 0.5, -1.0 / 8_388_608.0];
    assert_eq!(
        decode(&file.bytes()).map(|s| bits(&s)).ok(),
        Some(bits(&expected))
    );
    assert_eq!(
        decode(&file.extensible(24)).map(|s| bits(&s)).ok(),
        Some(bits(&expected))
    );

    let data: Vec<u8> = [i32::MIN, 1 << 30, i32::MAX]
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    let file = Crafted {
        width: 4,
        bits: 32,
        data: &data,
        ..MONO_16
    };
    let expected = [-1.0, 0.5, 1.0];
    assert_eq!(
        decode(&file.bytes()).map(|s| bits(&s)).ok(),
        Some(bits(&expected))
    );
}

#[test]
fn integers_of_32_bits_are_read_with_a_longer_fmt_chunk() {
    let data: Vec<u8> = [i32::MIN, 1 << 30]
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    let file = Crafted {
        width: 4,
        bits: 32,
        data: &data,
        ..MONO_16
    };
    let stereo = Crafted {
        channels: 2,
        ..file
    };
    // `cbSize` means nothing for integers, so any value of it is read.
    for (length, cb_size) in [(18, 0), (18, 22), (40, 0), (40, 22), (40, u16::MAX)] {
        let long = file.long(length, cb_size);
        // Another chunk before `fmt ` does not hide it.
        let mut behind = long.clone();
        behind.splice(12..12, *b"JUNK\x02\0\0\0ab");
        for bytes in [long, behind] {
            assert_eq!(
                decode(&bytes).map(|s| bits(&s)).ok(),
                Some(bits(&[-1.0, 0.5])),
                "{length} {cb_size}"
            );
        }
        assert_eq!(
            decode(&stereo.long(length, cb_size)).map(|s| bits(&s)).ok(),
            Some(bits(&[-0.25]))
        );
    }
    // Cut off anywhere, such a file is still an error.
    let good = file.long(40, 0);
    for length in 0..good.len() {
        let result = decode(&good[..length]);
        assert!(
            matches!(result, Err(Error::Malformed)),
            "{length}: {result:?}"
        );
    }
    // Other lengths stay refused.
    for length in [20, 39, 42] {
        let result = decode(&file.long(length, 0));
        assert!(matches!(result, Err(Error::Malformed)), "{result:?}");
    }
}

#[test]
fn stereo_is_the_mean_of_both_channels() {
    let data: Vec<u8> = [i16::MIN, i16::MIN, 16384, 0, i16::MAX, -i16::MAX]
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    let file = Crafted {
        channels: 2,
        data: &data,
        ..MONO_16
    };
    let expected = [-1.0, 0.25, 0.0];
    assert_eq!(
        decode(&file.bytes()).map(|s| bits(&s)).ok(),
        Some(bits(&expected))
    );

    // The largest floats do not overflow in the mean.
    let data: Vec<u8> = [f32::MAX, f32::MAX]
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect();
    let file = Crafted {
        tag: FLOAT,
        channels: 2,
        width: 4,
        bits: 32,
        data: &data,
        ..MONO_16
    };
    assert_eq!(
        decode(&file.bytes()).map(|s| bits(&s)).ok(),
        Some(bits(&[f32::MAX]))
    );
}

#[test]
fn another_rate_is_refused_and_named() {
    for rate in [0, 44_100, 96_000, u32::MAX / 2] {
        let file = Crafted { rate, ..MONO_16 };
        let result = decode(&file.bytes());
        assert!(
            matches!(result, Err(Error::SampleRate(named)) if named == rate),
            "{rate}: {result:?}"
        );
    }
}

#[test]
fn other_channel_counts_are_refused() {
    let file = Crafted {
        channels: 3,
        data: &[0; 6],
        ..MONO_16
    };
    assert!(matches!(decode(&file.bytes()), Err(Error::Channels(3))));
    let file = Crafted {
        channels: 0,
        ..MONO_16
    };
    assert!(matches!(decode(&file.bytes()), Err(Error::Malformed)));
}

#[test]
fn other_sample_formats_are_refused() {
    for file in [
        // 8-bit.
        Crafted {
            width: 1,
            bits: 8,
            ..MONO_16
        }
        .bytes(),
        // A-law.
        Crafted { tag: 6, ..MONO_16 }.bytes(),
        // 24 bits in 4 bytes, in both header forms.
        Crafted {
            width: 4,
            bits: 24,
            data: &[0; 4],
            ..MONO_16
        }
        .bytes(),
        Crafted {
            width: 4,
            bits: 32,
            data: &[0; 4],
            ..MONO_16
        }
        .extensible(24),
        // More valid bits than the container holds.
        MONO_16.extensible(32),
    ] {
        let result = decode(&file);
        assert!(matches!(result, Err(Error::Unsupported)), "{result:?}");
    }
}

#[test]
fn the_length_cap_is_checked_from_the_header() {
    // One second and one sample are declared, none is there.
    let over = Crafted {
        declared: Some((SAMPLE_RATE + 1) * 2),
        data: &[],
        ..MONO_16
    };
    assert!(matches!(
        read_from(over.bytes().as_slice(), 1),
        Err(Error::TooLong { max_seconds: 1 })
    ));
    let huge = Crafted {
        declared: Some(u32::MAX - 1),
        data: &[],
        ..MONO_16
    };
    assert!(matches!(decode(&huge.bytes()), Err(Error::TooLong { .. })));
}

#[test]
fn the_cap_itself_is_allowed() {
    let file = encode(&vec![0.0; SAMPLE_RATE as usize]);
    assert!(read_from(file.as_slice(), 1).is_ok_and(|s| s.len() == SAMPLE_RATE as usize));
    assert!(matches!(
        read_from(file.as_slice(), 0),
        Err(Error::TooLong { .. })
    ));
}

#[test]
fn a_huge_cap_does_not_overflow() {
    assert!(read_from(encode(&[0.5]).as_slice(), u32::MAX).is_ok());
}

#[test]
fn an_endless_chunk_before_the_data_is_not_read_to_its_end() {
    let mut file = b"RIFF\xff\xff\xff\xffWAVEjunk\xff\xff\xff\xff".to_vec();
    file.resize(file.len() + 4 * OVERHEAD_BYTES as usize, 0);
    let mut source = file.as_slice();
    assert!(matches!(read_from(&mut source, 1), Err(Error::Malformed)));
    assert!(source.len() >= 2 * OVERHEAD_BYTES as usize);
}

/// A chunk as it is stored, with the pad byte that follows an odd length.
fn chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut chunk = id.to_vec();
    chunk.extend((body.len() as u32).to_le_bytes());
    chunk.extend(body);
    chunk.resize(chunk.len() + body.len() % 2, 0);
    chunk
}

/// `MONO_16` with `before` ahead of its `fmt ` chunk and `between` ahead of its data.
fn with_chunks(before: &[u8], between: &[u8]) -> Vec<u8> {
    let data = 16384_i16.to_le_bytes();
    let plain = Crafted {
        data: &data,
        ..MONO_16
    }
    .bytes();
    // The RIFF header is 12 bytes and the `fmt ` chunk 24.
    [&plain[..12], before, &plain[12..36], between, &plain[36..]].concat()
}

#[test]
fn chunks_of_odd_length_are_skipped_with_their_pad_byte() {
    let chunks = [
        chunk(b"LIST", b"a"),
        chunk(b"junk", b"abc"),
        chunk(b"fact", b"abcde"),
        chunk(b"LIST", b"ab"),
    ]
    .concat();
    for file in [with_chunks(&chunks, &[]), with_chunks(&[], &chunks)] {
        assert_eq!(decode(&file).ok(), Some(vec![0.5]));
    }
}

#[test]
fn a_missing_pad_byte_or_a_cut_off_chunk_is_an_error() {
    let mut unpadded = chunk(b"LIST", b"abc");
    unpadded.pop();
    let fmt = &Crafted { ..MONO_16 }.bytes()[12..36];
    for file in [
        with_chunks(&unpadded, &[]),
        with_chunks(&[], &unpadded),
        // A second `fmt ` chunk.
        with_chunks(&[], fmt),
        // A `fmt ` chunk that is too long to be kept. It is the only one, and `hound` would call
        // its format unsupported if it got it.
        [
            b"RIFF\x10\0\0\0WAVE".as_slice(),
            &chunk(b"fmt ", &[0; 1026]),
            &chunk(b"data", &[]),
        ]
        .concat(),
        // The file ends where the pad byte belongs.
        [b"RIFF\x10\0\0\0WAVE".as_slice(), &unpadded].concat(),
    ] {
        let result = decode(&file);
        assert!(matches!(result, Err(Error::Malformed)), "{result:?}");
    }
}

#[test]
fn bytes_after_an_extensible_fmt_chunk_are_not_taken_for_a_chunk() {
    let data = 16384_i16.to_le_bytes();
    let good = Crafted {
        data: &data,
        ..MONO_16
    }
    .extensible(16);
    assert_eq!(decode(&good).ok(), Some(vec![0.5]));
    // Eight more bytes in the `fmt ` chunk that look like the header of a data chunk. Its "samples"
    // would be the header of the real one.
    let mut file = good;
    file[16..20].copy_from_slice(&48_u32.to_le_bytes());
    file.splice(60..60, *b"data\x0a\0\0\0");
    let result = decode(&file);
    assert!(matches!(result, Err(Error::Malformed)), "{result:?}");
}

#[test]
fn damaged_files_are_errors() {
    let good = encode(&[0.25, -0.25]);
    for length in 0..good.len() {
        let result = decode(&good[..length]);
        assert!(
            matches!(result, Err(Error::Malformed)),
            "{length}: {result:?}"
        );
    }
    for file in [
        // A data length that is not a whole number of samples.
        Crafted {
            declared: Some(3),
            data: &[0; 3],
            ..MONO_16
        },
        // Half a stereo frame.
        Crafted {
            channels: 2,
            ..MONO_16
        },
        // Containers of no bytes.
        Crafted {
            width: 0,
            ..MONO_16
        },
        Crafted {
            width: 0,
            bits: 0,
            ..MONO_16
        },
    ] {
        let result = decode(&file.bytes());
        assert!(matches!(result, Err(Error::Malformed)), "{result:?}");
    }
    // No `fmt ` chunk.
    assert!(matches!(
        decode(b"RIFF\x0c\0\0\0WAVEdata\0\0\0\0"),
        Err(Error::Malformed)
    ));
}

proptest! {
    #![proptest_config(ProptestConfig {
        rng_seed: RngSeed::Fixed(PROPTEST_SEED),
        ..ProptestConfig::default()
    })]

    #[test]
    fn any_samples_make_the_round_trip(words in prop::collection::vec(any::<u32>(), 0..200)) {
        let samples: Vec<f32> = words.iter().map(|&word| f32::from_bits(word)).collect();
        prop_assert_eq!(decode(&encode(&samples)).map(|s| bits(&s)).ok(), Some(words));
    }

    #[test]
    fn any_header_fields_give_samples_or_an_error(
        tag in prop_oneof![Just(PCM), Just(FLOAT), any::<u16>()],
        channels in prop_oneof![0..4_u16, any::<u16>()],
        width in prop_oneof![0..6_u16, any::<u16>()],
        bits in prop_oneof![Just(16_u16), Just(24), Just(32), any::<u16>()],
        valid in prop_oneof![Just(16_u16), Just(24), Just(32), any::<u16>()],
        declared in prop::option::of(any::<u32>()),
        data in prop::collection::vec(any::<u8>(), 0..64),
    ) {
        let file = Crafted { tag, channels, rate: SAMPLE_RATE, width, bits, declared, data: &data };
        let _ = decode(&file.bytes());
        let _ = decode(&file.long(18, valid));
        let _ = decode(&file.long(40, valid));
        if width < 16 && channels < 16 {
            let _ = decode(&file.extensible(valid));
        }
    }

    #[test]
    fn any_bytes_give_samples_or_an_error(bytes in prop::collection::vec(any::<u8>(), 0..300)) {
        let _ = decode(&bytes);
    }
}
