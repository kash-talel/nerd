//! Any code parameters and any word: the Reed-Solomon decoder returns an error and leaves the word
//! alone, or returns a codeword within (n − k) / 2 bytes of it. It repairs every word
//! with that few errors.

#![no_main]

use libfuzzer_sys::fuzz_target;
use nerd_fec::rs::ReedSolomon;
use nerd_fuzz::Word;

fuzz_target!(|input: &[u8]| {
    let Some(Word { n, k, word }) = Word::parse(input) else {
        return;
    };
    let Ok(code) = ReedSolomon::new(n, k) else {
        return;
    };
    // As it is, which is mostly the wrong length, and then cut or filled to n bytes.
    check(&code, n, k, word);
    let mut fitted = word.to_vec();
    fitted.resize(n, 0);
    check(&code, n, k, &fitted);
    check_repair(&code, n, k, &fitted);
});

/// Takes the data from the first k bytes, and the errors from the n − k others: an index and a change
/// for each of the (n − k) / 2 bytes that can be repaired.
fn check_repair(code: &ReedSolomon, n: usize, k: usize, input: &[u8]) {
    let (data, errors) = input.split_at(k);
    let Ok(sent) = code.encode(data) else {
        panic!("k bytes of data were rejected");
    };
    let mut word = sent.clone();
    for &[index, change] in errors.as_chunks::<2>().0 {
        word[usize::from(index) % n] ^= change;
    }
    assert!(code.decode(&mut word).is_ok());
    assert_eq!(word, sent);
}

fn check(code: &ReedSolomon, n: usize, k: usize, received: &[u8]) {
    let mut word = received.to_vec();
    match code.decode(&mut word) {
        Ok(corrected) => {
            assert_eq!(word.len(), n);
            assert_eq!(code.encode(&word[..k]).as_ref(), Ok(&word));
            let changed = word.iter().zip(received).filter(|(a, b)| a != b).count();
            assert_eq!(corrected.errors, changed);
            assert_eq!(corrected.erasures, 0);
            assert!(2 * changed <= n - k);
        }
        Err(_) => assert_eq!(word, received),
    }
}
