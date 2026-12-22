use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod color;
mod completions;

use pairlog::{
    append_session, delete_session, discard_timer, filter_numbered, filter_sessions, find_repeat,
    format_duration, import_sessions, init_file, load_sessions, load_sessions_lenient,
    new_sessions, now_unix, parse_duration, parse_sessions_csv, read_timer, render_csv,
    render_json, render_json_numbered, render_list, render_report, render_report_summary,
    render_stats, restore_backup, start_timer, stop_timer, today_local, update_session, Session,
    SessionFilter, Timer,
};

const USAGE: &str = "\
PairLog - a tiny pair-programming session logger

USAGE:
    pairlog [--file <path>] <command> [options]

COMMANDS:
    add       Log a completed pairing session
    start     Start a timer for a session that's starting now
    stop      Stop the timer and log the session with its real length
    list      Show logged sessions in a table, with their numbers
    edit      Change fields of a session by its number from `list`
    delete    Remove a session by its number from `list`
    report    Print a Markdown summary report
    stats     Print the headline numbers: totals, streak, driving balance, pairs
    export    Print or save sessions as CSV or JSON
    import    Add sessions from a CSV file (skips ones already logged)
    undo      Undo the last add, edit, delete, or import (run again to redo)
    init      Create the data file without adding a session
    help      Show this help, or `pairlog help <command>` for one command
    completions  Print a tab-completion script for bash, zsh, or fish

OPTIONS:
    Every option that takes a value also accepts --option=value.
    --file <path>        Data file to use (default: .pairlog/sessions.tsv, or $PAIRLOG_FILE)
    -h, --help           Show help
    -V, --version        Show version

ADD OPTIONS:
    --driver <name>      Person at the keyboard (required)
    --navigator <name>   Person reviewing and guiding (required)
    --minutes <length>   Session length: 45, 45m, 1h30m, 1.5h, or 1:30, up to 24h (required)
    --summary <text>     What the pair worked on (required)
    --tags <a,b>         Optional comma-separated tags, e.g. \"bugfix,ui\" (up to 5)
    --date <YYYY-MM-DD>  Session date, or `today` / `yesterday` (default: today, local time)

EDIT OPTIONS:
    pairlog edit <number> [--driver ..] [--navigator ..] [--minutes ..] [--summary ..] [--date ..] [--tags ..]
                         Only the options you pass are changed

DELETE:
    pairlog delete <number>   Remove session <number> as shown by `list`

EXPORT OPTIONS:
    --format <csv|json>  Output format (required)
    --output <path>      Write to this file instead of printing (won't overwrite without --force)
    --force              Allow --output to replace an existing file
    Also takes --pair, --since, --until, and --tag.

TIMER:
    pairlog start --driver <name> --navigator <name> [--summary ..] [--tags ..]
                         Start timing a session (one at a time). Running `start` again shows it.
    pairlog stop [--summary ..] [--tags ..]
                         Log it, dated the day it started. --summary is needed if start had none.
    pairlog stop --discard
                         Throw the timer away without logging anything.

UNDO:
    pairlog undo         Put back the log from before the last add, edit, delete, or import.
                         Only one step is kept; running undo again redoes it.

IMPORT:
    pairlog import <file.csv> [--dry-run]
                         Needs columns date, driver, navigator, minutes, summary
                         (tags optional, any order). Nothing is added if any row is bad.

LIST / REPORT / STATS OPTIONS:
    --pair <name>        Only include sessions involving this name or partial name (case-insensitive)
    --since <YYYY-MM-DD> Only include sessions on or after this date
    --until <YYYY-MM-DD> Only include sessions on or before this date
    --tag <tag>          Only include sessions with this tag
    --summary-only       (report only) Leave out the table of every session
    --json               (list only) Print the rows as JSON, each with its \"number\" for edit/delete

EXAMPLES:
    pairlog add --driver \"Mithila Islam\" --navigator \"Sajid Hossain\" --minutes 45 --summary \"Built the CLI\"
    pairlog list --pair Mithila
    pairlog edit 3 --minutes 50
    pairlog add --driver Sajid --navigator Mithila --minutes 30 --summary \"Fixed export\" --tags bugfix,cli
    pairlog report --tag bugfix
    pairlog stats --since 2026-12-01
    pairlog delete 3
    pairlog report --file examples/sessions.tsv
    pairlog report --since 2026-12-01 --until 2026-12-31
    pairlog export --format csv --output december.csv --since 2026-12-01

Run `pairlog help <command>` (or `pairlog <command> --help`) for one command's options.
";

// No line-continuation backslash here: it would strip the first indent.
const FILTER_OPTIONS: &str = "    --pair <name>        Only sessions involving this name or part of a name (case-insensitive)
    --since <YYYY-MM-DD> Only sessions on or after this date
    --until <YYYY-MM-DD> Only sessions on or before this date
    --tag <tag>          Only sessions with this tag";

/// Detailed help for one command: `pairlog help add` or `pairlog add --help`.
fn command_help(command: &str) -> Option<String> {
    let text = match command {
        "add" => "\
pairlog add --driver <name> --navigator <name> --minutes <length> --summary <text> [options]

Log a pairing session that already happened.

    --driver <name>      Person at the keyboard (required)
    --navigator <name>   Person reviewing and guiding (required)
    --minutes <length>   45, 45m, 1h30m, 1.5h, or 1:30, up to 24h (required)
    --summary <text>     What the pair worked on, up to 280 characters (required)
    --tags <a,b>         Up to 5 comma-separated tags, e.g. bugfix,ui
    --date <date>        YYYY-MM-DD, `today`, or `yesterday` (default: today, local time)

If the new session matches one already logged (same date, pair, length, and
summary), you'll get a note so you can `pairlog undo` it.

Example:
    pairlog add --driver Sajid --navigator Mithila --minutes 1h15m --summary \"Fixed export\" --tags bugfix"
            .to_string(),
        "start" => "\
pairlog start --driver <name> --navigator <name> [--summary <text>] [--tags <a,b>]
pairlog start

Start timing a session that's beginning now. Names and tags are checked
right away; the summary can wait until `stop`. One timer runs at a time.
With no options, shows the running timer and how long it's been going."
            .to_string(),
        "stop" => "\
pairlog stop [--summary <text>] [--tags <a,b>]
pairlog stop --discard

Stop the timer and log the session with its real length, dated the day it
started. --summary and --tags replace what was given at start; --summary
is required if start had none. --discard throws the timer away."
            .to_string(),
        "list" => format!(
            "\
pairlog list [filters] [--json]

Show logged sessions in a table. The # column is the number that `edit`
and `delete` take, and it stays the same when filters hide other rows.

{FILTER_OPTIONS}
    --json               Print the rows as JSON, each with its \"number\""
        ),
        "edit" => "\
pairlog edit <number> [--driver ..] [--navigator ..] [--minutes ..] [--summary ..] [--date ..] [--tags ..]

Change one session. Only the options you pass change; the rest stay as
they are. `--tags \"\"` clears the tags. Find the number with `pairlog list`.

Example:
    pairlog edit 3 --minutes 50 --tags bugfix,cli"
            .to_string(),
        "delete" => "\
pairlog delete <number>

Remove one session, by the number `pairlog list` shows. `pairlog undo`
brings it back."
            .to_string(),
        "report" => format!(
            "\
pairlog report [filters] [--summary-only]

Print a Markdown report: totals, pairs, driving balance, tags, weekly
totals, and every session oldest first.

{FILTER_OPTIONS}
    --summary-only       Leave out the table of every session; keep the totals"
        ),
        "stats" => format!(
            "\
pairlog stats [filters]

Print the headline numbers: sessions, time, days, longest streak, driving
balance, and time per pair.

{FILTER_OPTIONS}"
        ),
        "export" => format!(
            "\
pairlog export --format <csv|json> [--output <path> [--force]] [filters]

Print sessions as CSV or JSON, or save them to a file. --output won't
replace an existing file unless you add --force. CSV cells that a
spreadsheet would run as a formula start with a quote.

{FILTER_OPTIONS}"
        ),
        "import" => "\
pairlog import <file.csv> [--dry-run]

Add sessions from a CSV file. The header must name date, driver,
navigator, minutes, and summary (tags is optional, any order). Sessions
already in the log are skipped. If any row is bad, nothing is added and
every bad line is listed. --dry-run shows what would happen."
            .to_string(),
        "undo" => "\
pairlog undo

Put back the log from before the last add, edit, delete, import, or stop.
Only one step is kept, and running undo again redoes it."
            .to_string(),
        "init" => "\
pairlog init

Create the data file with its header, without adding a session. Does
nothing if the file already has data."
            .to_string(),
        "completions" => "\
pairlog completions <bash|zsh|fish>

Print a script that makes Tab complete pairlog's commands and options.

    bash:  eval \"$(pairlog completions bash)\"     (add it to ~/.bashrc)
    zsh:   source <(pairlog completions zsh)       (add it to ~/.zshrc)
    fish:  pairlog completions fish > ~/.config/fish/completions/pairlog.fish"
            .to_string(),
        "help" => "\
pairlog help [command]

Show the overview, or the details for one command."
            .to_string(),
        _ => return None,
    };
    Some(format!(
        "{text}\n\nEvery command also takes --file <path> (default: .pairlog/sessions.tsv, or $PAIRLOG_FILE)."
    ))
}

fn help_text(topic: Option<&str>) -> Result<String, CliError> {
    match topic {
        None => Ok(USAGE.trim_end().to_string()),
        Some(name) => command_help(name).ok_or_else(|| {
            CliError::Usage(format!(
                "there's no command called {name:?}; `pairlog help` lists them"
            ))
        }),
    }
}

enum CliError {
    Usage(String),
    Runtime(String),
}

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(output) => {
            println!("{output}");
            ExitCode::SUCCESS
        }
        Err(CliError::Usage(message)) => {
            eprintln!(
                "{} {message}\n\nRun `pairlog --help` for usage.",
                color::error_label(color::stderr_enabled())
            );
            ExitCode::from(2)
        }
        Err(CliError::Runtime(message)) => {
            eprintln!("{} {message}", color::error_label(color::stderr_enabled()));
            ExitCode::from(1)
        }
    }
}

/// Options that take a value, as `--name value` or `--name=value`.
const VALUE_FLAGS: &[&str] = &[
    "--file",
    "--driver",
    "--navigator",
    "--minutes",
    "--summary",
    "--date",
    "--tags",
    "--pair",
    "--since",
    "--until",
    "--tag",
    "--format",
    "--output",
];

/// Split `--name=value` into `--name` and `value` for options that take a
/// value, and flag where `-h`/`--help` appears as an option rather than as some
/// option's value (so `--summary --help` logs a summary instead of printing
/// help). Values are never split, so `--summary "a=b"` stays intact.
fn normalize_args(args: Vec<String>) -> (Vec<String>, bool) {
    let mut normalized = Vec::with_capacity(args.len());
    let mut wants_help = false;
    let mut expecting_value = false;
    for argument in args {
        if expecting_value {
            normalized.push(argument);
            expecting_value = false;
            continue;
        }
        if let Some((name, value)) = argument.split_once('=') {
            if VALUE_FLAGS.contains(&name) {
                normalized.push(name.to_string());
                normalized.push(value.to_string());
                continue;
            }
        }
        if argument == "-h" || argument == "--help" {
            wants_help = true;
        }
        expecting_value = VALUE_FLAGS.contains(&argument.as_str());
        normalized.push(argument);
    }
    (normalized, wants_help)
}

fn run(args: Vec<String>) -> Result<String, CliError> {
    if args.is_empty() {
        return Err(CliError::Usage("missing command".to_string()));
    }
    let (args, wants_help) = normalize_args(args);
    if args.len() == 1 && (args[0] == "-V" || args[0] == "--version") {
        return Ok(format!("pairlog {}", env!("CARGO_PKG_VERSION")));
    }

    let mut file: Option<PathBuf> = None;
    let mut positional: Vec<String> = Vec::new();
    let mut index = 0;
    while index < args.len() {
        if args[index] == "--file" {
            let value = args
                .get(index + 1)
                .ok_or_else(|| CliError::Usage("--file requires a path".to_string()))?;
            file = Some(PathBuf::from(value));
            index += 2;
        } else if VALUE_FLAGS.contains(&args[index].as_str()) {
            // Keep another option's value with it, even if the value is "--file".
            positional.push(args[index].clone());
            if let Some(value) = args.get(index + 1) {
                positional.push(value.clone());
            }
            index += 2;
        } else {
            positional.push(args[index].clone());
            index += 1;
        }
    }

    if wants_help {
        // `pairlog add --help` shows add's help; `pairlog --help` the overview.
        let topic = positional.iter().find(|arg| !arg.starts_with('-'));
        return match topic.map(String::as_str) {
            Some(name) if command_help(name).is_some() => help_text(Some(name)),
            _ => help_text(None),
        };
    }

    let command = positional
        .first()
        .ok_or_else(|| CliError::Usage("missing command".to_string()))?
        .as_str();
    let options = &positional[1..];
    let path = file
        .or_else(|| env::var_os("PAIRLOG_FILE").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from(".pairlog/sessions.tsv"));

    match command {
        "help" => match options {
            [] => help_text(None),
            [topic] => help_text(Some(topic)),
            [_, extra, ..] => Err(CliError::Usage(format!(
                "unexpected argument for help: {extra}"
            ))),
        },
        "init" => command_init(options, &path),
        "add" => command_add(options, &path),
        "start" => command_start(options, &path),
        "stop" => command_stop(options, &path),
        "edit" => command_edit(options, &path),
        "delete" => command_delete(options, &path),
        "list" => command_view(options, &path, View::List),
        "report" => command_view(options, &path, View::Report),
        "stats" => command_view(options, &path, View::Stats),
        "export" => command_export(options, &path),
        "import" => command_import(options, &path),
        "undo" => command_undo(options, &path),
        "completions" => match options {
            [shell] => completions::script(shell).ok_or_else(|| {
                CliError::Usage(format!(
                    "no completions for {shell:?}; pick one of: {}",
                    completions::SHELLS.join(", ")
                ))
            }),
            _ => Err(CliError::Usage(format!(
                "completions needs one shell: {}",
                completions::SHELLS.join(", ")
            ))),
        },
        other => Err(CliError::Usage(format!("unknown command: {other}"))),
    }
}

fn command_start(options: &[String], path: &Path) -> Result<String, CliError> {
    let mut driver = None;
    let mut navigator = None;
    let mut summary = None;
    let mut tags = None;
    let mut index = 0;
    while index < options.len() {
        match options[index].as_str() {
            "--driver" => driver = Some(take_option(options, &mut index, "--driver")?),
            "--navigator" => navigator = Some(take_option(options, &mut index, "--navigator")?),
            "--summary" => summary = Some(take_option(options, &mut index, "--summary")?),
            "--tags" => tags = Some(take_option(options, &mut index, "--tags")?),
            other => {
                return Err(CliError::Usage(format!(
                    "unknown option for start: {other}"
                )))
            }
        }
    }

    let now = now_unix();
    if driver.is_none() && navigator.is_none() {
        if let Some(running) = read_timer(path).map_err(CliError::Runtime)? {
            let (_, time) = running.local_start();
            return Ok(format!(
                "Timer running since {time} ({}) for {} (driver) + {} (navigator). Run `pairlog stop` when you're done.",
                format_duration(running.elapsed_minutes(now).max(1) as u32),
                running.driver,
                running.navigator
            ));
        }
    }
    let timer = Timer {
        started_at: now,
        driver: driver
            .ok_or_else(|| CliError::Usage("start requires --driver".to_string()))?
            .to_string(),
        navigator: navigator
            .ok_or_else(|| CliError::Usage("start requires --navigator".to_string()))?
            .to_string(),
        summary: summary.unwrap_or("").to_string(),
        tags: tags.unwrap_or("").to_string(),
    };
    start_timer(path, &timer).map_err(CliError::Runtime)?;
    let (_, time) = timer.local_start();
    Ok(format!(
        "Timer started at {time} for {} (driver) + {} (navigator). Run `pairlog stop` when you're done.",
        timer.driver.trim(),
        timer.navigator.trim()
    ))
}

fn command_stop(options: &[String], path: &Path) -> Result<String, CliError> {
    let mut summary = None;
    let mut tags = None;
    let mut discard = false;
    let mut index = 0;
    while index < options.len() {
        match options[index].as_str() {
            "--summary" => summary = Some(take_option(options, &mut index, "--summary")?),
            "--tags" => tags = Some(take_option(options, &mut index, "--tags")?),
            "--discard" => {
                discard = true;
                index += 1;
            }
            other => return Err(CliError::Usage(format!("unknown option for stop: {other}"))),
        }
    }
    if discard {
        return match discard_timer(path).map_err(CliError::Runtime)? {
            Some(timer) => Ok(format!(
                "Discarded the timer for {} + {}. Nothing was logged.",
                timer.driver, timer.navigator
            )),
            None => Ok("No timer was running.".to_string()),
        };
    }
    let session = stop_timer(path, now_unix(), summary, tags).map_err(CliError::Runtime)?;
    Ok(format!(
        "Logged {} session on {}: {} (driver) + {} (navigator).",
        format_duration(session.minutes),
        session.date,
        session.driver,
        session.navigator
    ))
}

fn command_undo(options: &[String], path: &Path) -> Result<String, CliError> {
    if let Some(extra) = options.first() {
        return Err(CliError::Usage(format!(
            "unexpected argument for undo: {extra}"
        )));
    }
    let (now, before) = restore_backup(path).map_err(CliError::Runtime)?;
    Ok(format!(
        "Undid the last change: the log now has {now} {} (it had {before}). Run `pairlog undo` again to redo it.",
        plural(now)
    ))
}

fn command_init(options: &[String], path: &Path) -> Result<String, CliError> {
    if let Some(extra) = options.first() {
        return Err(CliError::Usage(format!(
            "unexpected argument for init: {extra}"
        )));
    }
    let created = init_file(path).map_err(CliError::Runtime)?;
    if created {
        Ok(format!("Initialized {}", path.display()))
    } else {
        Ok(format!("Already initialized: {}", path.display()))
    }
}

fn command_add(options: &[String], path: &Path) -> Result<String, CliError> {
    let mut driver = None;
    let mut navigator = None;
    let mut minutes_raw = None;
    let mut summary = None;
    let mut date = None;
    let mut tags = None;

    let mut index = 0;
    while index < options.len() {
        match options[index].as_str() {
            "--driver" => driver = Some(take_option(options, &mut index, "--driver")?),
            "--navigator" => navigator = Some(take_option(options, &mut index, "--navigator")?),
            "--minutes" => minutes_raw = Some(take_option(options, &mut index, "--minutes")?),
            "--summary" => summary = Some(take_option(options, &mut index, "--summary")?),
            "--date" => date = Some(take_option(options, &mut index, "--date")?),
            "--tags" => tags = Some(take_option(options, &mut index, "--tags")?),
            other => return Err(CliError::Usage(format!("unknown option for add: {other}"))),
        }
    }

    let driver = driver.ok_or_else(|| CliError::Usage("add requires --driver".to_string()))?;
    let navigator =
        navigator.ok_or_else(|| CliError::Usage("add requires --navigator".to_string()))?;
    let minutes_raw =
        minutes_raw.ok_or_else(|| CliError::Usage("add requires --minutes".to_string()))?;
    let summary = summary.ok_or_else(|| CliError::Usage("add requires --summary".to_string()))?;

    let minutes = parse_duration(minutes_raw)
        .map_err(|error| CliError::Usage(format!("--minutes: {error}")))?;
    let date = resolve_date(date);
    let session = Session::new(&date, driver, navigator, minutes, summary)
        .and_then(|session| session.with_tags(tags.unwrap_or("")))
        .map_err(CliError::Usage)?;
    // Checked before adding, so the new row can't match itself. A log with
    // broken rows still gets the check on the rows that do parse.
    let repeat_of = load_sessions_lenient(path)
        .ok()
        .and_then(|(sessions, _)| find_repeat(&sessions, &session));
    append_session(path, &session).map_err(CliError::Runtime)?;

    let mut message = format!(
        "Logged {} session on {}: {} (driver) + {} (navigator).",
        format_duration(session.minutes),
        session.date,
        session.driver,
        session.navigator
    );
    if let Some(number) = repeat_of {
        message.push_str(&color::notes(&format!(
            "\nNote: this looks like a repeat of session #{number} (same date, pair, length, and summary). If it was a mistake, run `pairlog undo`."
        ), color::stdout_enabled()));
    }
    Ok(message)
}

fn command_edit(options: &[String], path: &Path) -> Result<String, CliError> {
    let raw = options
        .first()
        .filter(|value| !value.starts_with("--"))
        .ok_or_else(|| CliError::Usage("edit requires a session number".to_string()))?;
    let number = parse_number(raw)?;

    let mut driver = None;
    let mut navigator = None;
    let mut minutes_raw = None;
    let mut summary = None;
    let mut date = None;
    let mut tags = None;
    let rest = &options[1..];
    let mut index = 0;
    while index < rest.len() {
        match rest[index].as_str() {
            "--driver" => driver = Some(take_option(rest, &mut index, "--driver")?),
            "--navigator" => navigator = Some(take_option(rest, &mut index, "--navigator")?),
            "--minutes" => minutes_raw = Some(take_option(rest, &mut index, "--minutes")?),
            "--summary" => summary = Some(take_option(rest, &mut index, "--summary")?),
            "--date" => date = Some(take_option(rest, &mut index, "--date")?),
            "--tags" => tags = Some(take_option(rest, &mut index, "--tags")?),
            other => return Err(CliError::Usage(format!("unknown option for edit: {other}"))),
        }
    }
    if driver.is_none()
        && navigator.is_none()
        && minutes_raw.is_none()
        && summary.is_none()
        && date.is_none()
        && tags.is_none()
    {
        return Err(CliError::Usage(
            "edit needs at least one of --driver, --navigator, --minutes, --summary, --date, --tags"
                .to_string(),
        ));
    }

    let sessions = load_sessions(path).map_err(CliError::Runtime)?;
    let current = sessions
        .get(number.wrapping_sub(1))
        .ok_or_else(|| {
            CliError::Runtime(format!(
                "there is no session #{number}; the log has {} sessions",
                sessions.len()
            ))
        })?
        .clone();
    let minutes = match minutes_raw {
        Some(raw) => {
            parse_duration(raw).map_err(|error| CliError::Usage(format!("--minutes: {error}")))?
        }
        None => current.minutes,
    };
    let date = date.map(|value| resolve_date(Some(value)));
    let updated = Session::new(
        date.as_deref().unwrap_or(&current.date),
        driver.unwrap_or(&current.driver),
        navigator.unwrap_or(&current.navigator),
        minutes,
        summary.unwrap_or(&current.summary),
    )
    .and_then(|session| match tags {
        Some(tags) => session.with_tags(tags),
        None => Ok(Session {
            tags: current.tags.clone(),
            ..session
        }),
    })
    .map_err(CliError::Usage)?;
    update_session(path, number, Some(&current), updated.clone()).map_err(CliError::Runtime)?;

    Ok(format!(
        "Updated session #{number}: {} on {}, {} (driver) + {} (navigator).",
        format_duration(updated.minutes),
        updated.date,
        updated.driver,
        updated.navigator
    ))
}

fn parse_number(raw: &str) -> Result<usize, CliError> {
    raw.parse::<usize>().map_err(|_| {
        CliError::Usage(format!(
            "session number must be a positive whole number, got {raw:?}"
        ))
    })
}

fn command_delete(options: &[String], path: &Path) -> Result<String, CliError> {
    let raw = match options {
        [number] => number,
        [] => {
            return Err(CliError::Usage(
                "delete requires a session number".to_string(),
            ))
        }
        [_, extra, ..] => {
            return Err(CliError::Usage(format!(
                "unexpected argument for delete: {extra}"
            )))
        }
    };
    let number = parse_number(raw)?;
    let removed = delete_session(path, number, None).map_err(CliError::Runtime)?;
    Ok(format!(
        "Deleted session #{number}: {} on {}, {} (driver) + {} (navigator).",
        format_duration(removed.minutes),
        removed.date,
        removed.driver,
        removed.navigator
    ))
}

/// Turn a `--date` value into `YYYY-MM-DD`. Accepts `today` and `yesterday` in
/// local time; anything else is passed through for `Session::new` to validate.
fn resolve_date(raw: Option<&str>) -> String {
    match raw
        .map(|value| value.trim().to_ascii_lowercase())
        .as_deref()
    {
        None | Some("today") => today_local(),
        Some("yesterday") => pairlog::yesterday_local(),
        Some(_) => raw.unwrap_or_default().trim().to_string(),
    }
}

#[derive(Clone, Copy)]
enum View {
    List,
    Report,
    Stats,
}

fn command_view(options: &[String], path: &Path, view: View) -> Result<String, CliError> {
    let mut pair = None;
    let mut since = None;
    let mut until = None;
    let mut tag = None;
    let mut json = false;
    let mut summary_only = false;
    let mut index = 0;
    while index < options.len() {
        match options[index].as_str() {
            "--pair" => pair = Some(take_option(options, &mut index, "--pair")?),
            "--since" => since = Some(take_option(options, &mut index, "--since")?),
            "--until" => until = Some(take_option(options, &mut index, "--until")?),
            "--tag" => tag = Some(take_option(options, &mut index, "--tag")?),
            "--json" if matches!(view, View::List) => {
                json = true;
                index += 1;
            }
            "--summary-only" if matches!(view, View::Report) => {
                summary_only = true;
                index += 1;
            }
            other => {
                return Err(CliError::Usage(format!(
                    "unknown option for list/report/stats: {other}"
                )))
            }
        }
    }

    let filter = SessionFilter::new(pair, since, until)
        .map_err(CliError::Usage)?
        .with_tag(tag);
    let sessions = load_readable(path)?;
    Ok(match view {
        View::List if json => render_json_numbered(&filter_numbered(&sessions, &filter))
            .trim_end()
            .to_string(),
        View::List => color::list(
            &render_list(&filter_numbered(&sessions, &filter)),
            color::stdout_enabled(),
        ),
        // Markdown is often piped into a file, so it never gets color.
        View::Report if summary_only => render_report_summary(&filter_sessions(&sessions, &filter)),
        View::Report => render_report(&filter_sessions(&sessions, &filter)),
        View::Stats => color::stats(
            &render_stats(&filter_sessions(&sessions, &filter)),
            color::stdout_enabled(),
        ),
    })
}

fn command_export(options: &[String], path: &Path) -> Result<String, CliError> {
    let mut format = None;
    let mut output = None;
    let mut force = false;
    let mut pair = None;
    let mut since = None;
    let mut until = None;
    let mut tag = None;
    let mut index = 0;
    while index < options.len() {
        match options[index].as_str() {
            "--format" => format = Some(take_option(options, &mut index, "--format")?),
            "--output" => output = Some(take_option(options, &mut index, "--output")?),
            "--force" => {
                force = true;
                index += 1;
            }
            "--pair" => pair = Some(take_option(options, &mut index, "--pair")?),
            "--since" => since = Some(take_option(options, &mut index, "--since")?),
            "--until" => until = Some(take_option(options, &mut index, "--until")?),
            "--tag" => tag = Some(take_option(options, &mut index, "--tag")?),
            other => {
                return Err(CliError::Usage(format!(
                    "unknown option for export: {other}"
                )))
            }
        }
    }

    let render: fn(&[Session]) -> String = match format {
        Some("csv") => render_csv,
        Some("json") => render_json,
        Some(other) => {
            return Err(CliError::Usage(format!(
                "--format must be csv or json, got {other:?}"
            )))
        }
        None => return Err(CliError::Usage("export requires --format".to_string())),
    };
    let filter = SessionFilter::new(pair, since, until)
        .map_err(CliError::Usage)?
        .with_tag(tag);
    let sessions = filter_sessions(&load_readable(path)?, &filter);
    let text = render(&sessions);

    let Some(output) = output else {
        return Ok(text.trim_end().to_string());
    };
    let output = Path::new(output);
    let same_file = output == path
        || matches!(
            (std::fs::canonicalize(output), std::fs::canonicalize(path)),
            (Ok(left), Ok(right)) if left == right
        );
    if same_file {
        return Err(CliError::Usage(
            "--output can't be the PairLog data file itself".to_string(),
        ));
    }
    if output.exists() && !force {
        return Err(CliError::Runtime(format!(
            "{} already exists; pass --force to replace it",
            output.display()
        )));
    }
    std::fs::write(output, text).map_err(|error| {
        CliError::Runtime(format!("failed to write {}: {error}", output.display()))
    })?;
    Ok(format!(
        "Exported {} {} to {}",
        sessions.len(),
        if sessions.len() == 1 {
            "session"
        } else {
            "sessions"
        },
        output.display()
    ))
}

fn command_import(options: &[String], path: &Path) -> Result<String, CliError> {
    let mut source = None;
    let mut dry_run = false;
    for option in options {
        match option.as_str() {
            "--dry-run" => dry_run = true,
            flag if flag.starts_with("--") => {
                return Err(CliError::Usage(format!(
                    "unknown option for import: {flag}"
                )))
            }
            file if source.is_none() => source = Some(file),
            extra => {
                return Err(CliError::Usage(format!(
                    "unexpected argument for import: {extra}"
                )))
            }
        }
    }
    let source =
        Path::new(source.ok_or_else(|| CliError::Usage("import requires a CSV file".to_string()))?);
    let text = std::fs::read_to_string(source).map_err(|error| {
        CliError::Runtime(format!("failed to read {}: {error}", source.display()))
    })?;
    let incoming = parse_sessions_csv(&text)
        .map_err(|error| CliError::Runtime(format!("{}: {error}", source.display())))?;
    let found = incoming.len();

    if dry_run {
        let existing = load_sessions(path).map_err(CliError::Runtime)?;
        let new = new_sessions(&existing, incoming).0.len();
        return Ok(format!(
            "Dry run: {found} {} in {}, {new} would be added, {} already logged. Nothing was changed.",
            plural(found),
            source.display(),
            found - new
        ));
    }

    let (added, skipped) = import_sessions(path, incoming).map_err(CliError::Runtime)?;
    Ok(format!(
        "Imported {added} {} from {}{}.",
        plural(added),
        source.display(),
        if skipped > 0 {
            format!(", skipped {skipped} already logged")
        } else {
            String::new()
        }
    ))
}

fn plural(count: usize) -> &'static str {
    if count == 1 {
        "session"
    } else {
        "sessions"
    }
}

/// Load for a read-only command: skip broken rows, but say which ones on stderr
/// so the user can fix them. stdout stays clean for reports and exports.
fn load_readable(path: &Path) -> Result<Vec<Session>, CliError> {
    let (sessions, problems) = load_sessions_lenient(path).map_err(CliError::Runtime)?;
    let warning = color::warning_label(color::stderr_enabled());
    for problem in &problems {
        eprintln!("{warning} skipped {problem}");
    }
    if !problems.is_empty() {
        eprintln!(
            "{warning} {} {} skipped; fix {} to include {}",
            problems.len(),
            if problems.len() == 1 {
                "row was"
            } else {
                "rows were"
            },
            if problems.len() == 1 { "it" } else { "them" },
            if problems.len() == 1 { "it" } else { "them" },
        );
    }
    Ok(sessions)
}

fn take_option<'a>(args: &'a [String], index: &mut usize, flag: &str) -> Result<&'a str, CliError> {
    let value = args
        .get(*index + 1)
        .ok_or_else(|| CliError::Usage(format!("{flag} requires a value")))?;
    *index += 2;
    Ok(value.as_str())
}

#[cfg(test)]
mod tests {
    use super::command_help;

    #[test]
    fn every_listed_command_has_its_own_help() {
        let commands = super::USAGE
            .split("COMMANDS:")
            .nth(1)
            .and_then(|rest| rest.split("\n\n").next())
            .unwrap();
        let names: Vec<&str> = commands
            .lines()
            .filter_map(|line| line.split_whitespace().next())
            .collect();
        assert!(names.len() >= 13, "{names:?}");
        for name in names {
            let help = command_help(name).unwrap_or_else(|| panic!("no help for {name}"));
            assert!(help.starts_with(&format!("pairlog {name}")), "{name}");
        }
    }

    use super::normalize_args;

    fn normalize(args: &[&str]) -> (Vec<String>, bool) {
        normalize_args(args.iter().map(|arg| arg.to_string()).collect())
    }

    #[test]
    fn splits_known_options_written_with_equals() {
        let (args, help) = normalize(&[
            "add",
            "--minutes=45",
            "--summary=Fixed a=b bug",
            "--file=x.tsv",
        ]);
        assert_eq!(
            args,
            [
                "add",
                "--minutes",
                "45",
                "--summary",
                "Fixed a=b bug",
                "--file",
                "x.tsv"
            ]
        );
        assert!(!help);
    }

    #[test]
    fn leaves_values_and_unknown_options_alone() {
        let (args, help) = normalize(&["add", "--summary", "--pair=x", "--weird=1"]);
        assert_eq!(args, ["add", "--summary", "--pair=x", "--weird=1"]);
        assert!(!help);
        let (_, help) = normalize(&["add", "--summary", "--help"]);
        assert!(!help);
        let (_, help) = normalize(&["list", "--help"]);
        assert!(help);
        let (args, _) = normalize(&["add", "--summary="]);
        assert_eq!(args, ["add", "--summary", ""]);
    }
}
