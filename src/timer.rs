//! A running timer for a session that's happening now: `pairlog start` when
//! the pair sits down, `pairlog stop` when they're done, and the session is
//! logged with the real length.
//!
//! The timer lives in a small file next to the log (`sessions.tsv.timer`), so
//! it survives closing the terminal or restarting the computer.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::session::Session;
use crate::store::append_session;

/// A session in progress.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timer {
    /// When it started, in seconds since 1970 (UTC).
    pub started_at: i64,
    pub driver: String,
    pub navigator: String,
    /// May be empty at the start; then it has to be given at stop.
    pub summary: String,
    /// Comma-separated, as typed.
    pub tags: String,
}

impl Timer {
    /// Minutes since the timer started, rounded to the nearest minute and at
    /// least 1.
    pub fn elapsed_minutes(&self, now: i64) -> i64 {
        ((now - self.started_at).max(0) + 30) / 60
    }

    /// The start time as local `YYYY-MM-DD` and `HH:MM`.
    pub fn local_start(&self) -> (String, String) {
        match chrono::DateTime::from_timestamp(self.started_at, 0) {
            Some(utc) => {
                let local = utc.with_timezone(&chrono::Local);
                (
                    local.format("%Y-%m-%d").to_string(),
                    local.format("%H:%M").to_string(),
                )
            }
            None => (crate::dates::today_local(), "??:??".to_string()),
        }
    }
}

/// Seconds since 1970, from the system clock.
pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// Where the running timer for the log at `path` is kept.
pub fn timer_path(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".timer");
    path.with_file_name(name)
}

/// The running timer, if there is one.
pub fn read_timer(path: &Path) -> Result<Option<Timer>, String> {
    let file = timer_path(path);
    let text = match fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("failed to read {}: {error}", file.display())),
    };
    let fields: Vec<&str> = text.trim_end_matches(['\n', '\r']).split('\t').collect();
    let broken = || {
        format!(
            "{} is damaged; delete it or run `pairlog stop --discard`",
            file.display()
        )
    };
    if fields.len() != 5 {
        return Err(broken());
    }
    Ok(Some(Timer {
        started_at: fields[0].parse().map_err(|_| broken())?,
        driver: fields[1].to_string(),
        navigator: fields[2].to_string(),
        summary: fields[3].to_string(),
        tags: fields[4].to_string(),
    }))
}

/// Start a timer. The names (and summary and tags, if given) are checked now,
/// so a typo shows up at the start, not an hour later. Only one timer can run
/// per log.
pub fn start_timer(path: &Path, timer: &Timer) -> Result<(), String> {
    if let Some(running) = read_timer(path)? {
        let (_, time) = running.local_start();
        return Err(format!(
            "a timer is already running for {} + {} since {time}; stop it first",
            running.driver, running.navigator
        ));
    }
    let (date, _) = timer.local_start();
    let summary = if timer.summary.trim().is_empty() {
        "(summary comes at stop)"
    } else {
        &timer.summary
    };
    let checked =
        Session::new(&date, &timer.driver, &timer.navigator, 1, summary)?.with_tags(&timer.tags)?;

    let file = timer_path(path);
    if let Some(parent) = file
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        fs::create_dir_all(parent)
            .map_err(|error| format!("failed to create {}: {error}", parent.display()))?;
    }
    let line = format!(
        "{}\t{}\t{}\t{}\t{}\n",
        timer.started_at,
        checked.driver,
        checked.navigator,
        timer.summary.trim(),
        checked.tags.join(",")
    );
    let mut temp = file.as_os_str().to_os_string();
    temp.push(".tmp");
    fs::write(&temp, line)
        .map_err(|error| format!("failed to write {}: {error}", file.display()))?;
    fs::rename(&temp, &file).map_err(|error| {
        let _ = fs::remove_file(&temp);
        format!("failed to write {}: {error}", file.display())
    })
}

/// Stop the running timer and log it as a session dated the day it started.
///
/// `summary` and `tags`, when given, replace what was set at the start. The
/// timer is only removed once the session is safely in the log.
pub fn stop_timer(
    path: &Path,
    now: i64,
    summary: Option<&str>,
    tags: Option<&str>,
) -> Result<Session, String> {
    let timer = read_timer(path)?.ok_or("no timer is running; start one with `pairlog start`")?;
    let summary = summary.unwrap_or(&timer.summary);
    if summary.trim().is_empty() {
        return Err("this timer has no summary yet; add one with --summary".to_string());
    }
    let minutes = timer.elapsed_minutes(now).max(1);
    if minutes > 1_440 {
        return Err(format!(
            "this timer has been running for over 24 hours ({}h); run `pairlog stop --discard` and add the session with `pairlog add`",
            minutes / 60
        ));
    }
    let (date, _) = timer.local_start();
    let session = Session::new(
        &date,
        &timer.driver,
        &timer.navigator,
        minutes as u32,
        summary,
    )?
    .with_tags(tags.unwrap_or(&timer.tags))?;
    append_session(path, &session)?;
    discard_timer(path)?;
    Ok(session)
}

/// Throw the running timer away without logging anything. Returns the timer
/// that was removed, or `None` if none was running.
pub fn discard_timer(path: &Path) -> Result<Option<Timer>, String> {
    let timer = read_timer(path).unwrap_or(None);
    let file = timer_path(path);
    match fs::remove_file(&file) {
        Ok(()) => Ok(timer),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("failed to remove {}: {error}", file.display())),
    }
}
