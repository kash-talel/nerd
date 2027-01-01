//! Writes the seed corpus of every target to `fuzz/corpus/<target>/`: valid codewords, clean and with
//! as much damage as can be repaired. The fuzzer starts from them instead of having to find a
//! codeword by chance. Run it with `cargo run --manifest-path fuzz/Cargo.toml --example seed_corpus`.

use std::error::Error;
use std::fs;
use std::io::Cursor;
use std::path::Path;

use nerd_audio::wav;
use nerd_fec::rs::ReedSolomon;
use nerd_fec::{circ, header};
use nerd_fuzz::{Area, Frame, Marked, Recording, Word};
use nerd_modem::modulate::{render, symbols_from_bytes};
use nerd_modem::profile::Profile;
use nerd_modem::sync::lead_in;

/// The codes of the Air Book, the longest one and the shortest one.
const CODES: [(usize, usize); 5] = [(32, 8), (28, 24), (32, 28), (255, 223), (2, 1)];

fn main() -> Result<(), Box<dyn Error>> {
    for (n, k) in CODES {
        let sent = ReedSolomon::new(n, k)?.encode(&pattern(k))?;
        let t = (n - k) / 2;
        for (name, word) in [("clean", sent.clone()), ("errors", damage(&sent, 0..t))] {
            let seed = Word { n, k, word: &word }.bytes();
            write("rs_decode", &format!("{name}-{n}-{k}"), &seed)?;
        }

        // As many marks as the code takes; then half as many, with errors in other bytes.
        for (name, marks, errors) in [("full", n - k, 0), ("mixed", t, (n - k - t) / 2)] {
            let word = damage(&sent, 0..marks + errors);
            let erasures: Vec<u8> = (0..marks as u8).collect();
            let seed = Marked {
                n,
                k,
                erasures: &erasures,
                word: &word,
            }
            .bytes();
            write("rs_erasures", &format!("{name}-{n}-{k}"), &seed)?;
        }
    }

    for body_len in [0, 1, 24, 48, 336, circ::MAX_BODY_LEN] {
        let sent = circ::encode(&pattern(body_len))?;
        let trusted = vec![0; sent.len()];
        // A burst that C1 repairs alone: 2 bytes for each codeword.
        let burst = damage(&sent, 0..sent.len() / 16);
        // Twice that, marked as doubtful: only the tries with doubts can repair it.
        let long_burst = damage(&sent, 0..sent.len() / 8);
        let mut doubt = trusted.clone();
        doubt[..sent.len() / 8].fill(200);
        for (name, air, doubt) in [
            ("clean", &sent, &trusted),
            ("burst", &burst, &trusted),
            ("doubts", &long_burst, &doubt),
        ] {
            let seed = Area {
                body_len,
                air,
                doubt,
            }
            .bytes();
            write("circ_decode", &format!("{name}-{body_len}"), &seed)?;
        }
    }

    for (kind, body_len) in [(0x01, 48), (0x02, 560), (0x11, 33), (0x12, 82), (0x13, 0)] {
        let [high, low] = (body_len as u16).to_be_bytes();
        let data = [0x6E, 0x64, 1, 1, kind, 0, high, low];
        let area = circ::encode(&pattern(body_len))?;
        let seed = Frame { data, area: &area }.bytes();
        write("frame", &format!("kind-{kind:02x}"), &seed)?;
        // As the target reads the area as a header, too.
        let area = damage(&header::encode(data), 0..12);
        let seed = Frame { data, area: &area }.bytes();
        write("frame", &format!("header-{kind:02x}"), &seed)?;
    }
    // More damage than can be found, and a low confidence in exactly these bytes.
    let data = [0x6E, 0x64, 1, 1, 1, 0, 0, 24];
    let mut area = damage(&circ::encode(&pattern(24))?, 4..8);
    area.extend([[0; 8], [40; 8]].concat());
    write("frame", "doubts", &Frame { data, area: &area }.bytes())?;
    let data = [0x6E, 0x64, 1, 1, 2, 0, 0xFF, 0xFF];
    write("frame", "over-the-cap", &Frame { data, area: &[] }.bytes())?;

    for len in [0, 1, 480] {
        let samples: Vec<f32> = pattern(len).iter().map(|&b| f32::from(b) / 256.0).collect();
        let mut file = Cursor::new(Vec::new());
        wav::write_to(&mut file, &samples)?;
        write("wav_read", &format!("float-{len}"), &file.into_inner())?;
    }
    // Stereo 16-bit, which `wav::write_to` does not make.
    let stereo16 =
        b"RIFF\x2c\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0\x80\xbb\0\0\0\xee\x02\0\x04\0\x10\0\
                     data\x08\0\0\0\x01\0\x02\0\xff\x7f\0\x80";
    write("wav_read", "stereo-16", stereo16)?;

    // Every tone of the even grid repeats after 960 samples. The first ones are a ramp, so skip them.
    let tones = render(&symbols_from_bytes(&[0x6E, 0x64]), &Profile::AUDIBLE);
    let not_clean = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX, -1.5];
    for (name, start, samples) in [
        ("tones", 2_400, &tones[480..1_440]),
        ("too-late", 2_881, &tones[480..1_440]),
        ("not-clean", 2_400, &not_clean),
        ("silence", 2_880, &[0.0]),
        ("empty", 0, &[]),
    ] {
        let samples = samples.to_vec();
        write("demodulate", name, &Recording { start, samples }.bytes())?;
    }

    let start_of_message = lead_in(&Profile::AUDIBLE);
    for (name, start, samples) in [
        ("chirp", 0, &start_of_message[..]),
        ("second-block", 50_000, &start_of_message),
        ("half-a-chirp", 9_000, &start_of_message[4_800..]),
        ("tones", 9_000, &tones[480..1_440]),
        ("not-clean", 9_000, &not_clean),
        ("silence", 0, &[0.0]),
    ] {
        let samples = samples.to_vec();
        write("detect", name, &Recording { start, samples }.bytes())?;
    }

    // `start` is the length of the pieces.
    for (name, start, samples) in [
        ("clean-message", 1_000, &[0.0][..]),
        ("chirp-first", 480, &start_of_message),
        ("tones", 4_096, &tones[480..1_440]),
        ("not-clean", 16, &not_clean),
        ("nothing", 65_535, &[]),
    ] {
        let samples = samples.to_vec();
        write(
            "receiver_audio",
            name,
            &Recording { start, samples }.bytes(),
        )?;
    }
    Ok(())
}

/// Bytes that are not all the same.
fn pattern(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i * i / 7 + 31 * i) as u8).collect()
}

/// `word` with every byte in `range` changed.
fn damage(word: &[u8], range: std::ops::Range<usize>) -> Vec<u8> {
    let mut word = word.to_vec();
    for byte in &mut word[range] {
        *byte ^= 0xA5;
    }
    word
}

fn write(target: &str, name: &str, seed: &[u8]) -> std::io::Result<()> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("corpus")
        .join(target);
    fs::create_dir_all(&dir)?;
    fs::write(dir.join(format!("seed-{name}")), seed)
}
