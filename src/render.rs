//! Human-readable output: the `list` table, `stats` text, and the Markdown report.

use std::fmt::Write as _;

use crate::session::Session;
use crate::stats::{longest_streak, summarize, tag_totals, weekly_totals};

/// Format a duration as `45m`, `2h`, or `1h 5m`.
pub fn format_duration(minutes: u32) -> String {
    let hours = minutes / 60;
    let remainder = minutes % 60;
    match (hours, remainder) {
        (0, mins) => format!("{mins}m"),
        (hours, 0) => format!("{hours}h"),
        (hours, mins) => format!("{hours}h {mins}m"),
    }
}

/// Render a plain-text table for the `list` command.
///
/// Each row carries its 1-based number in the log, so filtered lists still show
/// the number to pass to `delete`.
pub fn render_list(rows: &[(usize, Session)]) -> String {
    if rows.is_empty() {
        return "No sessions logged yet.".to_string();
    }

    let headings = ["#", "DATE", "DRIVER", "NAVIGATOR", "MIN", "SUMMARY"];
    let cells: Vec<[String; 6]> = rows
        .iter()
        .map(|(number, session)| {
            [
                number.to_string(),
                session.date.clone(),
                session.driver.clone(),
                session.navigator.clone(),
                session.minutes.to_string(),
                summary_with_tags(session),
            ]
        })
        .collect();

    let mut widths = [0usize; 6];
    for (index, heading) in headings.iter().enumerate() {
        widths[index] = heading.chars().count();
    }
    for row in &cells {
        for (index, cell) in row.iter().enumerate() {
            widths[index] = widths[index].max(cell.chars().count());
        }
    }

    let mut output = String::new();
    output.push_str(&format_row(&headings.map(String::from), &widths));
    output.push('\n');
    for row in &cells {
        output.push_str(&format_row(row, &widths));
        output.push('\n');
    }
    output.trim_end().to_string()
}

/// The summary as `list` shows it: tags, if any, follow as `#tag`.
fn summary_with_tags(session: &Session) -> String {
    if session.tags.is_empty() {
        return session.summary.clone();
    }
    let tags: Vec<String> = session.tags.iter().map(|tag| format!("#{tag}")).collect();
    format!("{} {}", session.summary, tags.join(" "))
}

fn format_row(cells: &[String; 6], widths: &[usize; 6]) -> String {
    const RIGHT_ALIGNED: [usize; 2] = [0, 4];
    let mut output = String::new();
    for (index, cell) in cells.iter().enumerate() {
        if RIGHT_ALIGNED.contains(&index) {
            let _ = write!(&mut output, "{:>width$}", cell, width = widths[index]);
        } else {
            let _ = write!(&mut output, "{:<width$}", cell, width = widths[index]);
        }
        if index < cells.len() - 1 {
            output.push_str("  ");
        }
    }
    output.trim_end().to_string()
}

/// A short plain-text summary for the `stats` command: the headline numbers,
/// each person's driving balance, and the pairs, without the session table.
pub fn render_stats(sessions: &[Session]) -> String {
    if sessions.is_empty() {
        return "No sessions logged yet.".to_string();
    }
    let stats = summarize(sessions);
    let mut days: Vec<&str> = sessions
        .iter()
        .map(|session| session.date.as_str())
        .collect();
    days.sort_unstable();
    days.dedup();
    let longest = sessions
        .iter()
        .max_by_key(|session| session.minutes)
        .map(|session| session.minutes)
        .unwrap_or(0);
    let average = stats.total_minutes / stats.sessions as u32;

    let mut output = String::new();
    let _ = writeln!(
        &mut output,
        "{} {} over {} {}, {} to {}",
        stats.sessions,
        if stats.sessions == 1 {
            "session"
        } else {
            "sessions"
        },
        days.len(),
        if days.len() == 1 { "day" } else { "days" },
        days[0],
        days[days.len() - 1]
    );
    let _ = writeln!(
        &mut output,
        "Total {}, average {}, longest {}",
        format_duration(stats.total_minutes),
        format_duration(average),
        format_duration(longest)
    );
    let streak = longest_streak(sessions);
    let _ = writeln!(
        &mut output,
        "Longest streak: {streak} {} in a row",
        if streak == 1 { "day" } else { "days" }
    );

    let name_width = stats
        .people
        .iter()
        .map(|person| person.name.chars().count())
        .max()
        .unwrap_or(0);
    let _ = writeln!(&mut output, "\nDriving balance");
    for person in &stats.people {
        let _ = writeln!(
            &mut output,
            "  {:<width$}  drove {:>7}  navigated {:>7}  {:>3}% driving",
            person.name,
            format_duration(person.driver_minutes),
            format_duration(person.navigator_minutes),
            person.driving_percent(),
            width = name_width
        );
    }

    let pair_width = stats
        .pairs
        .iter()
        .map(|pair| pair.pair.chars().count())
        .max()
        .unwrap_or(0);
    let _ = writeln!(&mut output, "\nPairs");
    for pair in &stats.pairs {
        let _ = writeln!(
            &mut output,
            "  {:<width$}  {:>3} {}  {:>7}",
            pair.pair,
            pair.sessions,
            if pair.sessions == 1 {
                "session "
            } else {
                "sessions"
            },
            format_duration(pair.minutes),
            width = pair_width
        );
    }

    let tags = tag_totals(sessions);
    if !tags.is_empty() {
        let shown: Vec<String> = tags
            .iter()
            .take(5)
            .map(|(tag, _, minutes)| format!("#{tag} {}", format_duration(*minutes)))
            .collect();
        let _ = writeln!(&mut output, "\nTop tags: {}", shown.join(", "));
    }

    output
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
}

/// The earliest and latest session dates. `sessions` must not be empty.
fn date_span(sessions: &[Session]) -> (&str, &str) {
    let first = sessions.iter().map(|s| s.date.as_str()).min().unwrap_or("");
    let last = sessions.iter().map(|s| s.date.as_str()).max().unwrap_or("");
    (first, last)
}

/// Render a Markdown report suitable for a PR description, standup note, or README.
pub fn render_report(sessions: &[Session]) -> String {
    render_report_with(sessions, true)
}

/// The report without the long per-session table at the end: just the
/// totals, pairs, weeks, driving balance, and tags. Handy once the log has
/// months of sessions and you only want the numbers.
pub fn render_report_summary(sessions: &[Session]) -> String {
    render_report_with(sessions, false)
}

fn render_report_with(sessions: &[Session], include_sessions: bool) -> String {
    if sessions.is_empty() {
        return "# Pair programming report\n\nNo sessions logged yet.\n".to_string();
    }

    let stats = summarize(sessions);
    let mut output = String::new();
    let _ = writeln!(&mut output, "# Pair programming report\n");
    let (first, last) = date_span(sessions);
    let _ = writeln!(&mut output, "- Sessions: {}", stats.sessions);
    if first == last {
        let _ = writeln!(&mut output, "- Date: {first}");
    } else {
        let _ = writeln!(&mut output, "- Dates: {first} to {last}");
    }
    let _ = writeln!(
        &mut output,
        "- Total time: {}\n",
        format_duration(stats.total_minutes)
    );

    let _ = writeln!(&mut output, "## Pairs\n");
    let _ = writeln!(&mut output, "| Pair | Sessions | Minutes |");
    let _ = writeln!(&mut output, "|---|---:|---:|");
    for pair in &stats.pairs {
        let _ = writeln!(
            &mut output,
            "| {} | {} | {} |",
            escape_markdown_cell(&pair.pair),
            pair.sessions,
            pair.minutes
        );
    }

    // A week-by-week table only helps once the sessions span more than one week.
    let weeks = weekly_totals(sessions);
    if weeks.len() > 1 {
        let _ = writeln!(&mut output, "\n## Weekly totals\n");
        let _ = writeln!(&mut output, "| Week of | Sessions | Time |");
        let _ = writeln!(&mut output, "|---|---:|---:|");
        for week in &weeks {
            let _ = writeln!(
                &mut output,
                "| {} | {} | {} |",
                week.week_of,
                week.sessions,
                format_duration(week.minutes)
            );
        }
    }

    let _ = writeln!(&mut output, "\n## Driving balance\n");
    let _ = writeln!(
        &mut output,
        "| Person | Drove | Navigated | Driving share |"
    );
    let _ = writeln!(&mut output, "|---|---:|---:|---:|");
    for person in &stats.people {
        let _ = writeln!(
            &mut output,
            "| {} | {} | {} | {}% |",
            escape_markdown_cell(&person.name),
            format_duration(person.driver_minutes),
            format_duration(person.navigator_minutes),
            person.driving_percent()
        );
    }

    let tags = tag_totals(sessions);
    if !tags.is_empty() {
        let _ = writeln!(&mut output, "\n## Tags\n");
        let _ = writeln!(&mut output, "| Tag | Sessions | Time |");
        let _ = writeln!(&mut output, "|---|---:|---:|");
        for (tag, count, minutes) in &tags {
            let _ = writeln!(
                &mut output,
                "| {} | {} | {} |",
                escape_markdown_cell(tag),
                count,
                format_duration(*minutes)
            );
        }
    }

    if !include_sessions {
        return output;
    }

    let _ = writeln!(&mut output, "\n## Sessions\n");
    let _ = writeln!(
        &mut output,
        "| Date | Driver | Navigator | Minutes | Summary |"
    );
    let _ = writeln!(&mut output, "|---|---|---|---:|---|");
    // Oldest first, even if sessions were imported or added out of order.
    // The sort is stable, so sessions on the same day keep their log order.
    let mut by_date: Vec<&Session> = sessions.iter().collect();
    by_date.sort_by(|left, right| left.date.cmp(&right.date));
    for session in by_date {
        let _ = writeln!(
            &mut output,
            "| {} | {} | {} | {} | {} |",
            escape_markdown_cell(&session.date),
            escape_markdown_cell(&session.driver),
            escape_markdown_cell(&session.navigator),
            session.minutes,
            escape_markdown_cell(&session.summary)
        );
    }

    output
}

fn escape_markdown_cell(value: &str) -> String {
    value.replace('\\', "\\\\").replace('|', "\\|")
}
