//! Typed pairing codes (P3 Phase 2, docs/14 D7 "Typed (no camera)").
//!
//! The host shows two independent values: a 6-digit routing code
//! (server-visible, single-use) and a word phrase that is the SPAKE2
//! password. Routing and secrecy stay separate: the signaling server
//! never sees the phrase.
//!
//! Wordlists (word column only, one lowercase word per line, embedded
//! via `include_str!`):
//! - Large: EFF long wordlist (7776 words),
//!   <https://www.eff.org/files/2016/07/18/eff_large_wordlist.txt>
//! - Short: EFF short wordlist #1 (1296 words), the short-words list
//!   linked from <https://www.eff.org/dice> at
//!   <https://www.eff.org/files/2016/09/08/eff_short_wordlist_1.txt>
//!   (the originally-prescribed `.../2016/07/18/eff_short_wordlist.txt`
//!   URL returns 404 from EFF today).

use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

static EFF_LARGE: &str = include_str!("wordlist_data/eff_large.txt");
static EFF_SHORT: &str = include_str!("wordlist_data/eff_short.txt");

/// A typed pairing issuance: `digits` is the room routing code,
/// `phrase` is the SPAKE2 password phrase (normalized form).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TypedPairing {
    pub digits: String,
    pub phrase: String,
}

fn large_words() -> &'static Vec<&'static str> {
    static WORDS: OnceLock<Vec<&'static str>> = OnceLock::new();
    WORDS.get_or_init(|| {
        EFF_LARGE
            .lines()
            .map(str::trim)
            .filter(|w| !w.is_empty())
            .collect()
    })
}

fn short_words() -> &'static Vec<&'static str> {
    static WORDS: OnceLock<Vec<&'static str>> = OnceLock::new();
    WORDS.get_or_init(|| {
        EFF_SHORT
            .lines()
            .map(str::trim)
            .filter(|w| !w.is_empty())
            .collect()
    })
}

/// Uniform random value in `0..n` via getrandom rejection sampling
/// (no modulo bias). Panics if the OS RNG fails.
fn random_below(n: u32) -> u32 {
    debug_assert!(n > 0);
    // Largest multiple of n that fits in u32 range; values >= limit
    // would skew low residues, so they are rejected and redrawn.
    let limit = (1u64 << 32) - ((1u64 << 32) % u64::from(n));
    loop {
        let mut bytes = [0u8; 4];
        getrandom::fill(&mut bytes).expect("OS RNG failed while generating typed pairing");
        let value = u64::from(u32::from_le_bytes(bytes));
        if value < limit {
            return (value % u64::from(n)) as u32;
        }
    }
}

fn sample_phrase(words: &[&'static str], count: usize) -> String {
    let n = words.len() as u32;
    let mut phrase = String::new();
    for i in 0..count {
        if i > 0 {
            phrase.push('-');
        }
        phrase.push_str(words[random_below(n) as usize]);
    }
    phrase
}

/// Generate a fresh typed pairing: a uniform zero-padded 6-digit
/// routing code and a phrase of 6 words sampled (with replacement)
/// from the EFF short list, joined with '-'.
pub fn generate_typed_pairing() -> TypedPairing {
    let digits = format!("{:06}", random_below(1_000_000));
    let phrase = sample_phrase(short_words(), 6);
    TypedPairing { digits, phrase }
}

/// Generate a phrase of 5 words from the EFF large list, joined with
/// '-' (for phone/desktop typed entry; shells expose the typed
/// short pairing by default).
pub fn generate_phrase_long() -> String {
    sample_phrase(large_words(), 5)
}

/// Normalize a user-typed phrase: lowercase, split on whitespace,
/// '-', '_' or ',', drop empty tokens, join with '-'. The result is
/// the SPAKE2 password byte string (see [`typed_secret_hex`]).
pub fn normalize_phrase(s: &str) -> String {
    s.to_lowercase()
        .split(|c: char| c.is_whitespace() || c == '-' || c == '_' || c == ',')
        .filter(|token| !token.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

fn hex_lowercase(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Lowercase hex of the digit string's bytes. Shells/FFI use this so
/// typed room routing matches `serve_wan_once`, where the room id
/// bytes are `digits.as_bytes()` and the signaling room key is
/// `room_id_hex(room_id_bytes)`.
pub fn typed_room_hex(digits: &str) -> String {
    hex_lowercase(digits.as_bytes())
}

/// Lowercase hex of the normalized phrase's bytes (the SPAKE2
/// password for the typed flow).
pub fn typed_secret_hex(phrase: &str) -> String {
    hex_lowercase(normalize_phrase(phrase).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wordlist_counts_and_shape() {
        let large = large_words();
        let short = short_words();
        assert_eq!(large.len(), 7776);
        assert_eq!(short.len(), 1296);
        for words in [large, short] {
            assert!(words.iter().all(|w| !w.is_empty()));
            assert!(words.iter().all(|w| *w == &w.to_ascii_lowercase()));
            // Lists are duplicate-free.
            let mut sorted: Vec<_> = words.iter().copied().collect();
            sorted.sort_unstable();
            sorted.dedup();
            assert_eq!(sorted.len(), words.len());
        }
        assert_eq!(large[0], "abacus");
        assert_eq!(short[0], "acid");
    }

    #[test]
    fn generated_digits_format() {
        for _ in 0..32 {
            let pairing = generate_typed_pairing();
            assert_eq!(pairing.digits.len(), 6);
            assert!(pairing.digits.bytes().all(|b| b.is_ascii_digit()));
        }
    }

    /// True if `phrase` segments into exactly `count` words from
    /// `words` joined by '-'. Backtracking (not a plain split) because
    /// a few list entries contain '-' themselves (e.g. "yo-yo").
    fn segments_into(phrase: &str, words: &[&str], count: usize) -> bool {
        fn go(rest: &str, words: &[&str], remaining: usize) -> bool {
            if remaining == 0 {
                return rest.is_empty();
            }
            for word in words {
                let Some(after) = rest.strip_prefix(word) else {
                    continue;
                };
                if after.is_empty() {
                    if remaining == 1 {
                        return true;
                    }
                } else if remaining > 1 {
                    if let Some(next) = after.strip_prefix('-') {
                        if go(next, words, remaining - 1) {
                            return true;
                        }
                    }
                }
            }
            false
        }
        go(phrase, words, count)
    }

    #[test]
    fn generated_phrase_words_in_short_list() {
        let short = short_words();
        for _ in 0..32 {
            let pairing = generate_typed_pairing();
            assert!(
                segments_into(&pairing.phrase, short, 6),
                "phrase is not 6 EFF short words: {}",
                pairing.phrase
            );
        }
    }

    #[test]
    fn generated_long_phrase_words_in_large_list() {
        let large = large_words();
        for _ in 0..32 {
            let phrase = generate_phrase_long();
            assert!(
                segments_into(&phrase, large, 5),
                "phrase is not 5 EFF large words: {phrase}"
            );
        }
    }

    #[test]
    fn normalize_equivalence() {
        let expected = "acid-acorn-acre";
        for variant in [
            "acid-acorn-acre",
            "Acid Acorn Acre",
            "ACID-ACORN-ACRE",
            "acid_acorn_acre",
            "acid, acorn, acre",
            "  acid   acorn-acre  ",
            "acid,,acorn__acre",
        ] {
            assert_eq!(normalize_phrase(variant), expected, "variant: {variant:?}");
        }
        assert_eq!(normalize_phrase(""), "");
        assert_eq!(normalize_phrase(" -_, "), "");
        // Two engines typing the same phrase differently derive the
        // same PAKE password bytes.
        let a = normalize_phrase("Acid ACORN-acre");
        let b = normalize_phrase("acid acorn acre");
        assert_eq!(a.as_bytes(), b.as_bytes());
        assert_eq!(
            typed_secret_hex("Acid ACORN-acre"),
            typed_secret_hex("acid acorn acre")
        );
    }

    #[test]
    fn typed_hex_known_vectors() {
        // '0'=0x30 '4'=0x34 '2'=0x32 '0'=0x30 '7'=0x37
        assert_eq!(typed_room_hex("004207"), "303034323037");
        assert_eq!(typed_room_hex(""), "");
        // Matches the engine's room hex for the same raw bytes.
        assert_eq!(
            typed_room_hex("123456"),
            crate::transfer::room_id_hex(b"123456")
        );
        // normalize("acid acorn") = "acid-acorn":
        // a61 c63 i69 d64 -2d a61 c63 o6f r72 n6e
        assert_eq!(typed_secret_hex("acid acorn"), "616369642d61636f726e");
        assert_eq!(typed_secret_hex("ACID-ACORN"), "616369642d61636f726e");
    }
}
