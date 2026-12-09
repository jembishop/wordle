# Wordle Solver 

A wordle solver written in Rust, designed to be
high performance. It uses the official wordle list, 
but I deliberately mixed together the allowed words
and the possible words together as this is more in 
the spirit of the game. 

Each guess is picked to minimise the expected number
of words left afterwards, preferring words that could
still be the answer. It does not weight words by
likelihood.

It doesn't handle hard mode.

`cargo run --release --example bench` times the starter
search and the second guesses, and plays every word in
the list to report the guess distribution.

![](https://github.com/jembishop/wordle/blob/main/screenshot.png)
