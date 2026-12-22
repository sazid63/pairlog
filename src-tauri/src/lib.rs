use std::path::PathBuf;

use pairlog::{
    append_session, delete_session, discard_timer, filter_numbered, filter_sessions, find_repeat,
    import_sessions, init_file, insert_session, known_people, load_sessions_lenient, now_unix,
    parse_duration, parse_sessions_csv, read_timer, recent_weeks, render_csv, render_json,
    render_report, render_report_summary, restore_backup, start_timer, stop_timer, today_local,
    update_session, Session, SessionFilter, Timer,
};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

/// A session sent to the desktop UI.
#[derive(Debug, Serialize)]
struct SessionView {
    /// 1-based position in the log file, used to delete this row.
    number: usize,
    date: String,
    driver: String,
    navigator: String,
    minutes: u32,
    summary: String,
    tags: Vec<String>,
}

impl SessionView {
    fn new(number: usize, session: Session) -> Self {
        Self {
            number,
            date: session.date,
            driver: session.driver,
            navigator: session.navigator,
            minutes: session.minutes,
            summary: session.summary,
            tags: session.tags,
        }
    }
}

/// The log as the UI shows it: the rows that parsed, plus a note for each row
/// that didn't, so one bad line doesn't hide the whole log.
#[derive(Debug, Serialize)]
struct LogView {
    sessions: Vec<SessionView>,
    problems: Vec<String>,
}

/// Session fields as the UI sends them.
#[derive(Debug, Deserialize)]
struct SessionInput {
    date: String,
    driver: String,
    navigator: String,
    minutes: MinutesInput,
    summary: String,
    /// Comma-separated, as typed in the form. Missing means no tags.
    #[serde(default)]
    tags: Option<String>,
}

/// The form sends the length as typed (`1h30m`); rows already in the table
/// send their stored number of minutes.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum MinutesInput {
    Number(u32),
    Text(String),
}

impl MinutesInput {
    fn minutes(&self) -> Result<u32, String> {
        match self {
            Self::Number(minutes) => Ok(*minutes),
            Self::Text(text) => parse_duration(text),
        }
    }
}

impl SessionInput {
    fn into_session(self) -> Result<Session, String> {
        Session::new(
            &self.date,
            &self.driver,
            &self.navigator,
            self.minutes.minutes()?,
            &self.summary,
        )?
        .with_tags(self.tags.as_deref().unwrap_or(""))
    }
}

fn normalize_pair(pair: Option<String>) -> Option<String> {
    pair.map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn data_path(app: &AppHandle) -> Result<PathBuf, String> {
    let directory = app
        .path()
        .app_data_dir()
        .map_err(|error| format!("could not resolve the app data directory: {error}"))?;
    Ok(directory.join("sessions.tsv"))
}

#[tauri::command]
fn list_sessions(
    app: AppHandle,
    pair: Option<String>,
    since: Option<String>,
    until: Option<String>,
    tag: Option<String>,
) -> Result<LogView, String> {
    let path = data_path(&app)?;
    let (sessions, problems) = load_sessions_lenient(&path)?;
    let (pair, since, until) = (
        normalize_pair(pair),
        normalize_pair(since),
        normalize_pair(until),
    );
    let tag = normalize_pair(tag);
    let filter = SessionFilter::new(pair.as_deref(), since.as_deref(), until.as_deref())?
        .with_tag(tag.as_deref());
    Ok(LogView {
        sessions: filter_numbered(&sessions, &filter)
            .into_iter()
            .map(|(number, session)| SessionView::new(number, session))
            .collect(),
        problems,
    })
}

/// What the UI gets back after adding a session.
#[derive(Debug, Serialize)]
struct Added {
    session: SessionView,
    /// The number of an earlier session this one looks like a repeat of, so
    /// the UI can offer to take the new one back out.
    repeat_of: Option<usize>,
}

#[tauri::command]
fn add_session(app: AppHandle, session: SessionInput) -> Result<Added, String> {
    let session = session.into_session()?;
    let path = data_path(&app)?;
    let (logged, _) = load_sessions_lenient(&path)?;
    let repeat_of = find_repeat(&logged, &session);
    append_session(&path, &session)?;
    let number = load_sessions_lenient(&path)?.0.len();
    Ok(Added {
        session: SessionView::new(number, session),
        repeat_of,
    })
}

/// Delete one row. The UI sends the row's fields too, so a log that changed on
/// disk since the view was loaded is refused instead of losing the wrong row.
#[tauri::command]
fn remove_session(app: AppHandle, number: usize, session: SessionInput) -> Result<(), String> {
    let expected = session.into_session()?;
    let path = data_path(&app)?;
    delete_session(&path, number, Some(&expected))?;
    Ok(())
}

/// Undo a delete: put the session back where it was.
#[tauri::command]
fn restore_session(app: AppHandle, number: usize, session: SessionInput) -> Result<usize, String> {
    let session = session.into_session()?;
    let path = data_path(&app)?;
    insert_session(&path, number, session)
}

/// Replace one row. `original` is the row as the UI last saw it; the edit is
/// refused if the file changed on disk since then.
#[tauri::command]
fn edit_session(
    app: AppHandle,
    number: usize,
    original: SessionInput,
    updated: SessionInput,
) -> Result<SessionView, String> {
    let original = original.into_session()?;
    let updated = updated.into_session()?;
    let path = data_path(&app)?;
    update_session(&path, number, Some(&original), updated.clone())?;
    Ok(SessionView::new(number, updated))
}

/// What an import from the app did.
#[derive(Debug, Serialize)]
struct ImportResult {
    file_name: String,
    added: usize,
    skipped: usize,
}

/// Pick a CSV file with the system dialog and add its sessions, skipping ones
/// already logged. Returns `None` if the dialog was closed. Like the CLI, a
/// file with any bad row adds nothing and the error lists every bad line.
///
/// The dialog runs on the Rust side, so the page itself gets no file access
/// and no new permission is needed.
#[tauri::command]
async fn import_csv(app: AppHandle) -> Result<Option<ImportResult>, String> {
    let Some(picked) = app
        .dialog()
        .file()
        .set_title("Import sessions from CSV")
        .add_filter("CSV", &["csv"])
        .blocking_pick_file()
    else {
        return Ok(None);
    };
    let source = picked
        .into_path()
        .map_err(|error| format!("can't open that file: {error}"))?;
    let file_name = source
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| source.display().to_string());
    let text = std::fs::read_to_string(&source)
        .map_err(|error| format!("failed to read {file_name}: {error}"))?;
    let incoming = parse_sessions_csv(&text).map_err(|error| format!("{file_name}: {error}"))?;
    let (added, skipped) = import_sessions(&data_path(&app)?, incoming)?;
    Ok(Some(ImportResult {
        file_name,
        added,
        skipped,
    }))
}

/// Put back the log from before the last change (the same as `pairlog
/// undo`). Used to take back an import.
#[tauri::command]
fn undo_last_change(app: AppHandle) -> Result<usize, String> {
    Ok(restore_backup(&data_path(&app)?)?.0)
}

/// One bar of the weekly chart.
#[derive(Debug, Serialize)]
struct WeekView {
    week_of: String,
    sessions: usize,
    minutes: u32,
}

/// How many weeks the chart shows.
const CHART_WEEKS: usize = 12;

/// Totals for the last 12 weeks, empty weeks included, with the same
/// filters as the table. The last bar is this week, or the week of the
/// "until" date when one is set.
#[tauri::command]
fn weekly_chart(
    app: AppHandle,
    pair: Option<String>,
    since: Option<String>,
    until: Option<String>,
    tag: Option<String>,
) -> Result<Vec<WeekView>, String> {
    let path = data_path(&app)?;
    let (sessions, _problems) = load_sessions_lenient(&path)?;
    let (pair, since, until, tag) = (
        normalize_pair(pair),
        normalize_pair(since),
        normalize_pair(until),
        normalize_pair(tag),
    );
    let filter = SessionFilter::new(pair.as_deref(), since.as_deref(), until.as_deref())?
        .with_tag(tag.as_deref());
    let last_day = until.clone().unwrap_or_else(today_local);
    Ok(
        recent_weeks(&filter_sessions(&sessions, &filter), &last_day, CHART_WEEKS)
            .into_iter()
            .map(|week| WeekView {
                week_of: week.week_of,
                sessions: week.sessions,
                minutes: week.minutes,
            })
            .collect(),
    )
}

/// A running timer as the UI shows it. The UI counts the seconds itself from
/// `started_at`; the timer lives in a file next to the log, so one started
/// with `pairlog start` shows up here too.
#[derive(Debug, Serialize)]
struct TimerView {
    started_at: i64,
    driver: String,
    navigator: String,
    summary: String,
    tags: String,
}

impl From<Timer> for TimerView {
    fn from(timer: Timer) -> Self {
        Self {
            started_at: timer.started_at,
            driver: timer.driver,
            navigator: timer.navigator,
            summary: timer.summary,
            tags: timer.tags,
        }
    }
}

#[tauri::command]
fn timer_status(app: AppHandle) -> Result<Option<TimerView>, String> {
    Ok(read_timer(&data_path(&app)?)?.map(TimerView::from))
}

#[tauri::command]
fn timer_start(
    app: AppHandle,
    driver: String,
    navigator: String,
    summary: Option<String>,
    tags: Option<String>,
) -> Result<TimerView, String> {
    let path = data_path(&app)?;
    let timer = Timer {
        started_at: now_unix(),
        driver,
        navigator,
        summary: summary.unwrap_or_default(),
        tags: tags.unwrap_or_default(),
    };
    start_timer(&path, &timer)?;
    read_timer(&path)?
        .map(TimerView::from)
        .ok_or_else(|| "the timer didn't start".to_string())
}

/// Stop the timer and log the session. Empty `summary` or `tags` from the
/// form mean "keep what the timer has".
#[tauri::command]
fn timer_stop(
    app: AppHandle,
    summary: Option<String>,
    tags: Option<String>,
) -> Result<SessionView, String> {
    let path = data_path(&app)?;
    let summary = normalize_pair(summary);
    let tags = normalize_pair(tags);
    let session = stop_timer(&path, now_unix(), summary.as_deref(), tags.as_deref())?;
    let number = load_sessions_lenient(&path)?.0.len();
    Ok(SessionView::new(number, session))
}

#[tauri::command]
fn timer_discard(app: AppHandle) -> Result<(), String> {
    discard_timer(&data_path(&app)?)?;
    Ok(())
}

/// The report panel's text in the chosen format: `markdown`, `summary`
/// (Markdown without the per-session table), `csv`, or `json`.
#[tauri::command]
fn build_report(
    app: AppHandle,
    pair: Option<String>,
    since: Option<String>,
    until: Option<String>,
    format: Option<String>,
    tag: Option<String>,
) -> Result<String, String> {
    report_text(&app, pair, since, until, format.as_deref(), tag)
}

fn report_text(
    app: &AppHandle,
    pair: Option<String>,
    since: Option<String>,
    until: Option<String>,
    format: Option<&str>,
    tag: Option<String>,
) -> Result<String, String> {
    let render: fn(&[Session]) -> String = match format.unwrap_or("markdown") {
        "markdown" => render_report,
        "summary" => render_report_summary,
        "csv" => render_csv,
        "json" => render_json,
        other => return Err(format!("unknown report format: {other}")),
    };
    let path = data_path(app)?;
    let (sessions, _problems) = load_sessions_lenient(&path)?;
    let (pair, since, until) = (
        normalize_pair(pair),
        normalize_pair(since),
        normalize_pair(until),
    );
    let tag = normalize_pair(tag);
    let filter = SessionFilter::new(pair.as_deref(), since.as_deref(), until.as_deref())?
        .with_tag(tag.as_deref());
    Ok(render(&filter_sessions(&sessions, &filter)))
}

/// File name and extension the save dialog suggests for each format.
fn suggested_file(format: &str) -> (&'static str, &'static str, &'static str) {
    match format {
        "csv" => ("pairlog-sessions.csv", "CSV", "csv"),
        "json" => ("pairlog-sessions.json", "JSON", "json"),
        "summary" => ("pairlog-summary.md", "Markdown", "md"),
        _ => ("pairlog-report.md", "Markdown", "md"),
    }
}

/// Save the report panel's text to a file the user picks in the system save
/// dialog, with the same format and filters as the panel. Returns the saved
/// file's name, or `None` if the dialog was closed.
///
/// The dialog runs on the Rust side, so the page never gets file access. The
/// system dialog already asks before replacing a file. The text goes to a
/// temp file next to it first, so a failed save never leaves half a file.
#[tauri::command]
async fn save_report(
    app: AppHandle,
    pair: Option<String>,
    since: Option<String>,
    until: Option<String>,
    format: Option<String>,
    tag: Option<String>,
) -> Result<Option<String>, String> {
    let format = format.unwrap_or_else(|| "markdown".to_string());
    let text = report_text(&app, pair, since, until, Some(&format), tag)?;
    let (default_name, filter_name, extension) = suggested_file(&format);
    let Some(picked) = app
        .dialog()
        .file()
        .set_title("Save report")
        .set_file_name(default_name)
        .add_filter(filter_name, &[extension])
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let target = picked
        .into_path()
        .map_err(|error| format!("can't save there: {error}"))?;
    let mut temp_name = target.file_name().unwrap_or_default().to_os_string();
    temp_name.push(".pairlog-tmp");
    let temp = target.with_file_name(temp_name);
    std::fs::write(&temp, text).map_err(|error| format!("failed to save: {error}"))?;
    std::fs::rename(&temp, &target).map_err(|error| {
        let _ = std::fs::remove_file(&temp);
        format!("failed to save {}: {error}", target.display())
    })?;
    Ok(Some(
        target
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| target.display().to_string()),
    ))
}

/// Names already in the log, for the form's suggestions.
#[tauri::command]
fn people(app: AppHandle) -> Result<Vec<String>, String> {
    let path = data_path(&app)?;
    let (sessions, _problems) = load_sessions_lenient(&path)?;
    Ok(known_people(&sessions))
}

#[tauri::command]
fn data_file(app: AppHandle) -> Result<String, String> {
    Ok(data_path(&app)?.display().to_string())
}

/// Show the data file in the system file manager (Finder, Explorer, or the
/// Linux file manager), with the file selected. The backup and timer files
/// sit next to it. If nothing has been logged yet, the file is created first
/// so there's something to show.
///
/// Only this one fixed path is ever opened; the page can't pass a path.
#[tauri::command]
fn show_data_file(app: AppHandle) -> Result<(), String> {
    let path = data_path(&app)?;
    init_file(&path)?;
    app.opener()
        .reveal_item_in_dir(&path)
        .map_err(|error| format!("couldn't open the folder: {error}"))
}

/// Whether the form holds a session that hasn't been saved. The page keeps
/// this up to date; closing the window checks it.
#[derive(Default)]
struct UnsavedForm(AtomicBool);

#[tauri::command]
fn set_unsaved(unsaved: bool, form: State<'_, UnsavedForm>) {
    form.0.store(unsaved, Ordering::Relaxed);
}

/// Close the window even though the form isn't saved. The page calls this
/// only after the user picks "Close anyway".
#[tauri::command]
fn close_anyway(window: tauri::Window, form: State<'_, UnsavedForm>) -> Result<(), String> {
    form.0.store(false, Ordering::Relaxed);
    window.destroy().map_err(|error| error.to_string())
}

pub fn run() {
    tauri::Builder::default()
        .manage(UnsavedForm::default())
        // Closing with an unsaved session in the form asks first, in the page,
        // instead of losing what was typed.
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let unsaved = window.state::<UnsavedForm>().0.load(Ordering::Relaxed);
                if unsaved {
                    api.prevent_close();
                    let _ = window.emit("close-blocked", ());
                }
            }
        })
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        // Reopen at the size and place it was closed at. Only size, position,
        // and maximized are kept: restoring "hidden" or "no title bar" could
        // leave the window impossible to find.
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(
                    tauri_plugin_window_state::StateFlags::SIZE
                        | tauri_plugin_window_state::StateFlags::POSITION
                        | tauri_plugin_window_state::StateFlags::MAXIMIZED,
                )
                .build(),
        )
        .invoke_handler(tauri::generate_handler![
            list_sessions,
            add_session,
            remove_session,
            restore_session,
            edit_session,
            build_report,
            people,
            data_file,
            show_data_file,
            set_unsaved,
            close_anyway,
            weekly_chart,
            import_csv,
            save_report,
            undo_last_change,
            timer_status,
            timer_start,
            timer_stop,
            timer_discard
        ])
        .run(tauri::generate_context!())
        .expect("error while running PairLog");
}

#[cfg(test)]
mod tests {
    use super::{normalize_pair, suggested_file, SessionInput};

    #[test]
    fn save_dialog_suggests_a_name_that_matches_the_format() {
        assert_eq!(suggested_file("csv").0, "pairlog-sessions.csv");
        assert_eq!(suggested_file("json").2, "json");
        assert_eq!(suggested_file("summary").0, "pairlog-summary.md");
        assert_eq!(suggested_file("markdown").0, "pairlog-report.md");
    }

    #[test]
    fn the_form_can_send_a_typed_length_or_a_number() {
        let typed: SessionInput = serde_json::from_str(
            r#"{"date":"2026-12-22","driver":"Sajid","navigator":"Mithila","minutes":"1h30m","summary":"Timer"}"#,
        )
        .unwrap();
        assert_eq!(typed.into_session().unwrap().minutes, 90);

        let stored: SessionInput = serde_json::from_str(
            r#"{"date":"2026-12-22","driver":"Sajid","navigator":"Mithila","minutes":45,"summary":"Timer"}"#,
        )
        .unwrap();
        assert_eq!(stored.into_session().unwrap().minutes, 45);

        let bad: SessionInput = serde_json::from_str(
            r#"{"date":"2026-12-22","driver":"Sajid","navigator":"Mithila","minutes":"soon","summary":"Timer"}"#,
        )
        .unwrap();
        assert!(bad.into_session().unwrap_err().contains("1h30m"));
    }

    #[test]
    fn empty_filters_become_none() {
        assert_eq!(normalize_pair(None), None);
        assert_eq!(normalize_pair(Some("   ".to_string())), None);
        assert_eq!(
            normalize_pair(Some("  Mithila  ".to_string())),
            Some("Mithila".to_string())
        );
    }
}
