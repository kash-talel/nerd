//! WAV files, so that the whole pipeline runs without a sound device.
//!
//! [`write()`] writes 48 kHz mono 32-bit float, the signal of section 1 of the Air Book. [`read`]
//! takes mono or stereo, 16, 24 or 32-bit integer or 32-bit float, at 48 kHz. There is no resampling
//! yet, so another rate is an error that names it.
//!
//! **Scaling.** An integer sample of `b` bits is divided by 2^(b-1): 16-bit -32768 becomes -1.0 and
//! 32767 becomes 32767/32768. 32-bit integers are rounded to the nearest `f32`, so the largest ones
//! become 1.0. Stereo is the mean of the two channels. Float samples are passed on unchanged.
//!
//! A WAV file is untrusted (`docs/spec/security-model.md`, section 5). [`read`] never panics, checks
//! the length in the header against a cap before it allocates, and reads a bounded number of bytes.
//! It does **not** clean the samples: they may be NaN, infinite or far outside [-1, 1]. Rule U2
//! makes that the job of the receiver's entry, for the microphone and files alike.

use std::cell::Cell;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Seek, Write};
use std::path::{Path, PathBuf};

use hound::{SampleFormat, WavReader, WavSpec, WavWriter};

/// The only sample rate, in samples for each second.
pub const SAMPLE_RATE: u32 = 48_000;

/// The usual cap on the length of a file that is read.
pub const DEFAULT_MAX_SECONDS: u32 = 120;

/// The bytes a file may hold besides its samples: the header and other chunks before the data.
const OVERHEAD_BYTES: u64 = 1 << 20;

/// The longest signal whose sizes fit the 32-bit fields of a WAV header.
const MAX_WRITE_SAMPLES: usize = (u32::MAX as usize - 1024) / 4;

/// Why a WAV file could not be read or written. It carries no content of the file.
#[derive(Debug)]
pub enum Error {
    /// The file system failed.
    Io(io::Error),
    /// Not a WAV file, or a damaged or cut-off one.
    Malformed,
    /// A WAV file in a sample format that is not read.
    Unsupported,
    /// Neither mono nor stereo.
    Channels(u16),
    /// Not 48 kHz.
    SampleRate(u32),
    /// Longer than the cap, which is given in seconds.
    TooLong { max_seconds: u32 },
    /// More samples than a WAV file can hold, or than there is memory for.
    TooLarge,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "WAV file: {error}"),
            Self::Malformed => f.write_str("not a WAV file, or a damaged one"),
            Self::Unsupported => f.write_str(
                "unsupported WAV sample format (16, 24 or 32-bit integer or 32-bit float)",
            ),
            Self::Channels(channels) => {
                write!(
                    f,
                    "WAV file has {channels} channels, only mono and stereo are read"
                )
            }
            Self::SampleRate(rate) => write!(
                f,
                "WAV file is at {rate} Hz, only {SAMPLE_RATE} Hz is read (resample it first)"
            ),
            Self::TooLong { max_seconds } => {
                write!(f, "WAV file is longer than {max_seconds} s")
            }
            Self::TooLarge => f.write_str("too many samples for a WAV file or for memory"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// Reads the file at `path` as 48 kHz mono, refusing one longer than `max_seconds`
/// (usually [`DEFAULT_MAX_SECONDS`]).
pub fn read(path: impl AsRef<Path>, max_seconds: u32) -> Result<Vec<f32>, Error> {
    read_from(BufReader::new(File::open(path)?), max_seconds)
}

/// [`read`] from any source of bytes.
pub fn read_from(mut reader: impl Read, max_seconds: u32) -> Result<Vec<f32>, Error> {
    // hound ignores the RIFF length. Many writers, hound's included, leave it 0 until they finish,
    // and the data length too: such a file was cut off and would pass for an empty signal.
    let mut start = Vec::new();
    reader.by_ref().take(8).read_to_end(&mut start)?;
    if start.get(4..8) == Some(&[0; 4]) {
        return Err(Error::Malformed);
    }
    let reader = start.as_slice().chain(reader);

    let max_frames = u64::from(max_seconds) * u64::from(SAMPLE_RATE);
    // At most two channels of four bytes each.
    let max_bytes = max_frames.saturating_mul(8).saturating_add(OVERHEAD_BYTES);
    let mut reader = reader.take(max_bytes);
    let header = read_header(&mut reader)?;
    let consumed = Cell::new(0);
    let counted = Counted {
        inner: header.as_slice().chain(reader),
        consumed: &consumed,
    };
    let mut wav = WavReader::new(counted).map_err(read_error)?;

    let spec = wav.spec();
    if !(1..=2).contains(&spec.channels) {
        return Err(Error::Channels(spec.channels));
    }
    if spec.sample_rate != SAMPLE_RATE {
        return Err(Error::SampleRate(spec.sample_rate));
    }
    // From the header, so checked before anything is allocated (rule U3).
    let frames = wav.duration();
    if u64::from(frames) > max_frames {
        return Err(Error::TooLong { max_seconds });
    }
    let channels = usize::from(spec.channels);
    let frames = usize::try_from(frames).map_err(|_| Error::TooLarge)?;

    match (spec.sample_format, spec.bits_per_sample) {
        (SampleFormat::Float, 32) => downmix(wav.samples::<f32>(), frames, channels),
        (SampleFormat::Int, bits @ (16 | 24 | 32)) => {
            let scale = 1.0 / (1_u64 << (bits - 1)) as f32;
            let start = consumed.get();
            let width = u64::from(bits / 8);
            let samples = wav.samples::<i32>().enumerate().map(|(index, sample)| {
                let sample = sample?;
                // hound also reads 24 bits from 4-byte containers, but takes the low three bytes,
                // which is wrong for the left-justified samples of the WAV format. Refuse it.
                if index == 0 && consumed.get() - start != width {
                    return Err(hound::Error::Unsupported);
                }
                Ok(sample as f32 * scale)
            });
            downmix(samples, frames, channels)
        }
        _ => Err(Error::Unsupported),
    }
}

/// Takes the chunks before the samples from `source`, for hound to parse in its place.
///
/// hound refuses 32-bit integers when their `fmt ` chunk is 18 or 40 bytes long, as some programs
/// write it. Such a chunk is cut to the 16 bytes that hold all its fields for this format; `cbSize`
/// and what follows it mean nothing for integers. Everything else is passed on as it is. The walk
/// stops at the samples, at the end of the input, at [`OVERHEAD_BYTES`], or where hound would not
/// step over a chunk by its declared length. hound then reads on from there and judges the file.
fn read_header(source: &mut impl Read) -> io::Result<Vec<u8>> {
    // Appends the next `count` bytes, and says whether all of them were there.
    let mut take = |header: &mut Vec<u8>, count: u64| -> io::Result<bool> {
        let read = source.by_ref().take(count).read_to_end(header)?;
        Ok(read as u64 == count)
    };
    let mut header = Vec::new();
    if !take(&mut header, 12)? || !header.starts_with(b"RIFF") || !header.ends_with(b"WAVE") {
        return Ok(header);
    }
    loop {
        let start = header.len();
        if !take(&mut header, 8)? {
            break;
        }
        let Some(&[a, b, c, d, e, f, g, h]) = header.get(start..) else {
            break;
        };
        let (kind, length) = ([a, b, c, d], u32::from_le_bytes([e, f, g, h]));
        let is_fmt = kind == *b"fmt ";
        // hound reads 4 bytes of a `fact` chunk and, of a `fmt ` chunk, only these lengths whole.
        if kind == *b"data"
            || (kind == *b"fact" && length != 4)
            || (is_fmt && !matches!(length, 16 | 18 | 40))
            || header.len() as u64 + u64::from(length) > OVERHEAD_BYTES
            || !take(&mut header, u64::from(length))?
        {
            break;
        }
        // Integer PCM (tag 1) of 32 bits, in the longer forms.
        let body = header.get(start + 8..).unwrap_or_default();
        if is_fmt && length != 16 && body.starts_with(&[1, 0]) && body.get(14..16) == Some(&[32, 0])
        {
            if let Some(field) = header.get_mut(start + 4..start + 8) {
                field.copy_from_slice(&16_u32.to_le_bytes());
            }
            header.truncate(start + 8 + 16);
        }
    }
    Ok(header)
}

/// Writes `samples` to `path` as 48 kHz mono 32-bit float, replacing a file that is there.
///
/// The file is completed under a temporary name beside `path` and then renamed, so a failure leaves
/// the old file as it was and never a partial one at `path`. A link to a file stays a link: its
/// target is replaced. A device such as `/dev/null` is written directly.
pub fn write(path: impl AsRef<Path>, samples: &[f32]) -> Result<(), Error> {
    check_length(samples)?;
    let mut path = path.as_ref().to_path_buf();
    // Follows links; an error means that there is nothing to keep, or shows again below.
    if let Ok(target) = fs::metadata(&path) {
        if !target.is_file() && !target.is_dir() {
            return write_to(BufWriter::new(File::create(&path)?), samples);
        }
        if fs::symlink_metadata(&path)?.is_symlink() {
            path = fs::canonicalize(&path)?;
        }
    }
    let (file, temporary) = create_beside(&path)?;
    let mut result = write_to(BufWriter::new(&file), samples)
        .and_then(|()| file.sync_all().map_err(Error::from));
    drop(file);
    if result.is_ok() {
        result = fs::rename(&temporary, &path).map_err(Error::from);
    }
    if result.is_err() {
        // The first error is the one to report.
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// Creates a new file with an unused name in the directory of `path`.
fn create_beside(path: &Path) -> io::Result<(File, PathBuf)> {
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    let mut last = io::Error::from(io::ErrorKind::AlreadyExists);
    for attempt in 0..100 {
        let mut temporary = name.to_os_string();
        temporary.push(format!(".{}-{attempt}.tmp", std::process::id()));
        let temporary = path.with_file_name(temporary);
        match File::create_new(&temporary) {
            Ok(file) => return Ok((file, temporary)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => last = error,
            Err(error) => return Err(error),
        }
    }
    Err(last)
}

/// [`write()`] to any seekable sink, starting at its beginning.
pub fn write_to(writer: impl Write + Seek, samples: &[f32]) -> Result<(), Error> {
    check_length(samples)?;
    let spec = WavSpec {
        channels: 1,
        sample_rate: SAMPLE_RATE,
        bits_per_sample: 32,
        sample_format: SampleFormat::Float,
    };
    let mut wav = WavWriter::new(writer, spec).map_err(write_error)?;
    for &sample in samples {
        wav.write_sample(sample).map_err(write_error)?;
    }
    wav.finalize().map_err(write_error)
}

fn check_length(samples: &[f32]) -> Result<(), Error> {
    if samples.len() > MAX_WRITE_SAMPLES {
        return Err(Error::TooLarge);
    }
    Ok(())
}

/// Collects `frames` frames of `channels` (1 or 2) interleaved samples, one mean for each frame.
fn downmix(
    mut samples: impl Iterator<Item = hound::Result<f32>>,
    frames: usize,
    channels: usize,
) -> Result<Vec<f32>, Error> {
    let mut mono = Vec::new();
    mono.try_reserve_exact(frames)
        .map_err(|_| Error::TooLarge)?;
    let mut next = || samples.next().ok_or(Error::Malformed)?.map_err(read_error);
    for _ in 0..frames {
        let first = next()?;
        mono.push(if channels == 2 {
            // Halved before the sum, which therefore cannot overflow.
            first * 0.5 + next()? * 0.5
        } else {
            first
        });
    }
    Ok(mono)
}

fn read_error(error: hound::Error) -> Error {
    match error {
        // hound reports the end of the input as `Other`; the system's errors have other kinds.
        hound::Error::IoError(error) if error.kind() != io::ErrorKind::Other => Error::Io(error),
        hound::Error::Unsupported | hound::Error::TooWide | hound::Error::InvalidSampleFormat => {
            Error::Unsupported
        }
        _ => Error::Malformed,
    }
}

fn write_error(error: hound::Error) -> Error {
    match error {
        hound::Error::IoError(error) => Error::Io(error),
        _ => Error::Unsupported,
    }
}

/// Counts the bytes taken from `inner`, to learn how wide a stored sample is.
struct Counted<'a, R> {
    inner: R,
    consumed: &'a Cell<u64>,
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let count = self.inner.read(buf)?;
        self.consumed
            .set(self.consumed.get().saturating_add(count as u64));
        Ok(count)
    }
}

#[cfg(test)]
mod tests;
