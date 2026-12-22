//! Randomized tests for the parsers and the round trips between formats.
//!
//! A tiny xorshift generator drives them, so there's no extra dependency and
//! every run is repeatable. Each test uses a fixed seed by default. To try
//! more inputs, set `PAIRLOG_FUZZ_SEED` and `PAIRLOG_FUZZ_CASES`:
//!
//! ```text
//! PAIRLOG_FUZZ_SEED=12345 PAIRLOG_FUZZ_CASES=200000 cargo test prop_
//! ```
//!
//! A failure prints the seed and the case number, so it can be replayed.

use super::*;
use crate::dates::{civil_from_days, days_from_civil};

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        // Xorshift gets stuck on zero, so nudge it off.
        Self(seed ^ 0x9E37_79B9_7F4A_7C15)
    }

    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, limit: u64) -> u64 {
        self.next() % limit
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len() as u64) as usize]
    }

    /// A string built from pieces that tend to break parsers.
    fn nasty_text(&mut self, max_pieces: u64) -> String {
        const PIECES: &[&str] = &[
            "a", "Z", "7", " ", "\t", "\n", "\r", "\r\n", ",", "\"", "\"\"", "'", "=", "+", "-",
            "@", "2026", "-12-", "31", "00", "é", "ß", "😀", "日本", "\u{feff}", "\u{0}", "#",
        ];
        let count = self.below(max_pieces + 1);
        (0..count).map(|_| *self.pick(PIECES)).collect()
    }

    /// Text that `Session::new` accepts as a name or summary: no tabs or
    /// newlines, and no leading or trailing spaces.
    fn field_text(&mut self, max_chars: u64) -> String {
        const CHARS: &[char] = &[
            'a', 'q', 'Z', '0', '9', ' ', ',', '"', '\'', '=', '+', '-', '@', '#', '|', '\\', 'é',
            'ß', '😀', '日',
        ];
        loop {
            let count = 1 + self.below(max_chars);
            let text: String = (0..count).map(|_| *self.pick(CHARS)).collect();
            let text = text.trim().to_string();
            if !text.is_empty() {
                return text;
            }
        }
    }

    fn valid_date(&mut self) -> String {
        let days = days_from_civil(1990, 1, 1) + self.below(20_000) as i64;
        let (year, month, day) = civil_from_days(days);
        format!("{year:04}-{month:02}-{day:02}")
    }

    fn tags(&mut self) -> String {
        const TAGS: &[&str] = &["bugfix", "ui", "pairlog-ui", "rust_2021", "a", "x9"];
        let count = self.below(MAX_TAGS as u64 + 1);
        (0..count)
            .map(|_| *self.pick(TAGS))
            .collect::<Vec<_>>()
            .join(",")
    }

    fn session(&mut self) -> Session {
        loop {
            let driver = self.field_text(12);
            let navigator = self.field_text(12);
            let minutes = 1 + self.below(1_440) as u32;
            let summary = self.field_text(40);
            let date = self.valid_date();
            if let Ok(session) = Session::new(&date, &driver, &navigator, minutes, &summary) {
                return session
                    .with_tags(&self.tags())
                    .expect("generated tags are valid");
            }
        }
    }
}

fn seed() -> u64 {
    std::env::var("PAIRLOG_FUZZ_SEED")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(0x5EED_0F9A_1C00)
}

fn cases(default: u64) -> u64 {
    std::env::var("PAIRLOG_FUZZ_CASES")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(default)
}

#[test]
fn prop_tsv_parser_never_panics() {
    let seed = seed();
    let mut rng = Rng::new(seed);
    for case in 0..cases(5_000) {
        let line = rng.nasty_text(30);
        let outcome = std::panic::catch_unwind(|| Session::from_tsv(&line));
        assert!(
            outcome.is_ok(),
            "from_tsv panicked (seed {seed}, case {case}) on {line:?}"
        );
    }
}

#[test]
fn prop_csv_parser_never_panics() {
    let seed = seed();
    let mut rng = Rng::new(seed);
    for case in 0..cases(3_000) {
        let mut text = String::from("date,driver,navigator,minutes,summary,tags\n");
        text.push_str(&rng.nasty_text(60));
        let outcome = std::panic::catch_unwind(|| parse_sessions_csv(&text));
        assert!(
            outcome.is_ok(),
            "parse_sessions_csv panicked (seed {seed}, case {case}) on {text:?}"
        );
    }
}

#[test]
fn prop_tsv_round_trip_keeps_every_field() {
    let seed = seed();
    let mut rng = Rng::new(seed);
    for case in 0..cases(3_000) {
        let session = rng.session();
        let back = Session::from_tsv(&session.to_tsv());
        assert_eq!(
            back.as_ref(),
            Ok(&session),
            "TSV round trip changed a session (seed {seed}, case {case})"
        );
    }
}

#[test]
fn prop_csv_round_trip_keeps_every_field() {
    let seed = seed();
    let mut rng = Rng::new(seed);
    for case in 0..cases(1_000) {
        let count = 1 + rng.below(5) as usize;
        let sessions: Vec<Session> = (0..count).map(|_| rng.session()).collect();
        let back = parse_sessions_csv(&render_csv(&sessions));
        assert_eq!(
            back.as_ref(),
            Ok(&sessions),
            "CSV round trip changed sessions (seed {seed}, case {case})"
        );
    }
}

#[test]
fn prop_validate_date_matches_chrono() {
    let seed = seed();
    let mut rng = Rng::new(seed);
    for case in 0..cases(20_000) {
        let date = format!(
            "{:04}-{:02}-{:02}",
            rng.below(10_000),
            rng.below(14),
            rng.below(33)
        );
        let ours = validate_date(&date).is_ok();
        let chrono_says = chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d").is_ok()
            && !date.starts_with("0000");
        assert_eq!(
            ours, chrono_says,
            "validate_date disagrees with chrono on {date} (seed {seed}, case {case})"
        );
    }
}

#[test]
fn prop_day_numbers_round_trip() {
    let seed = seed();
    let mut rng = Rng::new(seed);
    for case in 0..cases(20_000) {
        let days = rng.below(800_000) as i64 - 400_000;
        let (year, month, day) = civil_from_days(days);
        assert_eq!(
            days_from_civil(year, month, day),
            days,
            "day {days} came back different (seed {seed}, case {case})"
        );
    }
}

#[test]
fn prop_every_formatted_length_parses_back() {
    // Exhaustive rather than random: there are only 1,440 valid lengths.
    for minutes in 1..=1_440 {
        let shown = format_duration(minutes);
        assert_eq!(parse_duration(&shown), Ok(minutes), "{shown}");
        assert_eq!(parse_duration(&minutes.to_string()), Ok(minutes));
    }
}
