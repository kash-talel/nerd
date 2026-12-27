//! Any erasure list: the decoder rejects a bad one, and otherwise returns a codeword with
//! 2·errors + marks ≤ n − k, or an error that leaves the word alone. It repairs every word within that
//! limit.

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
    check_repair(&code, n, k, &fitted, &marks);
});

/// Takes the data from the first k bytes, and the damage from the n − k others: a change for each
/// marked byte, then an index and a change for each error that can still be repaired.
fn check_repair(code: &ReedSolomon, n: usize, k: usize, input: &[u8], marks: &[usize]) {
    let (data, damage) = input.split_at(k);
    let Ok(sent) = code.encode(data) else {
        panic!("k bytes of data were rejected");
    };
    let mut word = sent.clone();
    let (filled, errors) = damage.split_at(marks.len());
    for (&index, change) in marks.iter().zip(filled) {
        word[index] ^= change;
    }
    for &[index, change] in errors.as_chunks::<2>().0 {
        word[usize::from(index) % n] ^= change;
    }
    assert!(code.decode_with_erasures(&mut word, marks).is_ok());
    assert_eq!(word, sent);
}

fn check(code: &ReedSolomon, n: usize, k: usize, received: &[u8], erasures: &[usize]) {
    let mut word = received.to_vec();
    match code.decode_with_erasures(&mut word, erasures) {
        Ok(corrected) => {
            assert_eq!(word.len(), n);
            for (i, index) in erasures.iter().enumerate() {
                assert!(*index < n, "a mark out of range was accepted");
                assert!(!erasures[..i].contains(index), "a double mark was accepted");
            }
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
