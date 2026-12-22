use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

fn binary() -> &'static str {
    env!("CARGO_BIN_EXE_pairlog")
}

fn scratch_path(name: &str) -> PathBuf {
    let directory =
        std::env::temp_dir().join(format!("pairlog-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).unwrap();
    directory.join("sessions.tsv")
}

fn run(args: &[&str]) -> Output {
    Command::new(binary()).args(args).output().unwrap()
}

#[test]
fn add_list_and_report_flow() {
    let file = scratch_path("flow");
    let file_arg = file.to_str().unwrap();

    let add_one = run(&[
        "add",
        "--file",
        file_arg,
        "--date",
        "2026-12-21",
        "--driver",
        "Mithila Islam",
        "--navigator",
        "Sajid Hossain",
        "--minutes",
        "45",
        "--summary",
        "Built the first CLI command",
    ]);
    assert!(add_one.status.success(), "{add_one:?}");

    let add_two = run(&[
        "add",
        "--file",
        file_arg,
        "--date",
        "2026-12-21",
        "--driver",
        "Sajid Hossain",
        "--navigator",
        "Mithila Islam",
        "--minutes",
        "20",
        "--summary",
        "Reviewed the report output",
    ]);
    assert!(add_two.status.success(), "{add_two:?}");

    let list = run(&["list", "--file", file_arg]);
    let list_stdout = String::from_utf8_lossy(&list.stdout);
    assert!(list.status.success());
    assert!(list_stdout.contains("DATE"));
    assert!(list_stdout.contains("Built the first CLI command"));
    assert!(list_stdout.contains("45"));

    let report = run(&["report", "--file", file_arg]);
    let report_stdout = String::from_utf8_lossy(&report.stdout);
    assert!(report.status.success());
    assert!(report_stdout.contains("# Pair programming report"));
    assert!(report_stdout.contains("- Sessions: 2"));
    assert!(report_stdout.contains("- Total time: 1h 5m"));
    assert!(report_stdout.contains("| Mithila Islam + Sajid Hossain | 2 | 65 |"));

    let filtered = run(&["list", "--file", file_arg, "--pair", "mithila"]);
    let filtered_stdout = String::from_utf8_lossy(&filtered.stdout);
    assert!(filtered.status.success());
    assert!(filtered_stdout.contains("Built the first CLI command"));
    assert!(filtered_stdout.contains("Reviewed the report output"));

    let _ = fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn rejects_bad_input_with_a_useful_message() {
    let file = scratch_path("bad-input");
    let file_arg = file.to_str().unwrap();

    let bad_date = run(&[
        "add",
        "--file",
        file_arg,
        "--date",
        "2026-02-30",
        "--driver",
        "Mithila",
        "--navigator",
        "Sajid",
        "--minutes",
        "30",
        "--summary",
        "Not a real date",
    ]);
    assert_eq!(bad_date.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&bad_date.stderr);
    assert!(stderr.contains("invalid calendar date"));
    assert!(!file.exists());

    let _ = fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn init_is_idempotent_and_empty_report_is_clear() {
    let file = scratch_path("init");
    let file_arg = file.to_str().unwrap();

    let first = run(&["init", "--file", file_arg]);
    assert!(first.status.success());
    assert!(String::from_utf8_lossy(&first.stdout).contains("Initialized"));

    let second = run(&["init", "--file", file_arg]);
    assert!(second.status.success());
    assert!(String::from_utf8_lossy(&second.stdout).contains("Already initialized"));

    let report = run(&["report", "--file", file_arg]);
    assert!(report.status.success());
    assert!(String::from_utf8_lossy(&report.stdout).contains("No sessions logged yet."));

    let _ = fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn delete_removes_a_session_by_its_list_number() {
    let file = scratch_path("delete");
    let file_arg = file.to_str().unwrap();

    for (driver, navigator, summary) in [
        ("Mithila Islam", "Sajid Hossain", "Kept first"),
        ("Sajid Hossain", "Mithila Islam", "Logged by mistake"),
        ("Mithila Islam", "Sajid Hossain", "Kept last"),
    ] {
        let added = run(&[
            "add",
            "--file",
            file_arg,
            "--date",
            "2026-12-21",
            "--driver",
            driver,
            "--navigator",
            navigator,
            "--minutes",
            "30",
            "--summary",
            summary,
        ]);
        assert!(added.status.success(), "{added:?}");
    }

    let deleted = run(&["delete", "--file", file_arg, "2"]);
    assert!(deleted.status.success(), "{deleted:?}");
    assert!(String::from_utf8_lossy(&deleted.stdout).contains("Deleted session #2"));

    let list = run(&["list", "--file", file_arg]);
    let list_stdout = String::from_utf8_lossy(&list.stdout);
    assert!(list_stdout.contains("Kept first"));
    assert!(list_stdout.contains("Kept last"));
    assert!(!list_stdout.contains("Logged by mistake"));

    let missing = run(&["delete", "--file", file_arg, "9"]);
    assert_eq!(missing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing.stderr).contains("no session #9"));

    let not_a_number = run(&["delete", "--file", file_arg, "two"]);
    assert_eq!(not_a_number.status.code(), Some(2));

    let _ = fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn edit_changes_only_the_fields_given() {
    let file = scratch_path("edit");
    let file_arg = file.to_str().unwrap();

    let added = run(&[
        "add",
        "--file",
        file_arg,
        "--date",
        "2026-12-21",
        "--driver",
        "Mithila Islam",
        "--navigator",
        "Sajid Hossain",
        "--minutes",
        "30",
        "--summary",
        "Wrote teh parser",
    ]);
    assert!(added.status.success(), "{added:?}");

    let edited = run(&[
        "edit",
        "--file",
        file_arg,
        "1",
        "--summary",
        "Wrote the parser",
        "--minutes",
        "35",
    ]);
    assert!(edited.status.success(), "{edited:?}");
    assert!(String::from_utf8_lossy(&edited.stdout).contains("Updated session #1"));

    let list = run(&["list", "--file", file_arg]);
    let list_stdout = String::from_utf8_lossy(&list.stdout);
    assert!(list_stdout.contains("Wrote the parser"));
    assert!(list_stdout.contains("35"));
    assert!(list_stdout.contains("Mithila Islam"));
    assert!(!list_stdout.contains("teh"));

    let nothing = run(&["edit", "--file", file_arg, "1"]);
    assert_eq!(nothing.status.code(), Some(2));

    let invalid = run(&["edit", "--file", file_arg, "1", "--minutes", "0"]);
    assert_eq!(invalid.status.code(), Some(2));

    let _ = fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn list_and_report_accept_a_date_range() {
    let file = scratch_path("dates");
    let file_arg = file.to_str().unwrap();

    for (date, summary) in [
        ("2026-11-30", "Late November work"),
        ("2026-12-05", "Early December work"),
        ("2027-01-02", "January work"),
    ] {
        let added = run(&[
            "add",
            "--file",
            file_arg,
            "--date",
            date,
            "--driver",
            "Mithila Islam",
            "--navigator",
            "Sajid Hossain",
            "--minutes",
            "30",
            "--summary",
            summary,
        ]);
        assert!(added.status.success(), "{added:?}");
    }

    let list = run(&[
        "list",
        "--file",
        file_arg,
        "--since",
        "2026-12-01",
        "--until",
        "2026-12-31",
    ]);
    let list_stdout = String::from_utf8_lossy(&list.stdout);
    assert!(list.status.success(), "{list:?}");
    assert!(list_stdout.contains("Early December work"));
    assert!(!list_stdout.contains("Late November work"));
    assert!(!list_stdout.contains("January work"));

    let report = run(&["report", "--file", file_arg, "--since", "2026-12-01"]);
    let report_stdout = String::from_utf8_lossy(&report.stdout);
    assert!(report_stdout.contains("- Sessions: 2"));

    let backwards = run(&[
        "list",
        "--file",
        file_arg,
        "--since",
        "2026-12-31",
        "--until",
        "2026-12-01",
    ]);
    assert_eq!(backwards.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&backwards.stderr).contains("is after"));

    let _ = fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn export_prints_or_saves_csv_and_json() {
    let file = scratch_path("export");
    let file_arg = file.to_str().unwrap();
    let added = run(&[
        "add",
        "--file",
        file_arg,
        "--date",
        "2026-12-21",
        "--driver",
        "Mithila Islam",
        "--navigator",
        "Sajid Hossain",
        "--minutes",
        "45",
        "--summary",
        "Parser, tests",
    ]);
    assert!(added.status.success(), "{added:?}");

    let csv = run(&["export", "--file", file_arg, "--format", "csv"]);
    let csv_stdout = String::from_utf8_lossy(&csv.stdout);
    assert!(csv.status.success(), "{csv:?}");
    assert!(csv_stdout.starts_with("date,driver,navigator,minutes,summary"));
    assert!(csv_stdout.contains("2026-12-21,Mithila Islam,Sajid Hossain,45,\"Parser, tests\""));

    let out = file.with_file_name("out.json");
    let out_arg = out.to_str().unwrap();
    let saved = run(&[
        "export", "--file", file_arg, "--format", "json", "--output", out_arg,
    ]);
    assert!(saved.status.success(), "{saved:?}");
    assert!(String::from_utf8_lossy(&saved.stdout).contains("Exported 1 session"));
    let json = fs::read_to_string(&out).unwrap();
    assert!(json.contains("\"summary\": \"Parser, tests\""));

    let again = run(&[
        "export", "--file", file_arg, "--format", "json", "--output", out_arg,
    ]);
    assert_eq!(again.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&again.stderr).contains("--force"));

    let forced = run(&[
        "export", "--file", file_arg, "--format", "csv", "--output", out_arg, "--force",
    ]);
    assert!(forced.status.success(), "{forced:?}");

    let over_data = run(&[
        "export", "--file", file_arg, "--format", "csv", "--output", file_arg, "--force",
    ]);
    assert_eq!(over_data.status.code(), Some(2));

    let bad_format = run(&["export", "--file", file_arg, "--format", "xml"]);
    assert_eq!(bad_format.status.code(), Some(2));

    let _ = fs::remove_dir_all(file.parent().unwrap());
}

/// Add a session with `extra` date arguments under the time zone `tz` and
/// return the date that was stored.
#[cfg(unix)]
fn logged_date(name: &str, tz: &str, extra: &[&str]) -> String {
    let file = scratch_path(name);
    let file_arg = file.to_str().unwrap();
    let mut args = vec![
        "add",
        "--file",
        file_arg,
        "--driver",
        "Mithila Islam",
        "--navigator",
        "Sajid Hossain",
        "--minutes",
        "30",
        "--summary",
        "Checked the default date",
    ];
    args.extend_from_slice(extra);
    let added = Command::new(binary())
        .args(&args)
        .env("TZ", tz)
        .output()
        .unwrap();
    assert!(added.status.success(), "{added:?}");
    let export = run(&["export", "--file", file_arg, "--format", "csv"]);
    let stdout = String::from_utf8_lossy(&export.stdout).to_string();
    let _ = fs::remove_dir_all(file.parent().unwrap());
    stdout.lines().nth(1).unwrap()[..10].to_string()
}

/// Ask the system `date` command for today (`now`) or `yesterday` in `tz`.
///
/// GNU date (Linux) takes `-d yesterday`. BSD date (macOS) doesn't, so if
/// that fails this falls back to its `-v-1d` form.
#[cfg(unix)]
fn system_date(tz: &str, offset: &str) -> String {
    let run_date = |args: &[&str]| {
        Command::new("date")
            .args(args)
            .env("TZ", tz)
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
    };
    let bsd_args: &[&str] = match offset {
        "now" => &["+%Y-%m-%d"],
        "yesterday" => &["-v-1d", "+%Y-%m-%d"],
        other => panic!("system_date has no BSD form for {other:?}"),
    };
    run_date(&["-d", offset, "+%Y-%m-%d"])
        .or_else(|| run_date(bsd_args))
        .expect("the date command should print a date")
}

#[cfg(unix)]
#[test]
fn default_date_follows_the_local_time_zone() {
    // UTC+14 and UTC-12 are a day apart for most of the day, so at least one
    // of them disagrees with UTC whenever this runs.
    for tz in ["Pacific/Kiritimati", "Etc/GMT+12", "Asia/Dhaka"] {
        assert_eq!(
            logged_date("tz-default", tz, &[]),
            system_date(tz, "now"),
            "{tz}"
        );
        assert_eq!(
            logged_date("tz-today", tz, &["--date", "today"]),
            system_date(tz, "now"),
            "{tz}"
        );
        assert_eq!(
            logged_date("tz-yesterday", tz, &["--date", "yesterday"]),
            system_date(tz, "yesterday"),
            "{tz}"
        );
    }
}

#[test]
fn views_skip_broken_rows_with_a_warning() {
    let file = scratch_path("broken-rows");
    let file_arg = file.to_str().unwrap();
    fs::write(
        &file,
        "date\tdriver\tnavigator\tminutes\tsummary\n\
         2026-12-20\tMithila Islam\tSajid Hossain\t30\tFirst good row\n\
         2026-12-20\tMithila Islam\tSajid Hossain\tthirty\tBad minutes\n\
         2026-12-21\tSajid Hossain\tMithila Islam\t20\tSecond good row\n",
    )
    .unwrap();

    let list = run(&["list", "--file", file_arg]);
    assert!(list.status.success(), "{list:?}");
    let stdout = String::from_utf8_lossy(&list.stdout);
    let stderr = String::from_utf8_lossy(&list.stderr);
    assert!(stdout.contains("First good row"));
    assert!(stdout.contains("Second good row"));
    assert!(!stdout.contains("Bad minutes"));
    assert!(stderr.contains("warning: skipped"));
    assert!(stderr.contains(":3: invalid minutes value"));

    let report = run(&["report", "--file", file_arg]);
    assert!(String::from_utf8_lossy(&report.stdout).contains("- Sessions: 2"));

    // Rewriting commands refuse, so the broken row is never lost.
    let delete = run(&["delete", "--file", file_arg, "1"]);
    assert_eq!(delete.status.code(), Some(1));
    assert!(fs::read_to_string(&file).unwrap().contains("Bad minutes"));

    let _ = fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn tags_can_be_added_edited_and_filtered() {
    let file = scratch_path("tags");
    let file_arg = file.to_str().unwrap();
    for (summary, tags) in [("Fixed the parser", "bugfix,CLI"), ("Built the form", "ui")] {
        let added = run(&[
            "add",
            "--file",
            file_arg,
            "--date",
            "2026-12-21",
            "--driver",
            "Mithila Islam",
            "--navigator",
            "Sajid Hossain",
            "--minutes",
            "30",
            "--summary",
            summary,
            "--tags",
            tags,
        ]);
        assert!(added.status.success(), "{added:?}");
    }

    let tagged = run(&["list", "--file", file_arg, "--tag", "bugfix"]);
    let stdout = String::from_utf8_lossy(&tagged.stdout);
    assert!(stdout.contains("Fixed the parser #bugfix #cli"));
    assert!(!stdout.contains("Built the form"));

    let edited = run(&["edit", "--file", file_arg, "2", "--tags", "ui,docs"]);
    assert!(edited.status.success(), "{edited:?}");
    let minutes_only = run(&["edit", "--file", file_arg, "2", "--minutes", "40"]);
    assert!(minutes_only.status.success(), "{minutes_only:?}");
    let report = run(&["report", "--file", file_arg, "--tag", "docs"]);
    let report_stdout = String::from_utf8_lossy(&report.stdout);
    assert!(report_stdout.contains("- Sessions: 1"));
    assert!(report_stdout.contains("| docs | 1 | 40m |"));

    let bad = run(&[
        "add",
        "--file",
        file_arg,
        "--driver",
        "A",
        "--navigator",
        "B",
        "--minutes",
        "5",
        "--summary",
        "x",
        "--tags",
        "has space",
    ]);
    assert_eq!(bad.status.code(), Some(2));

    let _ = fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn old_five_column_logs_still_load_and_accept_new_rows() {
    let file = scratch_path("legacy");
    let file_arg = file.to_str().unwrap();
    fs::write(
        &file,
        "date\tdriver\tnavigator\tminutes\tsummary\n2026-12-20\tMithila Islam\tSajid Hossain\t30\tOld row\n",
    )
    .unwrap();
    let added = run(&[
        "add",
        "--file",
        file_arg,
        "--date",
        "2026-12-21",
        "--driver",
        "Sajid Hossain",
        "--navigator",
        "Mithila Islam",
        "--minutes",
        "20",
        "--summary",
        "New row",
        "--tags",
        "ui",
    ]);
    assert!(added.status.success(), "{added:?}");
    let list = run(&["list", "--file", file_arg]);
    let stdout = String::from_utf8_lossy(&list.stdout);
    assert!(list.stderr.is_empty(), "{list:?}");
    assert!(stdout.contains("Old row"));
    assert!(stdout.contains("New row #ui"));

    let _ = fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn import_adds_sessions_from_csv_and_skips_duplicates() {
    let file = scratch_path("import");
    let file_arg = file.to_str().unwrap();
    let csv = file.with_file_name("in.csv");
    fs::write(
        &csv,
        "Date,Driver,Navigator,Minutes,Summary,Tags\r\n\
         2026-12-20,Mithila Islam,Sajid Hossain,30,\"Planned the import, with tests\",cli\r\n\
         2026-12-21,Sajid Hossain,Mithila Islam,45,Wrote the parser,\r\n",
    )
    .unwrap();
    let csv_arg = csv.to_str().unwrap();

    let dry = run(&["import", "--file", file_arg, csv_arg, "--dry-run"]);
    assert!(dry.status.success(), "{dry:?}");
    assert!(String::from_utf8_lossy(&dry.stdout).contains("2 would be added"));
    assert!(!file.exists());

    let first = run(&["import", "--file", file_arg, csv_arg]);
    assert!(first.status.success(), "{first:?}");
    assert!(String::from_utf8_lossy(&first.stdout).contains("Imported 2 sessions"));

    let again = run(&["import", "--file", file_arg, csv_arg]);
    assert!(String::from_utf8_lossy(&again.stdout).contains("Imported 0 sessions"));
    assert!(String::from_utf8_lossy(&again.stdout).contains("skipped 2 already logged"));

    let list = run(&["list", "--file", file_arg]);
    assert!(String::from_utf8_lossy(&list.stdout).contains("Planned the import, with tests #cli"));

    // Export, then import into a fresh log: identical sessions.
    let exported = file.with_file_name("out.csv");
    let out_arg = exported.to_str().unwrap();
    let export = run(&[
        "export", "--file", file_arg, "--format", "csv", "--output", out_arg,
    ]);
    assert!(export.status.success(), "{export:?}");
    let fresh = file.with_file_name("fresh.tsv");
    let fresh_arg = fresh.to_str().unwrap();
    let round = run(&["import", "--file", fresh_arg, out_arg]);
    assert!(round.status.success(), "{round:?}");
    assert_eq!(
        String::from_utf8_lossy(&run(&["list", "--file", fresh_arg]).stdout),
        String::from_utf8_lossy(&list.stdout)
    );

    let bad = file.with_file_name("bad.csv");
    fs::write(
        &bad,
        "date,driver,navigator,minutes,summary\n2026-13-01,A,B,5,Bad month\n",
    )
    .unwrap();
    let rejected = run(&["import", "--file", file_arg, bad.to_str().unwrap()]);
    assert_eq!(rejected.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("line 2: invalid calendar date"));

    let _ = fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn options_accept_equals_form() {
    let file = scratch_path("equals");
    let file_arg = format!("--file={}", file.to_str().unwrap());
    let added = run(&[
        "add",
        &file_arg,
        "--date=2026-12-21",
        "--driver=Mithila Islam",
        "--navigator=Sajid Hossain",
        "--minutes=45",
        "--summary=Made x=y parsing work",
        "--tags=cli",
    ]);
    assert!(added.status.success(), "{added:?}");
    let list = run(&["list", &file_arg, "--tag=cli"]);
    let stdout = String::from_utf8_lossy(&list.stdout);
    assert!(stdout.contains("Made x=y parsing work #cli"));
    assert!(stdout.contains("45"));

    let _ = fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn stats_prints_the_headline_numbers() {
    let stats = run(&["stats", "--file", "examples/sessions.tsv"]);
    assert!(stats.status.success(), "{stats:?}");
    let stdout = String::from_utf8_lossy(&stats.stdout);
    assert!(stdout.starts_with("5 sessions over 3 days, 2026-12-19 to 2026-12-21"));
    assert!(stdout.contains("Longest streak: 3 days in a row"));
    assert!(stdout.contains("59% driving"));

    let filtered = run(&[
        "stats",
        "--file",
        "examples/sessions.tsv",
        "--since=2026-12-21",
    ]);
    assert!(String::from_utf8_lossy(&filtered.stdout).starts_with("1 session over 1 day"));
}

#[test]
fn undo_reverses_the_last_change_and_redo_brings_it_back() {
    let file = scratch_path("undo");
    let file_arg = file.to_str().unwrap();
    let add = |summary: &str| {
        let output = run(&[
            "--file",
            file_arg,
            "add",
            "--driver",
            "Sajid",
            "--navigator",
            "Mithila",
            "--minutes",
            "30",
            "--summary",
            summary,
            "--date",
            "2026-12-20",
        ]);
        assert!(output.status.success(), "{output:?}");
    };

    let nothing = run(&["--file", file_arg, "undo"]);
    assert_eq!(nothing.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&nothing.stderr).contains("nothing to undo"));

    add("First");
    add("Second");
    let deleted = run(&["--file", file_arg, "delete", "1"]);
    assert!(deleted.status.success());

    let undo = run(&["--file", file_arg, "undo"]);
    assert!(undo.status.success(), "{undo:?}");
    assert!(String::from_utf8_lossy(&undo.stdout).contains("now has 2 sessions (it had 1)"));
    let list = String::from_utf8_lossy(&run(&["--file", file_arg, "list"]).stdout).to_string();
    assert!(list.contains("First") && list.contains("Second"), "{list}");

    let redo = run(&["--file", file_arg, "undo"]);
    assert!(String::from_utf8_lossy(&redo.stdout).contains("now has 1 session (it had 2)"));
    let list = String::from_utf8_lossy(&run(&["--file", file_arg, "list"]).stdout).to_string();
    assert!(!list.contains("First") && list.contains("Second"), "{list}");

    let _ = fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn adding_the_same_session_twice_prints_a_note() {
    let file = scratch_path("repeat");
    let file_arg = file.to_str().unwrap();
    let add = || {
        run(&[
            "--file",
            file_arg,
            "add",
            "--driver",
            "Sajid",
            "--navigator",
            "Mithila",
            "--minutes",
            "30",
            "--summary",
            "Wrote the parser",
            "--date",
            "2026-12-20",
        ])
    };
    let first = add();
    assert!(!String::from_utf8_lossy(&first.stdout).contains("repeat"));
    let second = add();
    assert!(second.status.success());
    let stdout = String::from_utf8_lossy(&second.stdout);
    assert!(
        stdout.contains("looks like a repeat of session #1") && stdout.contains("pairlog undo"),
        "{stdout}"
    );
    let _ = fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn minutes_accept_hours_and_minutes() {
    let file = scratch_path("duration");
    let file_arg = file.to_str().unwrap();
    let added = run(&[
        "--file",
        file_arg,
        "add",
        "--driver",
        "Sajid",
        "--navigator",
        "Mithila",
        "--minutes",
        "1h30m",
        "--summary",
        "Long one",
        "--date",
        "2026-12-20",
    ]);
    assert!(added.status.success(), "{added:?}");
    assert!(String::from_utf8_lossy(&added.stdout).contains("Logged 1h 30m session"));

    let edited = run(&["--file", file_arg, "edit", "1", "--minutes", "1:45"]);
    assert!(edited.status.success(), "{edited:?}");
    let csv =
        String::from_utf8_lossy(&run(&["--file", file_arg, "export", "--format", "csv"]).stdout)
            .to_string();
    assert!(csv.contains(",105,"), "{csv}");

    let bad = run(&["--file", file_arg, "edit", "1", "--minutes", "a while"]);
    assert_eq!(bad.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("1h30m"));
    let _ = fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn start_and_stop_log_a_session() {
    let file = scratch_path("start-stop");
    let file_arg = file.to_str().unwrap();
    let started = run(&[
        "--file",
        file_arg,
        "start",
        "--driver",
        "Sajid",
        "--navigator",
        "Mithila",
    ]);
    assert!(started.status.success(), "{started:?}");
    assert!(String::from_utf8_lossy(&started.stdout).contains("Timer started at"));

    let status = run(&["--file", file_arg, "start"]);
    assert!(String::from_utf8_lossy(&status.stdout).contains("Timer running since"));

    let no_summary = run(&["--file", file_arg, "stop"]);
    assert_eq!(no_summary.status.code(), Some(1));

    let stopped = run(&[
        "--file",
        file_arg,
        "stop",
        "--summary",
        "Paired on the timer",
    ]);
    assert!(stopped.status.success(), "{stopped:?}");
    assert!(String::from_utf8_lossy(&stopped.stdout).contains("Logged 1m session"));

    let list = String::from_utf8_lossy(&run(&["--file", file_arg, "list"]).stdout).to_string();
    assert!(list.contains("Paired on the timer"), "{list}");
    let discard = run(&["--file", file_arg, "stop", "--discard"]);
    assert!(String::from_utf8_lossy(&discard.stdout).contains("No timer was running"));
    let _ = fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn list_json_keeps_log_numbers_through_filters() {
    let file = scratch_path("list-json");
    let file_arg = file.to_str().unwrap();
    for (navigator, summary) in [("Mithila", "First"), ("Mina", "Second \"quoted\"")] {
        let added = run(&[
            "--file",
            file_arg,
            "add",
            "--driver",
            "Sajid",
            "--navigator",
            navigator,
            "--minutes",
            "30",
            "--summary",
            summary,
            "--date",
            "2026-12-20",
        ]);
        assert!(added.status.success(), "{added:?}");
    }
    let output = run(&["--file", file_arg, "list", "--json", "--pair", "mina"]);
    assert!(output.status.success(), "{output:?}");
    let json = String::from_utf8_lossy(&output.stdout).to_string();
    assert!(json.starts_with("[\n  {\n    \"number\": 2,"), "{json}");
    assert!(json.contains(r#""summary": "Second \"quoted\"""#), "{json}");
    assert!(!json.contains("First"));

    let empty = run(&["--file", file_arg, "list", "--json", "--pair", "nobody"]);
    assert_eq!(String::from_utf8_lossy(&empty.stdout).trim(), "[]");
    let stats = run(&["--file", file_arg, "stats", "--json"]);
    assert_eq!(stats.status.code(), Some(2));
    let _ = fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn help_for_one_command() {
    for args in [&["help", "export"][..], &["export", "--help"][..]] {
        let output = run(args);
        assert!(output.status.success(), "{output:?}");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.starts_with("pairlog export --format"), "{stdout}");
        assert!(stdout.contains("--force") && !stdout.contains("COMMANDS:"));
    }
    let overview = run(&["--help"]);
    assert!(String::from_utf8_lossy(&overview.stdout).contains("COMMANDS:"));
    let unknown = run(&["help", "exprot"]);
    assert_eq!(unknown.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("\"exprot\""));
}

#[cfg(unix)]
#[test]
fn bash_completion_script_parses_and_completes() {
    let script = run(&["completions", "bash"]);
    assert!(script.status.success(), "{script:?}");
    let dir = scratch_path("completions");
    let path = dir.with_file_name("pairlog.bash");
    fs::write(&path, &script.stdout).unwrap();
    let probe = format!(
        "source {}; COMP_WORDS=(pairlog --file x.tsv export --format ''); COMP_CWORD=5; _pairlog; echo \"${{COMPREPLY[*]}}\"",
        path.display()
    );
    let output = Command::new("bash").args(["-c", &probe]).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "csv json");

    let unknown = run(&["completions", "tcsh"]);
    assert_eq!(unknown.status.code(), Some(2));
    let _ = fs::remove_dir_all(dir.parent().unwrap());
}

#[test]
fn color_only_when_asked_or_on_a_terminal() {
    let file = scratch_path("color");
    let file_arg = file.to_str().unwrap();
    let added = run(&[
        "--file",
        file_arg,
        "add",
        "--driver",
        "Sajid",
        "--navigator",
        "Mithila",
        "--minutes",
        "30",
        "--summary",
        "Colors",
        "--date",
        "2026-12-20",
    ]);
    assert!(added.status.success());

    // Piped output (as here) is plain.
    let plain = run(&["--file", file_arg, "list"]);
    assert!(!String::from_utf8_lossy(&plain.stdout).contains('\x1b'));

    let forced = Command::new(binary())
        .args(["--file", file_arg, "list"])
        .env("CLICOLOR_FORCE", "1")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&forced.stdout).starts_with("\x1b[1m#"));

    let error = Command::new(binary())
        .args(["--file", file_arg, "delete", "9"])
        .env("CLICOLOR_FORCE", "1")
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&error.stderr).starts_with("\x1b[1;31merror:\x1b[0m"));

    let report = Command::new(binary())
        .args(["--file", file_arg, "report"])
        .env("CLICOLOR_FORCE", "1")
        .output()
        .unwrap();
    assert!(!String::from_utf8_lossy(&report.stdout).contains('\x1b'));
    let _ = fs::remove_dir_all(file.parent().unwrap());
}

#[test]
fn report_summary_only_leaves_out_the_sessions() {
    let output = run(&[
        "--file",
        "examples/sessions.tsv",
        "report",
        "--summary-only",
    ]);
    assert!(output.status.success(), "{output:?}");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("## Driving balance") && !stdout.contains("## Sessions"));
    let list = run(&["--file", "examples/sessions.tsv", "list", "--summary-only"]);
    assert_eq!(list.status.code(), Some(2));
}
