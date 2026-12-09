use std::{path::Path, time::Instant};

use wordle::*;

fn median_secs(runs: usize, mut f: impl FnMut()) -> f64 {
    let mut times: Vec<f64> = (0..runs)
        .map(|_| {
            let now = Instant::now();
            f();
            now.elapsed().as_secs_f64()
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times[runs / 2]
}

fn solve(all: &[Word], candidates: &[Word], guess: Word, depth: usize, dist: &mut Vec<u64>) {
    let mut buckets = vec![Vec::new(); NUM_PATTERNS];
    for &t in candidates {
        buckets[compute_pattern(guess, t) as usize].push(t);
    }
    for (code, bucket) in buckets.iter().enumerate() {
        let solved_at = match bucket.len() {
            0 => continue,
            _ if code as u8 == ALL_CORRECT => depth,
            1 => depth + 1,
            _ => {
                solve(all, bucket, compute_best_word(all, bucket), depth + 1, dist);
                continue;
            }
        };
        if dist.len() <= solved_at {
            dist.resize(solved_at + 1, 0);
        }
        dist[solved_at] += bucket.len() as u64;
    }
}

fn main() {
    let words = load(Path::new("words.json"));
    let lares = str_to_word("lares");

    let starter = median_secs(5, || {
        assert_eq!(compute_best_word(&words, &words), lares);
    });
    println!(
        "starter over all {} words: {:.1} ms (median of 5)",
        words.len(),
        starter * 1e3
    );

    let mut buckets = vec![Vec::new(); NUM_PATTERNS];
    for &t in &words {
        buckets[compute_pattern(lares, t) as usize].push(t);
    }
    let buckets: Vec<Vec<Word>> = buckets.into_iter().filter(|b| b.len() > 1).collect();
    let second = median_secs(5, || {
        for b in &buckets {
            compute_best_word(&words, b);
        }
    });
    println!(
        "second guess for all {} 'lares' patterns: {:.1} ms (median of 5)",
        buckets.len(),
        second * 1e3
    );

    let now = Instant::now();
    let mut dist = Vec::new();
    solve(&words, &words, lares, 1, &mut dist);
    let games: u64 = dist.iter().sum();
    let total: u64 = dist.iter().enumerate().map(|(d, &c)| d as u64 * c).sum();
    println!(
        "solved all {games} answers: mean {:.4} guesses, >6 guesses {}, distribution {:?} in {:.2}s",
        total as f64 / games as f64,
        dist.iter().skip(7).sum::<u64>(),
        &dist[1..],
        now.elapsed().as_secs_f64()
    );
}
