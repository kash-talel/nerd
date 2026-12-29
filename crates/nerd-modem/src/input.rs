//! Samples from outside: everything that a microphone or a WAV file delivers is untrusted.

/// Makes a sample safe to calculate with (Air Book, section 7.1): NaN and infinity become 0, and other
/// values outside [-1, 1] become the nearest end of that range.
///
/// Cleaning a clean sample does not change it.
#[must_use]
pub fn clean(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[test]
    fn samples_are_cleaned_as_the_air_book_says() {
        for (sample, cleaned) in [
            (f32::NAN, 0.0),
            (f32::INFINITY, 0.0),
            (f32::NEG_INFINITY, 0.0),
            (f32::MAX, 1.0),
            (-1.5, -1.0),
            (1.0, 1.0),
            (-0.25, -0.25),
            (f32::MIN_POSITIVE, f32::MIN_POSITIVE),
        ] {
            assert_eq!(clean(sample).to_bits(), f32::to_bits(cleaned), "{sample}");
        }
    }
}
