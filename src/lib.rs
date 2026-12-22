use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Header written to new PairLog TSV files.
pub const HEADER: &str = "date\tdriver\tnavigator\tminutes\tsummary\ttags";

/// Header used before tags were added. Files with it still load, and rows
/// without a tags column are read as having no tags.
pub const LEGACY_HEADER: &str = "date\tdriver\tnavigator\tminutes\tsummary";

/// Most tags one session can carry.
pub const MAX_TAGS: usize = 5;

/// One completed pair-programming session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub date: String,
    pub driver: String,
    pub navigator: String,
    pub minutes: u32,
    pub summary: String,
    /// Short lowercase labels such as `bugfix` or `pairlog-ui`, sorted.
    pub tags: Vec<String>,
}

/// Aggregate numbers for a slice of sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stats {
    pub sessions: usize,
    pub total_minutes: u32,
    pub pairs: Vec<PairTotal>,
    pub people: Vec<PersonTotal>,
}

/// Driving and navigating time for one person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonTotal {
    pub name: String,
    pub driver_minutes: u32,
    pub navigator_minutes: u32,
}

impl PersonTotal {
    pub fn total_minutes(&self) -> u32 {
        self.driver_minutes + self.navigator_minutes
    }

    /// Share of this person's time spent driving, rounded to a whole percent.
    pub fn driving_percent(&self) -> u32 {
        let total = self.total_minutes();
        if total == 0 {
            return 0;
        }
        ((u64::from(self.driver_minutes) * 100 + u64::from(total) / 2) / u64::from(total)) as u32
    }
}

/// Totals for one unordered pair of people.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairTotal {
    pub pair: String,
    pub sessions: usize,
    pub minutes: u32,
}

impl Session {
    /// Validate and build a session.
    pub fn new(
        date: &str,
        driver: &str,
        navigator: &str,
        minutes: u32,
        summary: &str,
    ) -> Result<Self, String> {
        validate_date(date)?;
        let driver = clean_field("driver", driver, 60)?;
        let navigator = clean_field("navigator", navigator, 60)?;
        let summary = clean_field("summary", summary, 280)?;

        if minutes == 0 || minutes > 1_440 {
            return Err("minutes must be between 1 and 1440".to_string());
        }
        if driver.eq_ignore_ascii_case(&navigator) {
            return Err("driver and navigator must be different people".to_string());
        }

        Ok(Self {
            date: date.to_string(),
            driver,
            navigator,
            minutes,
            summary,
            tags: Vec::new(),
        })
    }

    /// Replace this session's tags with the comma-separated list in `raw`.
    ///
    /// Tags are trimmed, lowercased, de-duplicated, and sorted. Each one is 1
    /// to 24 characters of `a-z`, `0-9`, `-`, or `_`, and there are at most
    /// [`MAX_TAGS`]. An empty string clears them.
    pub fn with_tags(mut self, raw: &str) -> Result<Self, String> {
        self.tags = parse_tags(raw)?;
        Ok(self)
    }

    /// Whether this session has `tag` (case-insensitive, exact match).
    pub fn has_tag(&self, tag: &str) -> bool {
        let tag = tag.trim().to_lowercase();
        self.tags.contains(&tag)
    }

    /// Parse one data row in the PairLog TSV format.
    ///
    /// Rows have five fields, or six when they carry tags.
    pub fn from_tsv(line: &str) -> Result<Self, String> {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() != 5 && parts.len() != 6 {
            return Err(format!(
                "expected 5 or 6 tab-separated fields, found {}",
                parts.len()
            ));
        }
        let minutes = parts[3]
            .trim()
            .parse::<u32>()
            .map_err(|_| format!("invalid minutes value: {:?}", parts[3]))?;
        let session = Self::new(parts[0].trim(), parts[1], parts[2], minutes, parts[4])?;
        match parts.get(5) {
            Some(tags) => session.with_tags(tags),
            None => Ok(session),
        }
    }

    /// Serialize the session as one TSV row (always six fields).
    pub fn to_tsv(&self) -> String {
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}",
            self.date,
            self.driver,
            self.navigator,
            self.minutes,
            self.summary,
            self.tags.join(",")
        )
    }

    /// Whether `person` matches either the driver or the navigator.
    ///
    /// Matching is case-insensitive and accepts a full name or part of a name,
    /// so `--pair mithila` matches `Mithila Islam`.
    pub fn involves(&self, person: &str) -> bool {
        let needle = person.trim().to_lowercase();
        if needle.is_empty() {
            return false;
        }
        self.driver.to_lowercase().contains(&needle)
            || self.navigator.to_lowercase().contains(&needle)
    }

    /// Stable, unordered label for the pair, e.g. `Mithila Islam + Sajid Hossain`.
    pub fn pair_label(&self) -> String {
        let mut names = [self.driver.as_str(), self.navigator.as_str()];
        names.sort_by_key(|name| name.to_lowercase());
        format!("{} + {}", names[0], names[1])
    }
}

fn parse_tags(raw: &str) -> Result<Vec<String>, String> {
    let mut tags: Vec<String> = Vec::new();
    for piece in raw.split(',') {
        let tag = piece.trim().to_lowercase();
        if tag.is_empty() {
            continue;
        }
        if tag.chars().count() > 24
            || !tag
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        {
            return Err(format!(
                "tag {tag:?} must be 1-24 characters of a-z, 0-9, - or _"
            ));
        }
        if !tags.contains(&tag) {
            tags.push(tag);
        }
    }
    if tags.len() > MAX_TAGS {
        return Err(format!("a session can have at most {MAX_TAGS} tags"));
    }
    tags.sort();
    Ok(tags)
}

/// Validate a `YYYY-MM-DD` calendar date.
pub fn validate_date(date: &str) -> Result<(), String> {
    let bytes = date.as_bytes();
    let shape_ok = bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit());

    if !shape_ok {
        return Err(format!("date must use YYYY-MM-DD format: {date:?}"));
    }

    let year = date[0..4]
        .parse::<u32>()
        .map_err(|_| format!("invalid year in date: {date}"))?;
    let month = date[5..7]
        .parse::<u32>()
        .map_err(|_| format!("invalid month in date: {date}"))?;
    let day = date[8..10]
        .parse::<u32>()
        .map_err(|_| format!("invalid day in date: {date}"))?;

    if year == 0 || !(1..=12).contains(&month) {
        return Err(format!("invalid calendar date: {date}"));
    }
    if day == 0 || day > days_in_month(year, month) {
        return Err(format!("invalid calendar date: {date}"));
    }
    Ok(())
}

fn clean_field(label: &str, value: &str, max_chars: usize) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(format!("{label} cannot be empty"));
    }
    if trimmed
        .chars()
        .any(|character| character == '\t' || character == '\n' || character == '\r')
    {
        return Err(format!("{label} cannot contain tabs or newlines"));
    }
    if trimmed.chars().count() > max_chars {
        return Err(format!("{label} must be at most {max_chars} characters"));
    }
    Ok(trimmed.to_string())
}

fn is_leap_year(year: u32) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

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

/// Keep only sessions involving `person` (case-insensitive). `None` keeps everything.
pub fn filter_by_person(sessions: &[Session], person: Option<&str>) -> Vec<Session> {
    sessions
        .iter()
        .filter(|session| person.map(|name| session.involves(name)).unwrap_or(true))
        .cloned()
        .collect()
}

/// Which sessions to show: by person and by an inclusive date range.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SessionFilter<'a> {
    pub person: Option<&'a str>,
    pub since: Option<&'a str>,
    pub until: Option<&'a str>,
    /// Only sessions carrying this tag.
    pub tag: Option<&'a str>,
}

impl<'a> SessionFilter<'a> {
    /// Also require `tag`. `None` or a blank tag keeps everything.
    pub fn with_tag(mut self, tag: Option<&'a str>) -> Self {
        self.tag = tag.filter(|tag| !tag.trim().is_empty());
        self
    }

    /// Build a filter, checking that both dates are real `YYYY-MM-DD` dates and
    /// that `since` is not after `until`.
    pub fn new(
        person: Option<&'a str>,
        since: Option<&'a str>,
        until: Option<&'a str>,
    ) -> Result<Self, String> {
        if let Some(since) = since {
            validate_date(since).map_err(|error| format!("--since: {error}"))?;
        }
        if let Some(until) = until {
            validate_date(until).map_err(|error| format!("--until: {error}"))?;
        }
        if let (Some(since), Some(until)) = (since, until) {
            if since > until {
                return Err(format!("--since {since} is after --until {until}"));
            }
        }
        Ok(Self {
            person,
            since,
            until,
            tag: None,
        })
    }

    /// Whether `session` passes every part of the filter.
    pub fn matches(&self, session: &Session) -> bool {
        // Dates are validated `YYYY-MM-DD`, so string order is date order.
        self.person
            .map(|name| session.involves(name))
            .unwrap_or(true)
            && self.tag.map(|tag| session.has_tag(tag)).unwrap_or(true)
            && self
                .since
                .map(|since| session.date.as_str() >= since)
                .unwrap_or(true)
            && self
                .until
                .map(|until| session.date.as_str() <= until)
                .unwrap_or(true)
    }
}

/// Keep the sessions that pass `filter`.
pub fn filter_sessions(sessions: &[Session], filter: &SessionFilter) -> Vec<Session> {
    sessions
        .iter()
        .filter(|session| filter.matches(session))
        .cloned()
        .collect()
}

/// Like [`filter_sessions`], but keeps each session's 1-based position in the
/// full log. That number is what `list` shows and what `edit`/`delete` take.
pub fn filter_numbered(sessions: &[Session], filter: &SessionFilter) -> Vec<(usize, Session)> {
    sessions
        .iter()
        .enumerate()
        .filter(|(_, session)| filter.matches(session))
        .map(|(index, session)| (index + 1, session.clone()))
        .collect()
}

/// Everyone who appears in `sessions`, most frequent first, then by name.
///
/// Names are matched case-insensitively and keep their most common spelling,
/// so the desktop form can suggest them without offering "sajid" and "Sajid".
pub fn known_people(sessions: &[Session]) -> Vec<String> {
    let mut counts: BTreeMap<String, (usize, BTreeMap<String, usize>)> = BTreeMap::new();
    for session in sessions {
        for name in [&session.driver, &session.navigator] {
            let entry = counts.entry(name.to_lowercase()).or_default();
            entry.0 += 1;
            *entry.1.entry(name.clone()).or_default() += 1;
        }
    }
    let mut people: Vec<(usize, String)> = counts
        .into_values()
        .map(|(total, spellings)| {
            let spelling = spellings
                .into_iter()
                .max_by(|left, right| left.1.cmp(&right.1).then_with(|| right.0.cmp(&left.0)))
                .map(|(spelling, _)| spelling)
                .unwrap_or_default();
            (total, spelling)
        })
        .collect();
    people.sort_by(|left, right| {
        right
            .0
            .cmp(&left.0)
            .then_with(|| left.1.to_lowercase().cmp(&right.1.to_lowercase()))
    });
    people.into_iter().map(|(_, name)| name).collect()
}

/// Compute totals across a set of sessions.
pub fn summarize(sessions: &[Session]) -> Stats {
    let total_minutes = sessions.iter().map(|session| session.minutes).sum();
    let mut pairs: BTreeMap<String, (String, usize, u32)> = BTreeMap::new();

    for session in sessions {
        let label = session.pair_label();
        let key = label.to_lowercase();
        let entry = pairs.entry(key).or_insert((label, 0, 0));
        entry.1 += 1;
        entry.2 += session.minutes;
    }

    let mut pairs: Vec<PairTotal> = pairs
        .into_values()
        .map(|(pair, sessions, minutes)| PairTotal {
            pair,
            sessions,
            minutes,
        })
        .collect();

    pairs.sort_by(|left, right| {
        right
            .minutes
            .cmp(&left.minutes)
            .then_with(|| left.pair.to_lowercase().cmp(&right.pair.to_lowercase()))
    });

    // People are matched case-insensitively and keep the first spelling seen.
    let mut people: BTreeMap<String, PersonTotal> = BTreeMap::new();
    for session in sessions {
        for (name, driving) in [(&session.driver, true), (&session.navigator, false)] {
            let entry = people
                .entry(name.to_lowercase())
                .or_insert_with(|| PersonTotal {
                    name: name.clone(),
                    driver_minutes: 0,
                    navigator_minutes: 0,
                });
            if driving {
                entry.driver_minutes += session.minutes;
            } else {
                entry.navigator_minutes += session.minutes;
            }
        }
    }
    let mut people: Vec<PersonTotal> = people.into_values().collect();
    people.sort_by(|left, right| {
        right
            .total_minutes()
            .cmp(&left.total_minutes())
            .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
    });

    Stats {
        sessions: sessions.len(),
        total_minutes,
        pairs,
        people,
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

/// Time per tag, most time first. Untagged sessions aren't counted.
pub fn tag_totals(sessions: &[Session]) -> Vec<(String, usize, u32)> {
    let mut tags: BTreeMap<&str, (usize, u32)> = BTreeMap::new();
    for session in sessions {
        for tag in &session.tags {
            let entry = tags.entry(tag.as_str()).or_insert((0, 0));
            entry.0 += 1;
            entry.1 += session.minutes;
        }
    }
    let mut totals: Vec<(String, usize, u32)> = tags
        .into_iter()
        .map(|(tag, (count, minutes))| (tag.to_string(), count, minutes))
        .collect();
    totals.sort_by(|left, right| right.2.cmp(&left.2).then_with(|| left.0.cmp(&right.0)));
    totals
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

/// Longest run of consecutive calendar days that each have at least one session.
pub fn longest_streak(sessions: &[Session]) -> usize {
    let mut days: Vec<i64> = sessions
        .iter()
        .map(|session| {
            let date = &session.date;
            days_from_civil(
                date[0..4].parse().unwrap_or(1970),
                date[5..7].parse().unwrap_or(1),
                date[8..10].parse().unwrap_or(1),
            )
        })
        .collect();
    days.sort_unstable();
    days.dedup();
    let mut best = 0;
    let mut current = 0;
    let mut previous: Option<i64> = None;
    for day in days {
        current = match previous {
            Some(last) if day == last + 1 => current + 1,
            _ => 1,
        };
        best = best.max(current);
        previous = Some(day);
    }
    best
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

/// Render sessions as CSV with a header row (RFC 4180 quoting, CRLF line ends).
///
/// Text cells that start with `=`, `+`, `-`, `@`, or a tab are prefixed with a
/// single quote so spreadsheet apps show them as text instead of running them
/// as formulas.
pub fn render_csv(sessions: &[Session]) -> String {
    let mut output = String::from("date,driver,navigator,minutes,summary,tags\r\n");
    for session in sessions {
        let _ = write!(
            &mut output,
            "{},{},{},{},{},{}\r\n",
            csv_cell(&session.date),
            csv_cell(&session.driver),
            csv_cell(&session.navigator),
            session.minutes,
            csv_cell(&session.summary),
            csv_cell(&session.tags.join(","))
        );
    }
    output
}

/// Parse CSV text (RFC 4180: quoted fields, doubled quotes, CRLF or LF) into
/// rows of fields. Each row keeps the 1-based line it started on.
fn parse_csv(text: &str) -> Result<Vec<(usize, Vec<String>)>, String> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut line = 1;
    let mut row_line = 1;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();

    while let Some(character) = chars.next() {
        if in_quotes {
            match character {
                '"' if chars.peek() == Some(&'"') => {
                    chars.next();
                    field.push('"');
                }
                '"' => in_quotes = false,
                '\n' => {
                    line += 1;
                    field.push('\n');
                }
                other => field.push(other),
            }
            continue;
        }
        match character {
            '"' if field.is_empty() => in_quotes = true,
            ',' => row.push(std::mem::take(&mut field)),
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                row.push(std::mem::take(&mut field));
                if !(row.len() == 1 && row[0].trim().is_empty()) {
                    rows.push((row_line, std::mem::take(&mut row)));
                }
                row.clear();
                line += 1;
                row_line = line;
            }
            other => field.push(other),
        }
    }
    if in_quotes {
        return Err(format!("line {row_line}: a quoted field is never closed"));
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push((row_line, row));
    }
    Ok(rows)
}

/// Undo the formula guard that [`render_csv`] adds, so an export imports back
/// to exactly what was exported.
fn unguard_csv_cell(value: &str) -> &str {
    match value.strip_prefix('\'') {
        Some(rest) if rest.starts_with(['=', '+', '-', '@', '\t']) => rest,
        _ => value,
    }
}

/// Read sessions from CSV. The first row must name the columns: `date`,
/// `driver`, `navigator`, `minutes`, and `summary` are required, `tags` is
/// optional, and the order doesn't matter, so files from a spreadsheet work.
///
/// Every row is checked before anything is returned. If any row is bad, the
/// error lists each bad line and no sessions are returned.
pub fn parse_sessions_csv(text: &str) -> Result<Vec<Session>, String> {
    let mut rows = parse_csv(text)?.into_iter();
    let (_, header) = rows.next().ok_or("the CSV file is empty")?;
    let header: Vec<String> = header
        .iter()
        .map(|name| name.trim().to_lowercase())
        .collect();
    let column = |name: &str| header.iter().position(|heading| heading == name);
    let mut required = [0usize; 5];
    for (slot, name) in ["date", "driver", "navigator", "minutes", "summary"]
        .iter()
        .enumerate()
    {
        required[slot] =
            column(name).ok_or_else(|| format!("the CSV header has no {name:?} column"))?;
    }
    let tags_column = column("tags");

    let mut sessions = Vec::new();
    let mut problems = Vec::new();
    for (line, fields) in rows {
        let cell = |index: usize| {
            fields
                .get(index)
                .map(|value| unguard_csv_cell(value))
                .unwrap_or("")
        };
        let parsed = cell(required[3])
            .trim()
            .parse::<u32>()
            .map_err(|_| format!("invalid minutes value: {:?}", cell(required[3])))
            .and_then(|minutes| {
                Session::new(
                    cell(required[0]).trim(),
                    cell(required[1]),
                    cell(required[2]),
                    minutes,
                    cell(required[4]),
                )
            })
            .and_then(|session| session.with_tags(tags_column.map(cell).unwrap_or("")));
        match parsed {
            Ok(session) => sessions.push(session),
            Err(error) => problems.push(format!("line {line}: {error}")),
        }
    }
    if !problems.is_empty() {
        return Err(format!(
            "nothing was imported; fix these rows first:\n  {}",
            problems.join("\n  ")
        ));
    }
    Ok(sessions)
}

/// Add `incoming` to the log, skipping sessions already in it (exact matches,
/// including ones repeated within `incoming`). Returns how many were added and
/// how many were skipped. The log is written once, atomically.
pub fn import_sessions(path: &Path, incoming: Vec<Session>) -> Result<(usize, usize), String> {
    let mut sessions = load_sessions(path)?;
    let mut added = 0;
    let mut skipped = 0;
    for session in incoming {
        if sessions.contains(&session) {
            skipped += 1;
        } else {
            sessions.push(session);
            added += 1;
        }
    }
    if added > 0 {
        save_sessions(path, &sessions)?;
    }
    Ok((added, skipped))
}

fn csv_cell(value: &str) -> String {
    let guarded = if value.starts_with(['=', '+', '-', '@', '\t']) {
        format!("'{value}")
    } else {
        value.to_string()
    };
    if guarded.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", guarded.replace('"', "\"\""))
    } else {
        guarded
    }
}

/// Render sessions as a pretty-printed JSON array of objects.
pub fn render_json(sessions: &[Session]) -> String {
    if sessions.is_empty() {
        return "[]\n".to_string();
    }
    let mut output = String::from("[\n");
    for (index, session) in sessions.iter().enumerate() {
        let _ = write!(
            &mut output,
            "  {{\n    \"date\": {},\n    \"driver\": {},\n    \"navigator\": {},\n    \"minutes\": {},\n    \"summary\": {},\n    \"tags\": [{}]\n  }}",
            json_string(&session.date),
            json_string(&session.driver),
            json_string(&session.navigator),
            session.minutes,
            json_string(&session.summary),
            session
                .tags
                .iter()
                .map(|tag| json_string(tag))
                .collect::<Vec<_>>()
                .join(", ")
        );
        output.push_str(if index + 1 < sessions.len() {
            ",\n"
        } else {
            "\n"
        });
    }
    output.push_str("]\n");
    output
}

fn json_string(value: &str) -> String {
    let mut output = String::with_capacity(value.len() + 2);
    output.push('"');
    for character in value.chars() {
        match character {
            '"' => output.push_str("\\\""),
            '\\' => output.push_str("\\\\"),
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            // Escape the rest of the control range, plus the two line
            // separators that break JavaScript string literals.
            c if (c as u32) < 0x20 || c == '\u{2028}' || c == '\u{2029}' => {
                let _ = write!(&mut output, "\\u{:04x}", c as u32);
            }
            c => output.push(c),
        }
    }
    output.push('"');
    output
}

fn escape_markdown_cell(value: &str) -> String {
    value.replace('\\', "\\\\").replace('|', "\\|")
}

/// Load sessions from a TSV file. A missing file is treated as an empty log.
///
/// Any malformed row is an error. Everything that rewrites the log (edit,
/// delete) uses this, so a broken row is never silently dropped from disk.
pub fn load_sessions(path: &Path) -> Result<Vec<Session>, String> {
    let (sessions, problems) = load_sessions_lenient(path)?;
    match problems.into_iter().next() {
        Some(problem) => Err(problem),
        None => Ok(sessions),
    }
}

/// Load the rows that parse and describe the ones that don't.
///
/// For read-only views (list, report, export, the desktop log): one bad row,
/// say from a hand edit, shouldn't hide every other session. Each problem
/// reads like `path:LINE: reason`. Reading the file itself can still fail.
pub fn load_sessions_lenient(path: &Path) -> Result<(Vec<Session>, Vec<String>), String> {
    if !path.exists() {
        return Ok((Vec::new(), Vec::new()));
    }

    let text = fs::read_to_string(path)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    let mut sessions = Vec::new();
    let mut problems = Vec::new();

    for (index, raw_line) in text.lines().enumerate() {
        let line = raw_line.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed == HEADER || trimmed == LEGACY_HEADER {
            continue;
        }
        match Session::from_tsv(line) {
            Ok(session) => sessions.push(session),
            Err(error) => problems.push(format!("{}:{}: {error}", path.display(), index + 1)),
        }
    }

    Ok((sessions, problems))
}

/// Append one session to a TSV file, creating the parent directory and header if needed.
pub fn append_session(path: &Path, session: &Session) -> Result<(), String> {
    ensure_parent(path)?;
    let needs_header = !path.exists()
        || fs::metadata(path)
            .map(|metadata| metadata.len() == 0)
            .unwrap_or(true);

    // A file edited by hand may not end with a newline. Appending straight onto
    // it would glue the new row to the last one and corrupt both.
    let missing_newline = !needs_header && !ends_with_newline(path)?;

    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|error| format!("failed to open {}: {error}", path.display()))?;

    if missing_newline {
        writeln!(file).map_err(|error| format!("failed to write {}: {error}", path.display()))?;
    }
    if needs_header {
        writeln!(file, "{HEADER}")
            .map_err(|error| format!("failed to write {}: {error}", path.display()))?;
    }
    writeln!(file, "{}", session.to_tsv())
        .map_err(|error| format!("failed to write {}: {error}", path.display()))
}

fn ends_with_newline(path: &Path) -> Result<bool, String> {
    use std::io::{Read, Seek, SeekFrom};

    let mut file = fs::File::open(path)
        .map_err(|error| format!("failed to open {}: {error}", path.display()))?;
    let length = file
        .metadata()
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?
        .len();
    if length == 0 {
        return Ok(true);
    }
    file.seek(SeekFrom::End(-1))
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    let mut last = [0u8; 1];
    file.read_exact(&mut last)
        .map_err(|error| format!("failed to read {}: {error}", path.display()))?;
    Ok(last[0] == b'\n')
}

/// Replace the whole log with `sessions`.
///
/// The new contents go to a temporary file next to the log first and are then
/// renamed over it, so a crash or full disk never leaves a half-written log.
pub fn save_sessions(path: &Path, sessions: &[Session]) -> Result<(), String> {
    ensure_parent(path)?;
    let mut text = String::with_capacity(64 * (sessions.len() + 1));
    text.push_str(HEADER);
    text.push('\n');
    for session in sessions {
        text.push_str(&session.to_tsv());
        text.push('\n');
    }

    let file_name = path
        .file_name()
        .ok_or_else(|| format!("not a file path: {}", path.display()))?;
    let mut temp_name = file_name.to_os_string();
    temp_name.push(".tmp");
    let temp_path = path.with_file_name(temp_name);

    fs::write(&temp_path, text)
        .map_err(|error| format!("failed to write {}: {error}", temp_path.display()))?;
    fs::rename(&temp_path, path).map_err(|error| {
        let _ = fs::remove_file(&temp_path);
        format!("failed to replace {}: {error}", path.display())
    })
}

/// Remove the session at 1-based `number`, as shown by `list`, and return it.
///
/// When `expected` is given, the session at that position must match it. The
/// desktop app uses this so a stale view can never delete the wrong row.
pub fn delete_session(
    path: &Path,
    number: usize,
    expected: Option<&Session>,
) -> Result<Session, String> {
    let mut sessions = load_sessions(path)?;
    check_number(number, sessions.len())?;
    if let Some(expected) = expected {
        if &sessions[number - 1] != expected {
            return Err("the log changed since it was loaded; refresh and try again".to_string());
        }
    }
    let removed = sessions.remove(number - 1);
    save_sessions(path, &sessions)?;
    Ok(removed)
}

/// Replace the session at 1-based `number` with `updated` and return the old one.
///
/// `expected` works as in [`delete_session`]: when given, the row on disk must
/// still match it, so an edit made from a stale view is refused.
pub fn update_session(
    path: &Path,
    number: usize,
    expected: Option<&Session>,
    updated: Session,
) -> Result<Session, String> {
    let mut sessions = load_sessions(path)?;
    check_number(number, sessions.len())?;
    if let Some(expected) = expected {
        if &sessions[number - 1] != expected {
            return Err("the log changed since it was loaded; refresh and try again".to_string());
        }
    }
    let previous = std::mem::replace(&mut sessions[number - 1], updated);
    save_sessions(path, &sessions)?;
    Ok(previous)
}

/// Put `session` back at 1-based position `number`, shifting later rows down.
///
/// Used to undo a delete. A `number` past the end appends instead, so undo
/// still works if other rows were removed in the meantime.
pub fn insert_session(path: &Path, number: usize, session: Session) -> Result<usize, String> {
    let mut sessions = load_sessions(path)?;
    let index = number.saturating_sub(1).min(sessions.len());
    sessions.insert(index, session);
    save_sessions(path, &sessions)?;
    Ok(index + 1)
}

fn check_number(number: usize, count: usize) -> Result<(), String> {
    if number == 0 || number > count {
        return Err(format!(
            "there is no session #{number}; the log has {count} {}",
            if count == 1 { "session" } else { "sessions" }
        ));
    }
    Ok(())
}

/// Create an empty data file with its header. Returns `false` if a non-empty file already exists.
pub fn init_file(path: &Path) -> Result<bool, String> {
    if path.exists()
        && fs::metadata(path)
            .map(|metadata| metadata.len() > 0)
            .unwrap_or(false)
    {
        return Ok(false);
    }

    ensure_parent(path)?;
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(path)
        .map_err(|error| format!("failed to open {}: {error}", path.display()))?;
    writeln!(file, "{HEADER}")
        .map_err(|error| format!("failed to write {}: {error}", path.display()))?;
    Ok(true)
}

fn ensure_parent(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|error| {
                format!("failed to create directory {}: {error}", parent.display())
            })?;
        }
    }
    Ok(())
}

/// Today's date in the computer's local time zone as `YYYY-MM-DD`.
///
/// This is the default for new sessions, so a session logged at 2 AM in
/// Dhaka (UTC+6) is dated today, not yesterday as it would be in UTC.
pub fn today_local() -> String {
    chrono::Local::now()
        .date_naive()
        .format("%Y-%m-%d")
        .to_string()
}

/// Yesterday's date in the computer's local time zone as `YYYY-MM-DD`.
pub fn yesterday_local() -> String {
    let today = chrono::Local::now().date_naive();
    today
        .pred_opt()
        .unwrap_or(today)
        .format("%Y-%m-%d")
        .to_string()
}

/// Today's date in UTC as `YYYY-MM-DD`.
pub fn today_utc() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let (year, month, day) = civil_from_days((seconds / 86_400) as i64);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Days since 1970-01-01 for a civil date (the inverse of `civil_from_days`).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month = i64::from(month);
    let month_prime = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * month_prime + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The Monday that starts the week containing `date` (a valid `YYYY-MM-DD`).
pub fn week_start(date: &str) -> String {
    let year = date[0..4].parse::<i64>().unwrap_or(1970);
    let month = date[5..7].parse::<u32>().unwrap_or(1);
    let day = date[8..10].parse::<u32>().unwrap_or(1);
    let days = days_from_civil(year, month, day);
    // 1970-01-01 was a Thursday, so Monday is 3 days before it.
    let monday = days - (days + 3).rem_euclid(7);
    let (year, month, day) = civil_from_days(monday);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Totals for one Monday-to-Sunday week.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WeekTotal {
    /// The Monday that starts the week, as `YYYY-MM-DD`.
    pub week_of: String,
    pub sessions: usize,
    pub minutes: u32,
}

/// Group sessions into Monday-to-Sunday weeks, oldest week first.
pub fn weekly_totals(sessions: &[Session]) -> Vec<WeekTotal> {
    let mut weeks: BTreeMap<String, (usize, u32)> = BTreeMap::new();
    for session in sessions {
        let entry = weeks.entry(week_start(&session.date)).or_insert((0, 0));
        entry.0 += 1;
        entry.1 += session.minutes;
    }
    weeks
        .into_iter()
        .map(|(week_of, (sessions, minutes))| WeekTotal {
            week_of,
            sessions,
            minutes,
        })
        .collect()
}

fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let shifted = days_since_epoch + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_prime + 2) / 5 + 1) as u32;
    let month = (if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    }) as u32;
    (year + if month <= 2 { 1 } else { 0 }, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_session_round_trips_through_tsv() {
        let session = Session::new(
            "2026-12-21",
            "Mithila Islam",
            "Sajid Hossain",
            45,
            "Built the first CLI command",
        )
        .unwrap();
        assert_eq!(Session::from_tsv(&session.to_tsv()).unwrap(), session);
    }

    #[test]
    fn rejects_invalid_dates() {
        for bad_date in [
            "2026-02-30",
            "2026-13-01",
            "2026-00-10",
            "26-01-01",
            "2026/01/01",
            "2026-1-01",
        ] {
            assert!(
                Session::new(bad_date, "A", "B", 10, "Work").is_err(),
                "expected {bad_date} to be rejected"
            );
        }
    }

    #[test]
    fn accepts_leap_day_only_in_leap_years() {
        assert!(Session::new("2024-02-29", "A", "B", 10, "Work").is_ok());
        assert!(Session::new("2025-02-29", "A", "B", 10, "Work").is_err());
    }

    #[test]
    fn rejects_tabs_and_newlines_in_fields() {
        assert!(Session::new("2026-12-21", "A", "B", 10, "line\nbreak").is_err());
        assert!(Session::new("2026-12-21", "A\tA", "B", 10, "Work").is_err());
    }

    #[test]
    fn rejects_same_person_and_out_of_range_minutes() {
        assert!(Session::new("2026-12-21", "Sajid", "sajid", 10, "Work").is_err());
        assert!(Session::new("2026-12-21", "A", "B", 0, "Work").is_err());
        assert!(Session::new("2026-12-21", "A", "B", 1_441, "Work").is_err());
    }

    #[test]
    fn summary_totals_pairs_and_sorts_by_minutes() {
        let sessions = vec![
            Session::new("2026-12-19", "A", "B", 30, "First").unwrap(),
            Session::new("2026-12-20", "B", "A", 40, "Second").unwrap(),
            Session::new("2026-12-21", "A", "C", 20, "Third").unwrap(),
        ];
        let stats = summarize(&sessions);
        assert_eq!(stats.sessions, 3);
        assert_eq!(stats.total_minutes, 90);
        assert_eq!(stats.pairs.len(), 2);
        assert_eq!(stats.pairs[0].pair, "A + B");
        assert_eq!(stats.pairs[0].sessions, 2);
        assert_eq!(stats.pairs[0].minutes, 70);
        assert_eq!(stats.pairs[1].pair, "A + C");
    }

    #[test]
    fn people_totals_split_driving_and_navigating() {
        let sessions = vec![
            Session::new("2026-12-19", "Mithila", "Sajid", 60, "First").unwrap(),
            Session::new("2026-12-20", "sajid", "Mithila", 30, "Second").unwrap(),
            Session::new("2026-12-21", "Mithila", "Rafi", 10, "Third").unwrap(),
        ];
        let people = summarize(&sessions).people;
        assert_eq!(people.len(), 3);

        assert_eq!(people[0].name, "Mithila");
        assert_eq!(people[0].driver_minutes, 70);
        assert_eq!(people[0].navigator_minutes, 30);
        assert_eq!(people[0].driving_percent(), 70);

        // "Sajid" and "sajid" are one person, under the first spelling seen.
        assert_eq!(people[1].name, "Sajid");
        assert_eq!(people[1].driver_minutes, 30);
        assert_eq!(people[1].navigator_minutes, 60);
        assert_eq!(people[1].driving_percent(), 33);

        assert_eq!(people[2].name, "Rafi");
        assert_eq!(people[2].driving_percent(), 0);

        let report = render_report(&sessions);
        assert!(report.contains("## Driving balance"));
        assert!(report.contains("| Mithila | 1h 10m | 30m | 70% |"));
        assert!(report.contains("| Sajid | 30m | 1h | 33% |"));
    }

    #[test]
    fn known_people_are_deduplicated_and_ordered_by_use() {
        let sessions = vec![
            Session::new("2026-12-19", "Mithila Islam", "Sajid Hossain", 30, "One").unwrap(),
            Session::new("2026-12-20", "sajid hossain", "Mithila Islam", 30, "Two").unwrap(),
            Session::new("2026-12-21", "Sajid Hossain", "Rafi", 30, "Three").unwrap(),
            Session::new("2026-12-21", "Ana", "Mithila Islam", 30, "Four").unwrap(),
        ];
        assert_eq!(
            known_people(&sessions),
            vec!["Mithila Islam", "Sajid Hossain", "Ana", "Rafi"]
        );
        assert!(known_people(&[]).is_empty());
    }

    #[test]
    fn filters_by_full_or_partial_name_case_insensitively() {
        let sessions = vec![
            Session::new("2026-12-21", "Mithila Islam", "Sajid Hossain", 45, "CLI").unwrap(),
            Session::new("2026-12-21", "Sajid Hossain", "Mithila Islam", 20, "Tests").unwrap(),
            Session::new("2026-12-21", "Alice", "Bob", 15, "Other").unwrap(),
        ];
        assert_eq!(filter_by_person(&sessions, None).len(), 3);
        assert_eq!(filter_by_person(&sessions, Some("mithila")).len(), 2);
        assert_eq!(filter_by_person(&sessions, Some("Mithila Islam")).len(), 2);
        assert_eq!(filter_by_person(&sessions, Some("alice")).len(), 1);
        assert_eq!(filter_by_person(&sessions, Some("nobody")).len(), 0);
        assert_eq!(filter_by_person(&sessions, Some("  ")).len(), 0);
    }

    #[test]
    fn date_range_is_inclusive_and_combines_with_person() {
        let sessions = vec![
            Session::new("2026-11-30", "A", "B", 30, "November").unwrap(),
            Session::new("2026-12-01", "A", "B", 30, "First of December").unwrap(),
            Session::new("2026-12-15", "C", "D", 30, "Mid December").unwrap(),
            Session::new("2026-12-31", "A", "C", 30, "New Year's Eve").unwrap(),
            Session::new("2027-01-01", "A", "B", 30, "January").unwrap(),
        ];
        let december = SessionFilter::new(None, Some("2026-12-01"), Some("2026-12-31")).unwrap();
        let summaries: Vec<String> = filter_sessions(&sessions, &december)
            .into_iter()
            .map(|session| session.summary)
            .collect();
        assert_eq!(
            summaries,
            vec!["First of December", "Mid December", "New Year's Eve"]
        );

        let since_only = SessionFilter::new(None, Some("2026-12-31"), None).unwrap();
        assert_eq!(filter_sessions(&sessions, &since_only).len(), 2);

        let person_and_dates =
            SessionFilter::new(Some("a"), Some("2026-12-01"), Some("2026-12-31")).unwrap();
        let numbers: Vec<usize> = filter_numbered(&sessions, &person_and_dates)
            .into_iter()
            .map(|(number, _)| number)
            .collect();
        assert_eq!(numbers, vec![2, 4]);
    }

    #[test]
    fn date_filter_rejects_bad_or_backwards_ranges() {
        assert!(SessionFilter::new(None, Some("2026-02-30"), None).is_err());
        assert!(SessionFilter::new(None, None, Some("12/31/2026")).is_err());
        assert!(SessionFilter::new(None, Some("2026-12-31"), Some("2026-12-01")).is_err());
        assert!(SessionFilter::new(None, Some("2026-12-01"), Some("2026-12-01")).is_ok());
    }

    #[test]
    fn report_contains_totals_and_escapes_pipes() {
        let sessions = vec![
            Session::new("2026-12-21", "Mithila", "Sajid", 45, "CLI | parser").unwrap(),
            Session::new("2026-12-21", "Sajid", "Mithila", 20, "Tests").unwrap(),
        ];
        let report = render_report(&sessions);
        assert!(report.contains("# Pair programming report"));
        assert!(report.contains("- Sessions: 2"));
        assert!(report.contains("- Total time: 1h 5m"));
        assert!(report.contains("| Mithila + Sajid | 2 | 65 |"));
        assert!(report.contains("CLI \\| parser"));
    }

    #[test]
    fn empty_report_and_list_are_friendly() {
        assert!(render_report(&[]).contains("No sessions logged yet."));
        assert_eq!(render_list(&[]), "No sessions logged yet.");
    }

    fn scratch_file(name: &str) -> std::path::PathBuf {
        let directory =
            std::env::temp_dir().join(format!("pairlog-unit-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        directory.join("sessions.tsv")
    }

    #[test]
    fn filtered_list_keeps_log_numbers() {
        let sessions = vec![
            Session::new("2026-12-19", "A", "B", 30, "First").unwrap(),
            Session::new("2026-12-20", "C", "D", 40, "Second").unwrap(),
            Session::new("2026-12-21", "A", "C", 20, "Third").unwrap(),
        ];
        let filter = SessionFilter {
            person: Some("a"),
            ..SessionFilter::default()
        };
        let rows = filter_numbered(&sessions, &filter);
        let numbers: Vec<usize> = rows.iter().map(|(number, _)| *number).collect();
        assert_eq!(numbers, vec![1, 3]);
        let list = render_list(&rows);
        assert!(list.starts_with("#  DATE"));
        assert!(list.contains("3  2026-12-21"));
    }

    #[test]
    fn delete_removes_one_row_and_keeps_the_rest() {
        let path = scratch_file("delete");
        let first = Session::new("2026-12-19", "A", "B", 30, "First").unwrap();
        let second = Session::new("2026-12-20", "C", "D", 40, "Second").unwrap();
        let third = Session::new("2026-12-21", "A", "C", 20, "Third").unwrap();
        save_sessions(&path, &[first.clone(), second.clone(), third.clone()]).unwrap();

        assert_eq!(delete_session(&path, 2, None).unwrap(), second);
        assert_eq!(load_sessions(&path).unwrap(), vec![first, third]);
        assert!(!path.with_file_name("sessions.tsv.tmp").exists());

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn update_replaces_one_row_and_guards_stale_views() {
        let path = scratch_file("update");
        let first = Session::new("2026-12-19", "A", "B", 30, "First").unwrap();
        let typo = Session::new("2026-12-20", "C", "D", 40, "Secnod").unwrap();
        let fixed = Session::new("2026-12-20", "C", "D", 45, "Second").unwrap();
        save_sessions(&path, &[first.clone(), typo.clone()]).unwrap();

        assert!(update_session(&path, 3, None, fixed.clone()).is_err());
        assert!(update_session(&path, 2, Some(&first), fixed.clone()).is_err());
        assert_eq!(
            update_session(&path, 2, Some(&typo), fixed.clone()).unwrap(),
            typo
        );
        assert_eq!(load_sessions(&path).unwrap(), vec![first, fixed]);

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn insert_puts_a_deleted_row_back_in_place() {
        let path = scratch_file("insert");
        let first = Session::new("2026-12-19", "A", "B", 30, "First").unwrap();
        let second = Session::new("2026-12-20", "C", "D", 40, "Second").unwrap();
        let third = Session::new("2026-12-21", "A", "C", 20, "Third").unwrap();
        save_sessions(&path, &[first.clone(), second.clone(), third.clone()]).unwrap();

        let removed = delete_session(&path, 2, None).unwrap();
        assert_eq!(insert_session(&path, 2, removed).unwrap(), 2);
        assert_eq!(
            load_sessions(&path).unwrap(),
            vec![first.clone(), second.clone(), third.clone()]
        );

        // Past the end appends rather than failing.
        let extra = Session::new("2026-12-22", "B", "D", 10, "Extra").unwrap();
        assert_eq!(insert_session(&path, 99, extra.clone()).unwrap(), 4);
        assert_eq!(load_sessions(&path).unwrap()[3], extra);

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn delete_rejects_bad_numbers_and_stale_rows() {
        let path = scratch_file("delete-guard");
        let only = Session::new("2026-12-19", "A", "B", 30, "Only").unwrap();
        let other = Session::new("2026-12-19", "A", "B", 30, "Other").unwrap();
        save_sessions(&path, std::slice::from_ref(&only)).unwrap();

        assert!(delete_session(&path, 0, None).is_err());
        assert!(delete_session(&path, 2, None).is_err());
        assert!(delete_session(&path, 1, Some(&other)).is_err());
        assert_eq!(load_sessions(&path).unwrap(), vec![only.clone()]);
        assert_eq!(delete_session(&path, 1, Some(&only)).unwrap(), only);
        assert!(load_sessions(&path).unwrap().is_empty());

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn append_adds_missing_trailing_newline_first() {
        let directory =
            std::env::temp_dir().join(format!("pairlog-unit-{}-newline", std::process::id()));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join("sessions.tsv");

        // A hand-edited file whose last row has no trailing newline.
        fs::write(
            &path,
            format!("{HEADER}\n2026-12-20\tA\tB\t30\tHand-edited row"),
        )
        .unwrap();

        let session = Session::new("2026-12-21", "C", "D", 15, "Appended row").unwrap();
        append_session(&path, &session).unwrap();

        let sessions = load_sessions(&path).unwrap();
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions[0].summary, "Hand-edited row");
        assert_eq!(sessions[1], session);

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn csv_quotes_and_guards_formulas() {
        let sessions = vec![
            Session::new(
                "2026-12-21",
                "Mithila",
                "Sajid",
                45,
                "Parser, tests and \"docs\"",
            )
            .unwrap(),
            Session::new("2026-12-21", "Sajid", "Mithila", 20, "=HYPERLINK(\"x\")").unwrap(),
            Session::new("2026-12-22", "Sajid", "Mithila", 10, "-1 bug left").unwrap(),
        ];
        let csv = render_csv(&sessions);
        let lines: Vec<&str> = csv.split("\r\n").collect();
        assert_eq!(lines[0], "date,driver,navigator,minutes,summary,tags");
        assert_eq!(
            lines[1],
            "2026-12-21,Mithila,Sajid,45,\"Parser, tests and \"\"docs\"\"\","
        );
        assert_eq!(
            lines[2],
            "2026-12-21,Sajid,Mithila,20,\"'=HYPERLINK(\"\"x\"\")\","
        );
        assert_eq!(lines[3], "2026-12-22,Sajid,Mithila,10,'-1 bug left,");
        assert_eq!(lines[4], "");
    }

    #[test]
    fn json_escapes_strings_and_keeps_numbers() {
        let sessions = vec![
            Session::new(
                "2026-12-21",
                "Mithila",
                "Sajid",
                45,
                "Fixed \"quotes\" and \\ paths",
            )
            .unwrap(),
            Session::new(
                "2026-12-22",
                "Sajid",
                "Mithila",
                20,
                "Line\u{2028}separator",
            )
            .unwrap(),
        ];
        let json = render_json(&sessions);
        assert!(json.starts_with("[\n  {\n    \"date\": \"2026-12-21\""));
        assert!(json.contains("\"minutes\": 45,"));
        assert!(json.contains("\"summary\": \"Fixed \\\"quotes\\\" and \\\\ paths\""));
        assert!(json.contains("Line\\u2028separator"));
        assert!(json.trim_end().ends_with(']'));
        assert_eq!(render_json(&[]), "[]\n");
    }

    #[test]
    fn lenient_load_skips_bad_rows_but_strict_load_refuses() {
        let path = scratch_file("lenient");
        fs::write(
            &path,
            format!(
                "{HEADER}\n2026-12-20\tA\tB\t30\tGood row\n2026-02-30\tA\tB\t30\tBad date\nnot a row\n2026-12-21\tC\tD\t15\tAlso good\n"
            ),
        )
        .unwrap();

        let (sessions, problems) = load_sessions_lenient(&path).unwrap();
        let summaries: Vec<&str> = sessions.iter().map(|s| s.summary.as_str()).collect();
        assert_eq!(summaries, vec!["Good row", "Also good"]);
        assert_eq!(problems.len(), 2);
        assert!(problems[0].ends_with(":3: invalid calendar date: 2026-02-30"));
        assert!(problems[1].contains(":4: expected 5 or 6 tab-separated fields"));

        let strict = load_sessions(&path).unwrap_err();
        assert!(strict.contains(":3:"));
        // Rewrites go through the strict loader, so the bad rows stay on disk.
        assert!(delete_session(&path, 1, None).is_err());
        assert!(fs::read_to_string(&path).unwrap().contains("not a row"));

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn tags_are_cleaned_round_trip_and_load_from_old_rows() {
        let session = Session::new("2026-12-21", "A", "B", 30, "Work")
            .unwrap()
            .with_tags(" UI, bugfix ,ui,,release-1 ")
            .unwrap();
        assert_eq!(session.tags, vec!["bugfix", "release-1", "ui"]);
        assert!(session.has_tag("UI"));
        assert!(!session.has_tag("u"));
        assert_eq!(Session::from_tsv(&session.to_tsv()).unwrap(), session);

        // A five-field row from before tags existed still loads, with no tags.
        let old = Session::from_tsv("2026-12-20\tA\tB\t30\tOld row").unwrap();
        assert!(old.tags.is_empty());

        let base = Session::new("2026-12-21", "A", "B", 30, "Work").unwrap();
        assert!(base.clone().with_tags("has space").is_err());
        assert!(base.clone().with_tags("emoji-\u{1f600}").is_err());
        assert!(base.clone().with_tags(&"x".repeat(25)).is_err());
        assert!(base.clone().with_tags("a,b,c,d,e,f").is_err());
        assert!(base.with_tags("a,b,c,d,e").is_ok());
    }

    #[test]
    fn tag_filter_report_and_exports_include_tags() {
        let sessions = vec![
            Session::new("2026-12-21", "A", "B", 30, "Fix parser")
                .unwrap()
                .with_tags("bugfix,cli")
                .unwrap(),
            Session::new("2026-12-21", "B", "A", 45, "New form")
                .unwrap()
                .with_tags("ui")
                .unwrap(),
            Session::new("2026-12-22", "A", "B", 15, "Untagged").unwrap(),
        ];
        let filter = SessionFilter::default().with_tag(Some("BugFix"));
        assert_eq!(filter_sessions(&sessions, &filter).len(), 1);
        let blank = SessionFilter::default().with_tag(Some(" "));
        assert_eq!(filter_sessions(&sessions, &blank).len(), 3);

        let report = render_report(&sessions);
        assert!(report.contains("## Tags"));
        assert!(report.contains("| ui | 1 | 45m |"));
        assert!(report.contains("| bugfix | 1 | 30m |"));
        assert!(!render_report(&sessions[2..]).contains("## Tags"));

        assert!(
            render_list(&filter_numbered(&sessions, &SessionFilter::default()))
                .contains("Fix parser #bugfix #cli")
        );
        assert!(render_csv(&sessions).contains(",Fix parser,\"bugfix,cli\"\r\n"));
        let json = render_json(&sessions);
        assert!(json.contains("\"tags\": [\"bugfix\", \"cli\"]"));
        assert!(json.contains("\"tags\": []"));
    }

    #[test]
    fn csv_export_imports_back_unchanged() {
        let sessions = vec![
            Session::new(
                "2026-12-21",
                "Mithila",
                "Sajid",
                45,
                "Parser, tests and \"docs\"",
            )
            .unwrap()
            .with_tags("cli,tests")
            .unwrap(),
            Session::new("2026-12-21", "Sajid", "Mithila", 20, "=SUM(A1)").unwrap(),
            Session::new("2026-12-22", "Sajid", "Mithila", 10, "-1 bug left").unwrap(),
        ];
        assert_eq!(
            parse_sessions_csv(&render_csv(&sessions)).unwrap(),
            sessions
        );
    }

    #[test]
    fn csv_import_takes_any_column_order_and_reports_every_bad_line() {
        let text = "\u{feff}Summary,Minutes,Navigator,Driver,Date\n\
                    \"Multi\nline? no\",30,B,A,2026-12-21\n\
                    Fine,15,D,C,2026-12-22\n";
        // A newline inside quotes is kept, then rejected by the normal
        // summary validation, with the line the row started on.
        let error = parse_sessions_csv(text).unwrap_err();
        assert!(error.contains("line 2: summary cannot contain tabs or newlines"));

        let text = "summary,minutes,navigator,driver,date\nFine,15,D,C,2026-12-22\r\n\nOK,5,B,A,2026-12-23";
        let sessions = parse_sessions_csv(text).unwrap();
        assert_eq!(sessions.len(), 2);
        assert_eq!(sessions[0].driver, "C");
        assert!(sessions[1].tags.is_empty());

        let bad =
            "date,driver,navigator,minutes,summary\n2026-02-30,A,B,5,x\n2026-12-21,A,B,lots,y\n";
        let error = parse_sessions_csv(bad).unwrap_err();
        assert!(error.contains("line 2: invalid calendar date"));
        assert!(error.contains("line 3: invalid minutes value"));

        assert!(parse_sessions_csv("date,driver,minutes,summary\n").is_err());
        assert!(parse_sessions_csv("").is_err());
        assert!(parse_sessions_csv("date\n\"open").is_err());
    }

    #[test]
    fn import_skips_sessions_already_in_the_log() {
        let path = scratch_file("import");
        let first = Session::new("2026-12-19", "A", "B", 30, "First").unwrap();
        let second = Session::new("2026-12-20", "C", "D", 40, "Second").unwrap();
        save_sessions(&path, std::slice::from_ref(&first)).unwrap();

        let incoming = vec![first.clone(), second.clone(), second.clone()];
        assert_eq!(import_sessions(&path, incoming).unwrap(), (1, 2));
        assert_eq!(load_sessions(&path).unwrap(), vec![first, second]);

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn streaks_count_consecutive_days_across_month_ends() {
        let on = |date: &str| Session::new(date, "A", "B", 10, "Work").unwrap();
        assert_eq!(longest_streak(&[]), 0);
        assert_eq!(
            longest_streak(&[
                on("2026-12-30"),
                on("2026-12-31"),
                on("2027-01-01"),
                on("2027-01-01")
            ]),
            3
        );
        assert_eq!(
            longest_streak(&[
                on("2026-11-30"),
                on("2026-12-01"),
                on("2026-12-05"),
                on("2026-12-06")
            ]),
            2
        );
    }

    #[test]
    fn stats_summarize_without_the_session_table() {
        let sessions = vec![
            Session::new("2026-12-19", "Mithila", "Sajid", 60, "One")
                .unwrap()
                .with_tags("ui")
                .unwrap(),
            Session::new("2026-12-20", "Sajid", "Mithila", 30, "Two").unwrap(),
            Session::new("2026-12-22", "Mithila", "Sajid", 15, "Three").unwrap(),
        ];
        let stats = render_stats(&sessions);
        assert!(stats.starts_with("3 sessions over 3 days, 2026-12-19 to 2026-12-22\n"));
        assert!(stats.contains("Total 1h 45m, average 35m, longest 1h"));
        assert!(stats.contains("Longest streak: 2 days in a row"));
        assert!(stats.contains("Mithila  drove  1h 15m  navigated     30m   71% driving"));
        assert!(stats.contains("Mithila + Sajid    3 sessions   1h 45m"));
        assert!(stats.contains("Top tags: #ui 1h"));
        assert!(!stats.contains("One"));
        assert_eq!(render_stats(&[]), "No sessions logged yet.");
    }

    #[test]
    fn report_shows_its_date_span_and_lists_sessions_oldest_first() {
        let sessions = vec![
            Session::new("2026-12-21", "A", "B", 30, "Logged first").unwrap(),
            Session::new("2026-12-19", "A", "B", 20, "Imported later").unwrap(),
            Session::new("2026-12-21", "B", "A", 10, "Same day, after").unwrap(),
        ];
        let report = render_report(&sessions);
        assert!(report.contains("- Sessions: 3\n- Dates: 2026-12-19 to 2026-12-21\n"));
        let imported = report.find("Imported later").unwrap();
        let first = report.find("Logged first").unwrap();
        let after = report.find("Same day, after").unwrap();
        assert!(imported < first && first < after);

        let one_day = render_report(&sessions[..1]);
        assert!(one_day.contains("- Date: 2026-12-21\n"));
    }

    #[test]
    fn formats_durations() {
        assert_eq!(format_duration(45), "45m");
        assert_eq!(format_duration(120), "2h");
        assert_eq!(format_duration(125), "2h 5m");
    }

    #[test]
    fn weeks_start_on_monday_across_month_and_year_ends() {
        assert_eq!(week_start("2026-12-21"), "2026-12-21"); // Monday
        assert_eq!(week_start("2026-12-27"), "2026-12-21"); // Sunday
        assert_eq!(week_start("2026-12-28"), "2026-12-28");
        assert_eq!(week_start("2027-01-01"), "2026-12-28"); // Friday, new year
        assert_eq!(week_start("2024-03-01"), "2024-02-26"); // leap year
        assert_eq!(week_start("1970-01-01"), "1969-12-29");
        for days in [-1_000, 0, 1, 20_000, 30_000] {
            let (year, month, day) = civil_from_days(days);
            assert_eq!(days_from_civil(year, month, day), days);
        }
    }

    #[test]
    fn report_shows_weekly_totals_only_across_weeks() {
        let one_week = vec![
            Session::new("2026-12-21", "A", "B", 30, "Monday").unwrap(),
            Session::new("2026-12-23", "B", "A", 45, "Wednesday").unwrap(),
        ];
        assert!(!render_report(&one_week).contains("## Weekly totals"));

        let mut two_weeks = one_week.clone();
        two_weeks.push(Session::new("2026-12-29", "A", "B", 60, "Next Tuesday").unwrap());
        let weeks = weekly_totals(&two_weeks);
        assert_eq!(weeks.len(), 2);
        assert_eq!(weeks[0].week_of, "2026-12-21");
        assert_eq!(weeks[0].sessions, 2);
        assert_eq!(weeks[0].minutes, 75);
        let report = render_report(&two_weeks);
        assert!(report.contains("## Weekly totals"));
        assert!(report.contains("| 2026-12-21 | 2 | 1h 15m |"));
        assert!(report.contains("| 2026-12-28 | 1 | 1h |"));
    }

    #[test]
    fn converts_days_since_epoch_to_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_000), (2024, 10, 4));
    }
}
