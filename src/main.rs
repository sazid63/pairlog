use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use pairlog::{
    append_session, delete_session, filter_by_person, filter_numbered, format_duration, init_file,
    load_sessions, render_list, render_report, today_utc, Session,
};

const USAGE: &str = "\
PairLog - a tiny pair-programming session logger

USAGE:
    pairlog [--file <path>] <command> [options]

COMMANDS:
    add       Log a completed pairing session
    list      Show logged sessions in a table, with their numbers
    delete    Remove a session by its number from `list`
    report    Print a Markdown summary report
    init      Create the data file without adding a session
    help      Show this help text

OPTIONS:
    --file <path>        Data file to use (default: .pairlog/sessions.tsv, or $PAIRLOG_FILE)
    -h, --help           Show help
    -V, --version        Show version

ADD OPTIONS:
    --driver <name>      Person at the keyboard (required)
    --navigator <name>   Person reviewing and guiding (required)
    --minutes <number>   Session length in minutes, 1-1440 (required)
    --summary <text>     What the pair worked on (required)
    --date <YYYY-MM-DD>  Session date (default: today in UTC)

DELETE:
    pairlog delete <number>   Remove session <number> as shown by `list`

LIST / REPORT OPTIONS:
    --pair <name>        Only include sessions involving this name or partial name (case-insensitive)

EXAMPLES:
    pairlog add --driver \"Mithila Islam\" --navigator \"Sajid Hossain\" --minutes 45 --summary \"Built the CLI\"
    pairlog list --pair Mithila
    pairlog delete 3
    pairlog report --file examples/sessions.tsv
";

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
            eprintln!("error: {message}\n\nRun `pairlog --help` for usage.");
            ExitCode::from(2)
        }
        Err(CliError::Runtime(message)) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

fn run(args: Vec<String>) -> Result<String, CliError> {
    if args.is_empty() {
        return Err(CliError::Usage("missing command".to_string()));
    }
    if args
        .iter()
        .any(|argument| argument == "-h" || argument == "--help")
    {
        return Ok(USAGE.trim_end().to_string());
    }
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
        } else {
            positional.push(args[index].clone());
            index += 1;
        }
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
        "help" => Ok(USAGE.trim_end().to_string()),
        "init" => command_init(options, &path),
        "add" => command_add(options, &path),
        "delete" => command_delete(options, &path),
        "list" => command_view(options, &path, false),
        "report" => command_view(options, &path, true),
        other => Err(CliError::Usage(format!("unknown command: {other}"))),
    }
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

    let mut index = 0;
    while index < options.len() {
        match options[index].as_str() {
            "--driver" => driver = Some(take_option(options, &mut index, "--driver")?),
            "--navigator" => navigator = Some(take_option(options, &mut index, "--navigator")?),
            "--minutes" => minutes_raw = Some(take_option(options, &mut index, "--minutes")?),
            "--summary" => summary = Some(take_option(options, &mut index, "--summary")?),
            "--date" => date = Some(take_option(options, &mut index, "--date")?),
            other => return Err(CliError::Usage(format!("unknown option for add: {other}"))),
        }
    }

    let driver = driver.ok_or_else(|| CliError::Usage("add requires --driver".to_string()))?;
    let navigator =
        navigator.ok_or_else(|| CliError::Usage("add requires --navigator".to_string()))?;
    let minutes_raw =
        minutes_raw.ok_or_else(|| CliError::Usage("add requires --minutes".to_string()))?;
    let summary = summary.ok_or_else(|| CliError::Usage("add requires --summary".to_string()))?;

    let minutes = minutes_raw.parse::<u32>().map_err(|_| {
        CliError::Usage(format!(
            "--minutes must be a number between 1 and 1440, got {minutes_raw:?}"
        ))
    })?;
    let date = date.map(str::to_string).unwrap_or_else(today_utc);
    let session =
        Session::new(&date, driver, navigator, minutes, summary).map_err(CliError::Usage)?;
    append_session(path, &session).map_err(CliError::Runtime)?;

    Ok(format!(
        "Logged {} session on {}: {} (driver) + {} (navigator).",
        format_duration(session.minutes),
        session.date,
        session.driver,
        session.navigator
    ))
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
    let number = raw.parse::<usize>().map_err(|_| {
        CliError::Usage(format!(
            "session number must be a positive whole number, got {raw:?}"
        ))
    })?;
    let removed = delete_session(path, number, None).map_err(CliError::Runtime)?;
    Ok(format!(
        "Deleted session #{number}: {} on {}, {} (driver) + {} (navigator).",
        format_duration(removed.minutes),
        removed.date,
        removed.driver,
        removed.navigator
    ))
}

fn command_view(options: &[String], path: &Path, as_report: bool) -> Result<String, CliError> {
    let mut pair = None;
    let mut index = 0;
    while index < options.len() {
        match options[index].as_str() {
            "--pair" => pair = Some(take_option(options, &mut index, "--pair")?),
            other => {
                return Err(CliError::Usage(format!(
                    "unknown option for list/report: {other}"
                )))
            }
        }
    }

    let sessions = load_sessions(path).map_err(CliError::Runtime)?;
    if as_report {
        Ok(render_report(&filter_by_person(&sessions, pair)))
    } else {
        Ok(render_list(&filter_numbered(&sessions, pair)))
    }
}

fn take_option<'a>(args: &'a [String], index: &mut usize, flag: &str) -> Result<&'a str, CliError> {
    let value = args
        .get(*index + 1)
        .ok_or_else(|| CliError::Usage(format!("{flag} requires a value")))?;
    *index += 2;
    Ok(value.as_str())
}
