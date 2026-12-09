use rayon::prelude::*;
use std::{
    array,
    fs::read_to_string,
    path::Path,
    sync::atomic::{AtomicU64, Ordering::Relaxed},
};

pub const NUM_LETTERS: usize = 5;
pub const NUM_PATTERNS: usize = 243;
pub const ALL_CORRECT: u8 = 242;

const PLACE: [u8; NUM_LETTERS] = [1, 3, 9, 27, 81];
const LANES: usize = 32;
const PAD: u8 = 26;

pub type Word = [u8; NUM_LETTERS];
pub type Pattern = [Tile; NUM_LETTERS];

#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum Tile {
    Correct,
    Misplaced,
    Wrong,
}

impl Tile {
    fn digit(self) -> u8 {
        match self {
            Tile::Wrong => 0,
            Tile::Misplaced => 1,
            Tile::Correct => 2,
        }
    }
}

pub fn pat_to_str(pat: Pattern) -> String {
    pat.iter()
        .map(|t| match t {
            Tile::Correct => 'c',
            Tile::Misplaced => 'm',
            Tile::Wrong => 'x',
        })
        .collect()
}

pub fn pat_to_int(pat: Pattern) -> u8 {
    pat.iter().zip(PLACE).map(|(t, p)| t.digit() * p).sum()
}

pub fn int_to_pat(int: u8) -> Pattern {
    array::from_fn(|i| match int / PLACE[i] % 3 {
        0 => Tile::Wrong,
        1 => Tile::Misplaced,
        _ => Tile::Correct,
    })
}

pub fn str_to_pat(s: &str) -> Pattern {
    let mut pat = [Tile::Wrong; NUM_LETTERS];
    for (i, p) in s.chars().enumerate() {
        pat[i] = match p {
            'c' => Tile::Correct,
            'm' => Tile::Misplaced,
            'x' => Tile::Wrong,
            _ => panic!("Bad pattern string, must only consist of 'c', 'm' and 'x'"),
        }
    }
    pat
}

pub fn word_to_str(word: Word) -> String {
    word.iter().map(|&p| (p + b'a') as char).collect()
}

pub fn str_to_word(s: &str) -> Word {
    let bytes = s.as_bytes();
    assert_eq!(
        bytes.len(),
        NUM_LETTERS,
        "words must have {NUM_LETTERS} letters"
    );
    array::from_fn(|i| bytes[i] - b'a')
}

pub fn load(path: &Path) -> Vec<Word> {
    let s = read_to_string(path).unwrap();
    let words: Vec<String> = serde_json::from_str(&s).unwrap();
    words.iter().map(|w| str_to_word(w)).collect()
}

/// Pattern code (base 3, position `i` weighted by `3^i`) shown for `guess` when the answer is `target`.
pub fn compute_pattern(guess: Word, target: Word) -> u8 {
    let mut unmatched = [0u8; 26];
    let mut digits = [0u8; NUM_LETTERS];
    for i in 0..NUM_LETTERS {
        if guess[i] == target[i] {
            digits[i] = 2;
        } else {
            unmatched[target[i] as usize] += 1;
        }
    }
    for (d, &g) in digits.iter_mut().zip(&guess) {
        let left = &mut unmatched[g as usize];
        if *d == 0 && *left > 0 {
            *left -= 1;
            *d = 1;
        }
    }
    digits.iter().zip(PLACE).map(|(d, p)| d * p).sum()
}

pub fn words_consistent(words: &[Word], guess: Word, code: u8) -> Vec<Word> {
    words
        .iter()
        .copied()
        .filter(|&w| compute_pattern(guess, w) == code)
        .collect()
}

/// Candidates stored letter-by-letter and padded to whole blocks, so `fill_block` vectorises
/// across targets with no scalar tail.
struct Columns {
    len: usize,
    letters: [Vec<u8>; NUM_LETTERS],
}

impl Columns {
    fn new(words: &[Word]) -> Self {
        let padded = words.len().div_ceil(LANES) * LANES;
        let letters = array::from_fn(|i| {
            let mut col: Vec<u8> = words.iter().map(|w| w[i]).collect();
            col.resize(padded, PAD);
            col
        });
        Columns {
            len: words.len(),
            letters,
        }
    }

    fn num_blocks(&self) -> usize {
        self.len.div_ceil(LANES)
    }

    fn block(&self, b: usize) -> [&[u8; LANES]; NUM_LETTERS] {
        array::from_fn(|i| {
            self.letters[i][b * LANES..(b + 1) * LANES]
                .try_into()
                .unwrap()
        })
    }
}

/// Branch-free `compute_pattern` for one guess against a block of targets. Position `i` is
/// misplaced when the target has more unmatched copies of `guess[i]` than there are unmatched
/// copies earlier in the guess, which is the same left-to-right rule `compute_pattern` applies.
/// `REPEATS` is false when `guess` has no repeated letter, which lets that count be skipped.
fn fill_block<const REPEATS: bool>(
    guess: Word,
    targets: [&[u8; LANES]; NUM_LETTERS],
) -> [u8; LANES] {
    let same_earlier: [[bool; NUM_LETTERS]; NUM_LETTERS] =
        array::from_fn(|i| array::from_fn(|k| k < i && guess[k] == guess[i]));
    let mut out = [0u8; LANES];
    for (x, code) in out.iter_mut().enumerate() {
        let letters: [u8; NUM_LETTERS] = array::from_fn(|j| targets[j][x]);
        let green: [bool; NUM_LETTERS] = array::from_fn(|i| letters[i] == guess[i]);
        let mut c = 0u8;
        for i in 0..NUM_LETTERS {
            let mut available = 0u8;
            let mut used = 0u8;
            for j in 0..NUM_LETTERS {
                available += (letters[j] == guess[i] && !green[j]) as u8;
                if REPEATS {
                    used += (same_earlier[i][j] && !green[j]) as u8;
                }
            }
            let yellow = !green[i] && available > used;
            c += PLACE[i] * (2 * green[i] as u8 + yellow as u8);
        }
        *code = c;
    }
    out
}

struct Score {
    /// Sum of squared pattern bucket sizes, i.e. expected remaining candidates times their count.
    sum_sq: u64,
    is_candidate: bool,
}

/// Scores `guess`, giving up with `None` once the partial sum of squares (which only grows)
/// exceeds `bound`.
fn score_guess(guess: Word, candidates: &Columns, bound: u64) -> Option<Score> {
    let mut hist = [0u32; NUM_PATTERNS];
    let mut sum_sq = 0u64;
    let repeats = (1..NUM_LETTERS).any(|i| guess[..i].contains(&guess[i]));
    for b in 0..candidates.num_blocks() {
        let codes = if repeats {
            fill_block::<true>(guess, candidates.block(b))
        } else {
            fill_block::<false>(guess, candidates.block(b))
        };
        let live = (candidates.len - b * LANES).min(LANES);
        for &c in &codes[..live] {
            let bucket = &mut hist[c as usize];
            sum_sq += 2 * *bucket as u64 + 1;
            *bucket += 1;
        }
        if sum_sq > bound {
            return None;
        }
    }
    Some(Score {
        sum_sq,
        is_candidate: hist[ALL_CORRECT as usize] > 0,
    })
}

/// Picks the guess minimising the expected number of remaining candidates (sum of squared
/// pattern bucket sizes), preferring guesses that could themselves be the answer, then list order.
/// With two or fewer candidates, guessing one of them is optimal. `candidates` must not be empty.
pub fn compute_best_word(guesses: &[Word], candidates: &[Word]) -> Word {
    if candidates.len() <= 2 {
        return candidates[0];
    }
    let columns = Columns::new(candidates);
    let bound = AtomicU64::new(u64::MAX);
    let (_, _, best) = guesses
        .par_iter()
        .enumerate()
        .filter_map(|(i, &guess)| {
            let current = bound.load(Relaxed);
            let score = score_guess(guess, &columns, current)?;
            if score.sum_sq < current {
                bound.fetch_min(score.sum_sq, Relaxed);
            }
            Some((score.sum_sq, !score.is_candidate, i))
        })
        .min()
        .expect("no guesses to choose from");
    guesses[best]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_pattern() {
        let test_cases = [
            (
                "there",
                vec![("hello", "mmxxx"), ("river", "mxxmx"), ("thero", "ccccx")],
            ),
            (
                "colon",
                vec![("coals", "ccxmx"), ("pools", "xcmmx"), ("spool", "xxmcm")],
            ),
            ("awake", vec![("piece", "xxxxc"), ("evade", "xxcxc")]),
            ("evade", vec![("awake", "xxcxc")]),
            ("totem", vec![("maxim", "xxxxc")]),
        ];
        for (target, cases) in test_cases {
            for (guess, pat) in cases {
                let code = compute_pattern(str_to_word(guess), str_to_word(target));
                assert_eq!(
                    pat_to_str(int_to_pat(code)),
                    pat,
                    "guess {guess} target {target}"
                );
            }
        }
    }

    #[test]
    fn test_words_consistent() {
        let test_cases = [
            (
                "colon",
                "xcmmx",
                vec![
                    ("pools", true),
                    ("troop", false),
                    ("pooom", false),
                    ("spool", false),
                ],
            ),
            (
                "regex",
                "ccccx",
                vec![("regen", true), ("regex", false), ("rogex", false)],
            ),
            ("piece", "xmxxx", vec![("naval", false), ("sissy", false)]),
            ("totem", "mxxxx", vec![("maxim", false)]),
        ];
        for (target, pat, cases) in test_cases {
            let code = pat_to_int(str_to_pat(pat));
            for (guess, expected) in cases {
                let kept = words_consistent(&[str_to_word(target)], str_to_word(guess), code);
                assert_eq!(
                    !kept.is_empty(),
                    expected,
                    "guess {guess} pattern {pat} word {target}"
                );
            }
        }
    }

    #[test]
    fn test_pattern_round_trip() {
        for code in 0..NUM_PATTERNS as u8 {
            assert_eq!(pat_to_int(int_to_pat(code)), code);
        }
        assert_eq!(pat_to_int(str_to_pat("ccccc")), ALL_CORRECT);
    }

    #[test]
    fn test_fill_block_matches_compute_pattern() {
        let words = load(Path::new("words.json"));
        let sample = &words[..1000];
        let columns = Columns::new(sample);
        for &guess in words
            .iter()
            .step_by(37)
            .chain(&[str_to_word("eerie"), str_to_word("mamma")])
        {
            for b in 0..columns.num_blocks() {
                let mut variants = vec![fill_block::<true>(guess, columns.block(b))];
                if (1..NUM_LETTERS).all(|i| !guess[..i].contains(&guess[i])) {
                    variants.push(fill_block::<false>(guess, columns.block(b)));
                }
                for codes in variants {
                    for (&target, &code) in sample[b * LANES..].iter().zip(&codes) {
                        assert_eq!(code, compute_pattern(guess, target));
                    }
                }
            }
        }
    }

    #[test]
    fn test_pruned_search_matches_exhaustive() {
        let words = load(Path::new("words.json"));
        let lares = str_to_word("lares");
        let mut buckets = vec![Vec::new(); NUM_PATTERNS];
        for &t in &words {
            buckets[compute_pattern(lares, t) as usize].push(t);
        }
        for bucket in buckets.iter().filter(|b| b.len() > 2).step_by(15) {
            let columns = Columns::new(bucket);
            let (_, _, best) = words
                .iter()
                .enumerate()
                .map(|(i, &g)| {
                    let s = score_guess(g, &columns, u64::MAX).unwrap();
                    (s.sum_sq, !s.is_candidate, i)
                })
                .min()
                .unwrap();
            assert_eq!(compute_best_word(&words, bucket), words[best]);
        }
    }
}
