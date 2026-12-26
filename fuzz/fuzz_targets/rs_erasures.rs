//! Any erasure list: the decoder rejects a bad one, and otherwise returns a codeword with
//! 2·errors + marks ≤ n − k, or an error that leaves the word alone.

#![no_main]

use libfuzzer_sys::fuzz_target;
use nerd_fec::rs::ReedSolomon;
use nerd_fuzz::Marked;

fuzz_target!(|input: &[u8]| {
    let Some(Marked {
        n,
        k,
        erasures,
        word,
    }) = Marked::parse(input)
    else {
        return;
    };
    let Ok(code) = ReedSolomon::new(n, k) else {
        return;
    };

    // First the list as it is: indices out of range, twice, or too many, and any word length.
    let raw: Vec<usize> = erasures.iter().map(|&i| usize::from(i)).collect();
    check(&code, n, k, word, &raw);

    // Then a list that is always valid, so that the repair itself is reached.
    let mut fitted = word.to_vec();
    fitted.resize(n, 0);
    let mut marks = Vec::new();
    for index in raw.iter().map(|index| index % n) {
        if marks.len() < n - k && !marks.contains(&index) {
            marks.push(index);
        }
    }
    check(&code, n, k, &fitted, &marks);
});

fn check(code: &ReedSolomon, n: usize, k: usize, received: &[u8], erasures: &[usize]) {
    let mut word = received.to_vec();
    match code.decode_with_erasures(&mut word, erasures) {
        Ok(corrected) => {
            assert_eq!(word.len(), n);
            assert_eq!(code.encode(&word[..k]).as_ref(), Ok(&word));
            let (mut errors, mut filled) = (0, 0);
            for (index, (a, b)) in word.iter().zip(received).enumerate() {
                if a != b {
                    if erasures.contains(&index) {
                        filled += 1;
                    } else {
                        errors += 1;
                    }
                }
            }
            assert_eq!((corrected.errors, corrected.erasures), (errors, filled));
            assert!(2 * errors + erasures.len() <= n - k);
        }
        Err(_) => assert_eq!(word, received),
    }
}
