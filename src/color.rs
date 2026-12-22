//! Color for the CLI, only where it helps and only where it's welcome.
//!
//! Color is on when the stream is a terminal, unless `NO_COLOR` is set
//! (<https://no-color.org>) or `TERM=dumb`. `CLICOLOR_FORCE=1` turns it on
//! even when output is piped. On Windows it's only on by itself in terminals
//! known to show it (Windows Terminal, VS Code), since the old console prints
//! the codes as junk.

use std::io::IsTerminal;

const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";
const RED: &str = "\x1b[1;31m";
const YELLOW: &str = "\x1b[33m";

/// Whether to color what goes to stdout.
pub fn stdout_enabled() -> bool {
    decide(std::io::stdout().is_terminal(), &|name| {
        std::env::var(name).ok()
    })
}

/// Whether to color what goes to stderr.
pub fn stderr_enabled() -> bool {
    decide(std::io::stderr().is_terminal(), &|name| {
        std::env::var(name).ok()
    })
}

fn decide(is_terminal: bool, env: &dyn Fn(&str) -> Option<String>) -> bool {
    let set = |name: &str| env(name).is_some_and(|value| !value.is_empty());
    if set("CLICOLOR_FORCE") && env("CLICOLOR_FORCE").as_deref() != Some("0") {
        return true;
    }
    if set("NO_COLOR") || env("TERM").as_deref() == Some("dumb") || !is_terminal {
        return false;
    }
    if cfg!(windows) {
        return set("WT_SESSION") || env("TERM_PROGRAM").as_deref() == Some("vscode");
    }
    true
}

fn paint(text: &str, code: &str, on: bool) -> String {
    if on && !text.is_empty() {
        format!("{code}{text}{RESET}")
    } else {
        text.to_string()
    }
}

pub fn error_label(on: bool) -> String {
    paint("error:", RED, on)
}

pub fn warning_label(on: bool) -> String {
    paint("warning:", YELLOW, on)
}

/// `list`: bold header row.
pub fn list(text: &str, on: bool) -> String {
    match text.split_once('\n') {
        Some((header, rest)) if text.starts_with('#') => {
            format!("{}\n{rest}", paint(header, BOLD, on))
        }
        _ => text.to_string(),
    }
}

/// `stats`: bold section titles (an unindented line followed by indented
/// ones) and the first line, the overall summary.
pub fn stats(text: &str, on: bool) -> String {
    if !on {
        return text.to_string();
    }
    let lines: Vec<&str> = text.lines().collect();
    lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let next_indented = lines
                .get(index + 1)
                .is_some_and(|next| next.starts_with("  "));
            if index == 0 || (!line.starts_with(' ') && next_indented) {
                paint(line, BOLD, on)
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A `Note:` line after an add, in yellow so it isn't missed.
pub fn notes(text: &str, on: bool) -> String {
    if !on {
        return text.to_string();
    }
    text.lines()
        .map(|line| {
            if line.starts_with("Note:") {
                paint(line, YELLOW, on)
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        }
    }

    #[test]
    fn color_follows_the_terminal_and_the_usual_variables() {
        let on_terminal = !cfg!(windows);
        assert_eq!(decide(true, &with(&[])), on_terminal);
        assert!(!decide(false, &with(&[])));
        assert!(!decide(true, &with(&[("NO_COLOR", "1")])));
        assert_eq!(decide(true, &with(&[("NO_COLOR", "")])), on_terminal);
        assert!(!decide(true, &with(&[("TERM", "dumb")])));
        assert!(decide(false, &with(&[("CLICOLOR_FORCE", "1")])));
        assert!(decide(
            false,
            &with(&[("CLICOLOR_FORCE", "1"), ("NO_COLOR", "1")])
        ));
        assert!(!decide(false, &with(&[("CLICOLOR_FORCE", "0")])));
        assert!(decide(true, &with(&[("WT_SESSION", "abc")])));
    }

    #[test]
    fn off_means_the_text_is_untouched() {
        let table = "#  DATE  DRIVER\n1  2026-12-20  Sajid";
        assert_eq!(list(table, false), table);
        assert_eq!(
            stats("5 sessions\n\nPairs\n  A + B", false),
            "5 sessions\n\nPairs\n  A + B"
        );
        assert_eq!(error_label(false), "error:");
    }

    #[test]
    fn on_marks_the_header_and_titles() {
        assert!(list("#  DATE\n1  x", true).starts_with("\x1b[1m#  DATE\x1b[0m\n1  x"));
        let colored = stats("5 sessions\n\nPairs\n  A + B", true);
        assert!(colored.contains("\x1b[1mPairs\x1b[0m"));
        assert!(colored.contains("\n  A + B"));
    }
}
