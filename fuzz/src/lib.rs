//! How each target reads its input. The targets and the seed generator (`examples/seed_corpus.rs`)
//! share these layouts, so a seed cannot drift from the target that reads it.
//!
//! The layouts are plain bytes, so that a crash file can be copied into a test by hand.

use nerd_modem::demodulate::SoftSymbol;

/// The input of `rs_decode`: `n`, `k`, then the received word.
pub struct Word<'a> {
    pub n: usize,
    pub k: usize,
    pub word: &'a [u8],
}

impl<'a> Word<'a> {
    pub fn parse(input: &'a [u8]) -> Option<Self> {
        let [n, k, word @ ..] = input else {
            return None;
        };
        Some(Self {
            n: usize::from(*n),
            k: usize::from(*k),
            word,
        })
    }

    pub fn bytes(&self) -> Vec<u8> {
        [&[self.n as u8, self.k as u8], self.word].concat()
    }
}

/// The input of `rs_erasures`: `n`, `k`, the number of marks, that many indices, then the word.
pub struct Marked<'a> {
    pub n: usize,
    pub k: usize,
    pub erasures: &'a [u8],
    pub word: &'a [u8],
}

impl<'a> Marked<'a> {
    pub fn parse(input: &'a [u8]) -> Option<Self> {
        let [n, k, count, rest @ ..] = input else {
            return None;
        };
        let (erasures, word) = rest.split_at(rest.len().min(usize::from(*count)));
        Some(Self {
            n: usize::from(*n),
            k: usize::from(*k),
            erasures,
            word,
        })
    }

    pub fn bytes(&self) -> Vec<u8> {
        let head = [self.n as u8, self.k as u8, self.erasures.len() as u8];
        [&head, self.erasures, self.word].concat()
    }
}

/// The input of `circ_decode`: the body length (two bytes, low first), then the received bytes and
/// their doubts, half each.
pub struct Area<'a> {
    pub body_len: usize,
    pub air: &'a [u8],
    pub doubt: &'a [u8],
}

impl<'a> Area<'a> {
    pub fn parse(input: &'a [u8]) -> Option<Self> {
        let [low, high, rest @ ..] = input else {
            return None;
        };
        let (air, doubt) = rest.split_at(rest.len() / 2);
        Some(Self {
            body_len: usize::from(u16::from_le_bytes([*low, *high])),
            air,
            doubt,
        })
    }

    pub fn bytes(&self) -> Vec<u8> {
        let len = (self.body_len as u16).to_le_bytes();
        [&len, self.air, self.doubt].concat()
    }
}

/// The input of `frame`: the 8 data bytes of a header, then the received bytes of the program area. The
/// target also reads those as a header. Bytes after the end of the program area say how sure the receiver
/// is of its half bytes; see [`unsure`].
pub struct Frame<'a> {
    pub data: [u8; 8],
    pub area: &'a [u8],
}

impl<'a> Frame<'a> {
    pub fn parse(input: &'a [u8]) -> Option<Self> {
        let (data, area) = input.split_first_chunk()?;
        Some(Self { data: *data, area })
    }

    pub fn bytes(&self) -> Vec<u8> {
        [&self.data, self.area].concat()
    }
}

/// The symbols that carry `bytes`, two each. An odd byte at the end is left out.
pub fn heard(bytes: &[u8]) -> Vec<SoftSymbol> {
    bytes
        .as_chunks()
        .0
        .iter()
        .map(|&[first, second]| SoftSymbol {
            nibbles: [first >> 4, first & 0x0F, second >> 4, second & 0x0F],
            confidence: [10.0; 4],
        })
        .collect()
}

/// Gives the half bytes of `symbols` the confidences that `bytes` stand for, one each: 0 is a clear one, 255
/// is not a number, and the others are 1/32 to 8. Half bytes without an entry keep theirs.
pub fn unsure(mut symbols: Vec<SoftSymbol>, bytes: &[u8]) -> Vec<SoftSymbol> {
    let confidences = symbols.iter_mut().flat_map(|s| &mut s.confidence);
    for (confidence, &byte) in confidences.zip(bytes) {
        *confidence = match byte {
            0 => 10.0,
            255 => f64::NAN,
            _ => f64::from(byte) / 32.0,
        };
    }
    symbols
}

/// The input of `demodulate`, `detect` and `receiver_audio`: a number (two bytes, low first), then the bits
/// of `f32` samples (four bytes each, low first), which the target repeats until they fill a recording.
/// The number is where the second symbol starts for `demodulate`, where the samples start for `detect`, and
/// the length of the pieces for `receiver_audio`.
pub struct Recording {
    pub start: usize,
    pub samples: Vec<f32>,
}

impl Recording {
    pub fn parse(input: &[u8]) -> Option<Self> {
        let [low, high, rest @ ..] = input else {
            return None;
        };
        let samples = rest
            .as_chunks()
            .0
            .iter()
            .map(|&bytes| f32::from_le_bytes(bytes))
            .collect();
        Some(Self {
            start: usize::from(u16::from_le_bytes([*low, *high])),
            samples,
        })
    }

    pub fn bytes(&self) -> Vec<u8> {
        let mut bytes = (self.start as u16).to_le_bytes().to_vec();
        bytes.extend(self.samples.iter().flat_map(|sample| sample.to_le_bytes()));
        bytes
    }
}
