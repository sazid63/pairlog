//! Choosing which sessions to show: by person, date range, and tag.

use crate::dates::validate_date;
use crate::session::Session;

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

/// The 1-based number (as shown by `list`) of the first logged session that
/// `candidate` looks like a repeat of, if any. See
/// [`Session::looks_like_repeat_of`].
pub fn find_repeat(sessions: &[Session], candidate: &Session) -> Option<usize> {
    sessions
        .iter()
        .position(|logged| candidate.looks_like_repeat_of(logged))
        .map(|index| index + 1)
}
