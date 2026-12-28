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

/// The longest `fmt ` chunk that is kept. The formats that are read need at most 40 bytes.
const MAX_FMT_BYTES: u32 = 1024;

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
    let max_frames = u64::from(max_seconds) * u64::from(SAMPLE_RATE);
    // At most two channels of four bytes each.
    let max_bytes = max_frames.saturating_mul(8).saturating_add(OVERHEAD_BYTES);
    let mut source = start.as_slice().chain(reader).take(max_bytes);
    let header = read_header(&mut source)?;
    let consumed = Cell::new(0);
    let counted = Counted {
        inner: header.as_slice().chain(source),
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

/// Reads up to the first sample and returns the header without the chunks that are not needed.
///
/// `hound` skips a chunk by its declared length, but RIFF follows a chunk of odd length with a pad
/// byte. So the chunks before the data are walked here, and `hound` gets only the RIFF header, the
/// `fmt ` chunk and the header of the data chunk.
///
/// `hound` also refuses 32-bit integers when their `fmt ` chunk is 18 or 40 bytes long, as some
/// programs write it. Such a chunk is cut to the 16 bytes that hold all its fields for this format;
/// `cbSize` and what follows it mean nothing for integers.
fn read_header(source: &mut impl Read) -> Result<Vec<u8>, Error> {
    let mut header = Vec::new();
    append(source, &mut header, 12)?;
    if !(header.starts_with(b"RIFF") && header.ends_with(b"WAVE")) {
        return Err(Error::Malformed);
    }
    let mut has_fmt = false;
    loop {
        let start = header.len();
        append(source, &mut header, 8)?;
        let mut length = [0; 4];
        length.copy_from_slice(&header[start + 4..]);
        let length = u32::from_le_bytes(length);
        let pad = u64::from(length % 2);
        match &header[start..start + 4] {
            b"data" => return Ok(header),
            b"fmt " => {
                if has_fmt || length > MAX_FMT_BYTES {
                    return Err(Error::Malformed);
                }
                has_fmt = true;
                append(source, &mut header, u64::from(length))?;
                skip(source, pad)?;
                let body = &header[start + 8..];
                // `hound` reads 40 bytes of `WAVEFORMATEXTENSIBLE` (tag 0xfffe) and would take the
                // rest for the next chunk.
                if length > 40 && body.starts_with(&[0xfe, 0xff]) {
                    return Err(Error::Malformed);
                }
                // Integer PCM (tag 1) of 32 bits, in the longer forms.
                if matches!(length, 18 | 40) && body.starts_with(&[1, 0]) && body[14..16] == [32, 0]
                {
                    header[start + 4..start + 8].copy_from_slice(&16_u32.to_le_bytes());
                    header.truncate(start + 8 + 16);
                }
            }
            _ => {
                header.truncate(start);
                skip(source, u64::from(length) + pad)?;
            }
        }
    }
}

/// Appends the next `count` bytes of `source` to `buffer`, which grows only as they arrive.
fn append(source: &mut impl Read, buffer: &mut Vec<u8>, count: u64) -> Result<(), Error> {
    if source.take(count).read_to_end(buffer)? as u64 != count {
        return Err(Error::Malformed);
    }
    Ok(())
}

/// Reads and drops the next `count` bytes of `source`.
fn skip(source: &mut impl Read, count: u64) -> Result<(), Error> {
    if io::copy(&mut source.take(count), &mut io::sink())? != count {
        return Err(Error::Malformed);
    }
    Ok(())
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
