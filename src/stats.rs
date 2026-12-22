//! Totals computed from sessions: per pair, per person, per tag, per week, and streaks.

use std::collections::BTreeMap;

use crate::dates::{civil_from_days, days_from_civil, week_start};
use crate::session::Session;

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

/// The `count` weeks ending with the week that contains `last_day`, oldest
/// first, including weeks with no sessions (as zeros). Sessions outside that
/// window are left out. This is what a chart of recent weeks needs, where an
/// empty week should show as a gap rather than disappear.
pub fn recent_weeks(sessions: &[Session], last_day: &str, count: usize) -> Vec<WeekTotal> {
    let last_monday = week_start(last_day);
    let monday_days = |monday: &str| {
        days_from_civil(
            monday[0..4].parse().unwrap_or(1970),
            monday[5..7].parse().unwrap_or(1),
            monday[8..10].parse().unwrap_or(1),
        )
    };
    let last = monday_days(&last_monday);
    let totals = weekly_totals(sessions);
    (0..count as i64)
        .rev()
        .map(|weeks_back| {
            let (year, month, day) = civil_from_days(last - weeks_back * 7);
            let week_of = format!("{year:04}-{month:02}-{day:02}");
            totals
                .iter()
                .find(|week| week.week_of == week_of)
                .cloned()
                .unwrap_or(WeekTotal {
                    week_of,
                    sessions: 0,
                    minutes: 0,
                })
        })
        .collect()
}
