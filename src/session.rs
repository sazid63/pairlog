//! One pair-programming session: its fields, validation, tags, and TSV row format.

use crate::dates::validate_date;

/// Header written to new PairLog TSV files.
pub const HEADER: &str = "date\tdriver\tnavigator\tminutes\tsummary\ttags";

/// Header used before tags were added. Files with it still load, and rows
/// without a tags column are read as having no tags.
pub const LEGACY_HEADER: &str = "date\tdriver\tnavigator\tminutes\tsummary";

/// Most tags one session can carry.
pub const MAX_TAGS: usize = 5;

/// One completed pair-programming session.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Session {
    pub date: String,
    pub driver: String,
    pub navigator: String,
    pub minutes: u32,
    pub summary: String,
    /// Short lowercase labels such as `bugfix` or `pairlog-ui`, sorted.
    pub tags: Vec<String>,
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

    /// Whether `other` looks like the same session logged twice: same date,
    /// same two people (in either role), same length, and the same summary
    /// ignoring case and spacing. Tags don't count, since they're often added
    /// later.
    pub fn looks_like_repeat_of(&self, other: &Session) -> bool {
        let squash = |text: &str| {
            text.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        };
        self.date == other.date
            && self.minutes == other.minutes
            && self.pair_label().to_lowercase() == other.pair_label().to_lowercase()
            && squash(&self.summary) == squash(&other.summary)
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
