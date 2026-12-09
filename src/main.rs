use std::{io::stdin, path::PathBuf, time::Instant};

use structopt::StructOpt;
use wordle::*;

#[derive(Debug, StructOpt)]
#[structopt(name = "wordle", about = "Wordle solver")]
struct Opt {
    #[structopt(long, help = "Compute the starter word, otherwise use 'lares'")]
    compute_starter: bool,

    #[structopt(
        parse(from_os_str),
        default_value = "words.json",
        help = "The json file to look for all words"
    )]
    words: PathBuf,
}

fn main() {
    let opt = Opt::from_args();
    let words = load(&opt.words);
    play(&words, opt.compute_starter);
}

fn play(all_words: &[Word], compute_starter: bool) {
    let mut possible_words = all_words.to_vec();
    let mut current_word = if compute_starter {
        let now = Instant::now();
        let best_starter = compute_best_word(all_words, &possible_words);
        println!(
            "Best starter computed to be: {} in {:.3}s",
            word_to_str(best_starter),
            now.elapsed().as_secs_f32()
        );
        best_starter
    } else {
        str_to_word("lares")
    };
    println!(
        "Welcome to the wordle solver. A pattern input must be
    'm' for yellow, 'c' for green, and 'x' for black.
    eg. mxxxc , xmxxx
    "
    );
    loop {
        println!("Guess {} and enter pattern", word_to_str(current_word));
        let mut line = String::new();
        if stdin().read_line(&mut line).unwrap() == 0 {
            break;
        }
        let now = Instant::now();
        let code = pat_to_int(str_to_pat(line.trim()));
        let n_pos_pr = possible_words.len();
        possible_words = words_consistent(&possible_words, current_word, code);
        let n_pos = possible_words.len();
        println!(
            "{} -> {} word reduction in {}us",
            n_pos_pr,
            n_pos,
            now.elapsed().as_micros()
        );
        if n_pos < 10 {
            for w in &possible_words {
                println!("{}", word_to_str(*w));
            }
        }
        match n_pos {
            0 => {
                println!("No words match those patterns");
                break;
            }
            1 => {
                println!("Word is {}", word_to_str(possible_words[0]));
                break;
            }
            _ => current_word = compute_best_word(all_words, &possible_words),
        }
    }
}
