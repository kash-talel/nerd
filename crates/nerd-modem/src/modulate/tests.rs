//! The worked example of the Air Book, and what the sound looks like to an FFT.

use approx::assert_abs_diff_eq;
use nerd_channel::{Awgn, Channel};
use proptest::prelude::*;
use proptest::test_runner::RngSeed;
use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{RngCore, SeedableRng};
use rustfft::FftPlanner;
use rustfft::num_complex::Complex;

use super::*;

const AUDIBLE: Profile = Profile::AUDIBLE;
const SPECTRUM_SEED: u64 = 26;
const SPLATTER_SEED: u64 = 27;
const NOISE_SEED: u64 = 28;
const PROPTEST_SEED: u64 = 0x6E65_7264;

/// Everything nerd. plays lies in this range: the chirps sweep from one end to the other.
const BAND_HZ: std::ops::RangeInclusive<f64> = 1_500.0..=5_000.0;

/// At most a thousandth of the energy of any symbol may lie outside [`BAND_HZ`]. The worst symbols are
/// those with a tone at 1600 Hz, about 0.6 dB below this limit; half of all symbols are below -59 dB.
const SPLATTER_LIMIT_DB: f64 = -30.0;

/// The bytes, tones and frequencies of symbols 0 to 31 of the worked example (Air Book, section 9).
#[rustfmt::skip]
const WORKED_EXAMPLE: [([u8; 2], [u8; 4], [u32; 4]); 32] = [
    ([0x6E, 0x64], [4, 11, 4, 7], [1800, 2950, 3400, 4350]),
    ([0x01, 0x01], [0, 1, 0, 1], [1625, 2475, 3225, 4075]),
    ([0x01, 0x00], [0, 1, 0, 0], [1600, 2450, 3200, 4000]),
    ([0x00, 0x0A], [0, 0, 0, 12], [1625, 2425, 3225, 4625]),
    ([0x40, 0x87], [7, 0, 15, 5], [1950, 2400, 3950, 4250]),
    ([0xB3, 0x07], [13, 2, 0, 5], [2275, 2525, 3225, 4275]),
    ([0xD8, 0x69], [9, 15, 4, 14], [2050, 3150, 3400, 4700]),
    ([0xA1, 0x5F], [12, 1, 6, 10], [2225, 2475, 3525, 4525]),
    ([0xEE, 0x88], [11, 11, 15, 15], [2150, 2950, 3950, 4750]),
    ([0xDB, 0xCE], [9, 13, 8, 11], [2075, 3075, 3625, 4575]),
    ([0x51, 0x83], [6, 1, 15, 2], [1900, 2450, 3950, 4100]),
    ([0x29, 0xFE], [3, 14, 10, 11], [1775, 3125, 3725, 4575]),
    ([0x05, 0x40], [0, 6, 7, 0], [1600, 2700, 3550, 4000]),
    ([0x4C, 0x8F], [7, 8, 15, 10], [1975, 2825, 3975, 4525]),
    ([0x19, 0x2F], [1, 14, 3, 10], [1650, 3100, 3350, 4500]),
    ([0xF6, 0x0D], [10, 4, 0, 9], [2125, 2625, 3225, 4475]),
    ([0x68, 0x65], [4, 15, 4, 6], [1800, 3150, 3400, 4300]),
    ([0x6C, 0x6C], [4, 8, 4, 8], [1825, 2825, 3425, 4425]),
    ([0x6F, 0x20], [4, 10, 3, 0], [1800, 2900, 3350, 4000]),
    ([0x6E, 0x65], [4, 11, 4, 6], [1825, 2975, 3425, 4325]),
    ([0x72, 0x64], [5, 3, 4, 7], [1850, 2550, 3400, 4350]),
    ([0x00, 0x00], [0, 0, 0, 0], [1625, 2425, 3225, 4025]),
    ([0x00, 0x00], [0, 0, 0, 0], [1600, 2400, 3200, 4000]),
    ([0x00, 0x00], [0, 0, 0, 0], [1625, 2425, 3225, 4025]),
    ([0x00, 0x00], [0, 0, 0, 0], [1600, 2400, 3200, 4000]),
    ([0x00, 0x00], [0, 0, 0, 0], [1625, 2425, 3225, 4025]),
    ([0x00, 0x00], [0, 0, 0, 0], [1600, 2400, 3200, 4000]),
    ([0x00, 0x00], [0, 0, 0, 0], [1625, 2425, 3225, 4025]),
    ([0x4D, 0x19], [7, 9, 1, 14], [1950, 2850, 3250, 4700]),
    ([0xBA, 0xB1], [13, 12, 13, 1], [2275, 3025, 3875, 4075]),
    ([0x00, 0x00], [0, 0, 0, 0], [1600, 2400, 3200, 4000]),
    ([0x00, 0x00], [0, 0, 0, 0], [1625, 2425, 3225, 4025]),
];

fn random_symbols(seed: u64, count: usize) -> Vec<Symbol> {
    let mut bytes = vec![0; 2 * count];
    ChaCha8Rng::seed_from_u64(seed).fill_bytes(&mut bytes);
    symbols_from_bytes(&bytes)
}

/// The energy in each FFT bin from 0 Hz to half the sample rate.
fn spectrum(samples: &[f32]) -> Vec<f64> {
    let mut bins: Vec<_> = samples
        .iter()
        .map(|&x| Complex::new(f64::from(x), 0.0))
        .collect();
    FftPlanner::new()
        .plan_fft_forward(bins.len())
        .process(&mut bins);
    bins.truncate(samples.len() / 2 + 1);
    bins.iter().map(Complex::norm_sqr).collect()
}

/// The four strongest frequencies of the tone part of a symbol, in ascending order. The FFT covers
/// exactly the tone part, so its bins are 25 Hz apart and every tone of both grids is on a bin.
fn loudest_four_hz(symbol: &[f32]) -> [u32; 4] {
    let energy = spectrum(&symbol[..AUDIBLE.tone_len]);
    let mut bins: Vec<u32> = (0..).take(energy.len()).collect();
    bins.sort_by(|&a, &b| energy[b as usize].total_cmp(&energy[a as usize]));
    let mut loudest = [bins[0], bins[1], bins[2], bins[3]].map(|bin| bin * 25);
    loudest.sort_unstable();
    loudest
}

fn expected_hz(index: usize, symbol: Symbol) -> [u32; 4] {
    AUDIBLE
        .frequencies(index, symbol.tones())
        .map(|hz| hz as u32)
}

#[test]
fn air_book_worked_example() {
    let bytes: Vec<u8> = WORKED_EXAMPLE.iter().flat_map(|row| row.0).collect();
    let symbols = symbols_from_bytes(&bytes);
    let samples = render(&symbols, &AUDIBLE);
    assert_eq!(symbols.len(), 32);
    assert_eq!(samples.len(), 2 * 38_400);
    for (s, (_, tones, hz)) in WORKED_EXAMPLE.into_iter().enumerate() {
        assert_eq!(symbols[s].tones(), tones, "symbol {s}");
        assert_eq!(expected_hz(s, symbols[s]), hz, "symbol {s}");
        assert_eq!(loudest_four_hz(&samples[s * 2_400..]), hz, "symbol {s}");
    }
}

#[test]
fn gray_code_table_of_the_air_book() {
    let table = [0, 1, 3, 2, 7, 6, 4, 5, 15, 14, 12, 13, 8, 9, 11, 10];
    for (nibble, tone) in (0_u8..).zip(table) {
        assert_eq!(tone_from_nibble(nibble), tone);
        assert_eq!(tone ^ (tone >> 1), nibble);
    }
}

#[test]
fn odd_number_of_bytes_is_filled_with_zero() {
    assert_eq!(symbols_from_bytes(&[]), []);
    assert_eq!(
        symbols_from_bytes(&[1, 2, 3]),
        symbols_from_bytes(&[1, 2, 3, 0])
    );
}

#[test]
fn samples_follow_the_formula() {
    // Written with the literal numbers of the Air Book, not with the profile.
    let gain = |n: usize| match n {
        0..192 => 0.5 * (1.0 - (PI * (n as f64 + 0.5) / 192.0).cos()),
        1_728..1_920 => 0.5 * (1.0 - (PI * ((1_919 - n) as f64 + 0.5) / 192.0).cos()),
        _ => 1.0,
    };
    let samples = render(&symbols_from_bytes(&[0x6E, 0x64, 0x01, 0x01]), &AUDIBLE);
    assert_eq!(samples.len(), 4_800);
    let hz = [
        [1_800.0, 2_950.0, 3_400.0, 4_350.0],
        [1_625.0, 2_475.0, 3_225.0, 4_075.0],
    ];
    for (symbol, hz) in samples.chunks(2_400).zip(hz) {
        for (n, &x) in symbol[..1_920].iter().enumerate() {
            let sum: f64 = hz
                .iter()
                .map(|f| 0.2 * (2.0 * PI * f * n as f64 / 48_000.0).sin())
                .sum();
            assert_abs_diff_eq!(f64::from(x), gain(n) * sum, epsilon = 1e-6);
        }
        assert!(symbol[1_920..].iter().all(|&x| x == 0.0));
    }
}

#[test]
fn unusual_profiles_do_not_panic() {
    let symbols = random_symbols(SPECTRUM_SEED, 2);
    for (tone_len, ramp_len) in [(0, 192), (1, 192), (300, 192), (300, 0)] {
        let profile = Profile {
            tone_len,
            ramp_len,
            ..AUDIBLE
        };
        let samples = render(&symbols, &profile);
        assert_eq!(samples.len(), 2 * (tone_len + 480));
        assert!(samples.iter().all(|x| x.abs() <= 0.8));
    }
}

#[test]
fn random_symbols_peak_at_the_expected_bins() {
    let symbols = random_symbols(SPECTRUM_SEED, 500);
    let samples = render(&symbols, &AUDIBLE);
    for (s, sound) in samples.chunks(AUDIBLE.symbol_len()).enumerate() {
        assert_eq!(loudest_four_hz(sound), expected_hz(s, symbols[s]), "{s}");
    }
}

/// The receiver does not exist yet, so an FFT stands in for it.
#[test]
fn tones_survive_noise_at_several_snrs() {
    let symbols = random_symbols(NOISE_SEED, 200);
    let samples = render(&symbols, &AUDIBLE);
    for snr_db in [20.0, 10.0, 0.0] {
        let heard = Channel::new(NOISE_SEED).then(Awgn { snr_db }).run(&samples);
        for (s, sound) in heard.chunks(AUDIBLE.symbol_len()).enumerate() {
            let expected = expected_hz(s, symbols[s]);
            assert_eq!(loudest_four_hz(sound), expected, "{s} at {snr_db} dB");
        }
    }
}

/// The share of the energy of one symbol that lies outside [`BAND_HZ`], in dB.
fn splatter_db(symbol: &[f32]) -> f64 {
    let energy = spectrum(symbol);
    let bin_hz = f64::from(AUDIBLE.sample_rate) / symbol.len() as f64;
    let outside: f64 = energy
        .iter()
        .enumerate()
        .filter(|&(bin, _)| !BAND_HZ.contains(&(bin as f64 * bin_hz)))
        .map(|(_, e)| e)
        .sum();
    10.0 * (outside / energy.iter().sum::<f64>()).log10()
}

#[test]
fn ramps_keep_the_energy_in_the_band() {
    let symbols = random_symbols(SPLATTER_SEED, 300);
    let measure = |profile: &Profile| -> Vec<f64> {
        render(&symbols, profile)
            .chunks(profile.symbol_len())
            .map(splatter_db)
            .collect()
    };
    let with_ramps = measure(&AUDIBLE);
    let without_ramps = measure(&Profile {
        ramp_len: 0,
        ..AUDIBLE
    });
    for (s, (with, without)) in with_ramps.iter().zip(&without_ramps).enumerate() {
        assert!(*with < SPLATTER_LIMIT_DB, "{s}: {with} dB with ramps");
        assert!(
            *without > SPLATTER_LIMIT_DB + 5.0,
            "{s}: {without} dB without ramps"
        );
    }
}

#[test]
fn no_combination_of_tones_exceeds_the_peak() {
    // Rendering all 65,536 symbols is slow. Instead, take the sound of each tone alone, and in every
    // sample add up the highest tone of each sub-band. No symbol can be louder than that sum.
    let mut highest = vec![0.0_f64; 2 * AUDIBLE.symbol_len()];
    for base_hz in AUDIBLE.base_hz {
        // With all sub-bands moved to this one, the four tones are the same and add up to `peak`.
        let alone = Profile {
            base_hz: [base_hz; SUB_BANDS],
            ..AUDIBLE
        };
        let sounds: Vec<_> = (0..16)
            .map(|i| {
                render(
                    &[Symbol {
                        tones: [i; SUB_BANDS],
                    }; 2],
                    &alone,
                )
            })
            .collect();
        for (n, sum) in highest.iter_mut().enumerate() {
            *sum += sounds
                .iter()
                .map(|sound| f64::from(sound[n].abs()) / SUB_BANDS as f64)
                .fold(0.0, f64::max);
        }
    }
    let highest = highest.into_iter().fold(0.0, f64::max);
    assert!(highest <= 0.8 + 1e-6, "{highest}");

    // Whole symbols, against the exact limit.
    let samples = render(&random_symbols(SPECTRUM_SEED, 1_000), &AUDIBLE);
    let loudest = samples.iter().fold(0.0_f32, |max, x| max.max(x.abs()));
    assert!((0.7..=0.8).contains(&loudest), "{loudest}");
}

proptest! {
    #![proptest_config(ProptestConfig {
        rng_seed: RngSeed::Fixed(PROPTEST_SEED),
        ..ProptestConfig::default()
    })]

    #[test]
    fn symbols_carry_the_bytes(bytes in proptest::collection::vec(any::<[u8; 2]>(), 0..=400)) {
        let symbols = symbols_from_bytes(bytes.as_flattened());
        let decoded: Vec<[u8; 2]> = symbols
            .iter()
            .map(|symbol| {
                let [a, b, c, d] = symbol.tones().map(|tone| tone ^ (tone >> 1));
                [(a << 4) | b, (c << 4) | d]
            })
            .collect();
        prop_assert_eq!(decoded, bytes);
    }
}
