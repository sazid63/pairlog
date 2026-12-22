use super::*;
use crate::dates::{civil_from_days, days_from_civil};
use std::fs;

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

    let text =
        "summary,minutes,navigator,driver,date\nFine,15,D,C,2026-12-22\r\n\nOK,5,B,A,2026-12-23";
    let sessions = parse_sessions_csv(text).unwrap();
    assert_eq!(sessions.len(), 2);
    assert_eq!(sessions[0].driver, "C");
    assert!(sessions[1].tags.is_empty());

    let bad = "date,driver,navigator,minutes,summary\n2026-02-30,A,B,5,x\n2026-12-21,A,B,lots,y\n";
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

#[test]
fn csv_keeps_a_leading_quote_through_export_and_import() {
    let session = Session::new("2026-12-01", "'=Sajid", "Mithila", 30, "'quoted note")
        .expect("valid session");
    let csv = render_csv(std::slice::from_ref(&session));
    assert!(csv.contains(",''=Sajid,"), "{csv}");
    assert_eq!(parse_sessions_csv(&csv), Ok(vec![session]));
}

#[test]
fn new_sessions_keeps_order_and_skips_repeats() {
    let make = |summary: &str| {
        Session::new("2026-12-01", "Sajid", "Mithila", 30, summary).expect("valid session")
    };
    let existing = vec![make("old")];
    let (fresh, skipped) = new_sessions(
        &existing,
        vec![make("b"), make("old"), make("a"), make("b")],
    );
    assert_eq!(fresh, vec![make("b"), make("a")]);
    assert_eq!(skipped, 2);
}

#[test]
fn every_change_backs_up_the_previous_log() {
    let path = scratch_file("backup");
    let backup = backup_path(&path);
    assert_eq!(backup.file_name().unwrap(), "sessions.tsv.bak");
    let first = Session::new("2026-12-19", "A", "B", 30, "First").unwrap();
    let second = Session::new("2026-12-20", "C", "D", 40, "Second").unwrap();

    // The first add has nothing to keep, so no backup yet.
    append_session(&path, &first).unwrap();
    assert!(!backup.exists());

    append_session(&path, &second).unwrap();
    assert_eq!(load_sessions(&backup).unwrap(), vec![first.clone()]);

    delete_session(&path, 1, None).unwrap();
    assert_eq!(
        load_sessions(&backup).unwrap(),
        vec![first.clone(), second.clone()]
    );
    assert_eq!(load_sessions(&path).unwrap(), vec![second.clone()]);

    let edited = Session::new("2026-12-20", "C", "D", 45, "Second").unwrap();
    update_session(&path, 1, None, edited).unwrap();
    assert_eq!(load_sessions(&backup).unwrap(), vec![second]);
    assert!(!path.with_file_name("sessions.tsv.bak.tmp").exists());

    let _ = fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn concurrent_changes_never_lose_a_session() {
    // Each insert reads the whole log, adds one row, and writes it back. If
    // two of them overlapped, one row would be lost. The lock prevents that.
    let path = scratch_file("lock");
    save_sessions(&path, &[]).unwrap();
    let threads: Vec<_> = (0..8)
        .map(|worker| {
            let path = path.clone();
            std::thread::spawn(move || {
                for round in 0..25 {
                    let session = Session::new(
                        "2026-12-22",
                        &format!("Worker {worker}"),
                        "Navigator",
                        10,
                        &format!("round {round}"),
                    )
                    .unwrap();
                    insert_session(&path, 1, session).unwrap();
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    assert_eq!(load_sessions(&path).unwrap().len(), 200);
    let _ = fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn repeats_match_on_date_pair_length_and_summary() {
    let base = Session::new("2026-12-20", "Sajid", "Mithila", 45, "Fixed the export").unwrap();
    let swapped_and_spaced =
        Session::new("2026-12-20", "mithila", "SAJID", 45, "fixed   the EXPORT").unwrap();
    let tagged = base.clone().with_tags("bugfix").unwrap();
    assert!(swapped_and_spaced.looks_like_repeat_of(&base));
    assert!(tagged.looks_like_repeat_of(&base));

    let other_day = Session::new("2026-12-21", "Sajid", "Mithila", 45, "Fixed the export").unwrap();
    let other_length =
        Session::new("2026-12-20", "Sajid", "Mithila", 50, "Fixed the export").unwrap();
    let other_person = Session::new("2026-12-20", "Sajid", "Mina", 45, "Fixed the export").unwrap();
    for different in [&other_day, &other_length, &other_person] {
        assert!(!different.looks_like_repeat_of(&base));
    }
    let log = vec![other_day.clone(), base.clone()];
    assert_eq!(find_repeat(&log, &swapped_and_spaced), Some(2));
    assert_eq!(find_repeat(&log, &other_person), None);
}

#[test]
fn timer_logs_the_real_length_and_then_goes_away() {
    let path = scratch_file("timer");
    let now = now_unix();
    let timer = Timer {
        started_at: now - 90 * 60 - 10,
        driver: " Sajid ".to_string(),
        navigator: "Mithila".to_string(),
        summary: String::new(),
        tags: "Timer, cli".to_string(),
    };
    start_timer(&path, &timer).unwrap();
    assert!(start_timer(&path, &timer)
        .unwrap_err()
        .contains("already running"));
    let saved = read_timer(&path).unwrap().unwrap();
    assert_eq!(saved.driver, "Sajid");
    assert_eq!(saved.tags, "cli,timer");

    // No summary at start, so stop needs one.
    assert!(stop_timer(&path, now, None, None)
        .unwrap_err()
        .contains("--summary"));
    let session = stop_timer(&path, now, Some("Built the timer"), None).unwrap();
    assert_eq!(session.minutes, 90);
    assert_eq!(session.tags, vec!["cli", "timer"]);
    assert_eq!(session.date, timer.local_start().0);
    assert_eq!(load_sessions(&path).unwrap(), vec![session]);
    assert_eq!(read_timer(&path).unwrap(), None);
    assert!(stop_timer(&path, now, None, None)
        .unwrap_err()
        .contains("no timer is running"));
    let _ = fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn timer_checks_names_at_start_and_refuses_a_day_long_session() {
    let path = scratch_file("timer-limits");
    let mut timer = Timer {
        started_at: now_unix(),
        driver: "Sajid".to_string(),
        navigator: "sajid".to_string(),
        summary: String::new(),
        tags: String::new(),
    };
    assert!(start_timer(&path, &timer)
        .unwrap_err()
        .contains("different people"));
    timer.navigator = "Mithila".to_string();
    timer.started_at -= 25 * 3600;
    start_timer(&path, &timer).unwrap();
    let error = stop_timer(&path, now_unix(), Some("Forgot to stop"), None).unwrap_err();
    assert!(error.contains("over 24 hours"), "{error}");
    assert!(discard_timer(&path).unwrap().is_some());
    assert_eq!(discard_timer(&path).unwrap(), None);
    assert!(load_sessions(&path).unwrap().is_empty());
    let _ = fs::remove_dir_all(path.parent().unwrap());
}

#[test]
fn summary_report_drops_only_the_session_table() {
    let sessions = vec![
        Session::new("2026-12-19", "A", "B", 30, "First").unwrap(),
        Session::new("2026-12-20", "B", "A", 40, "Second")
            .unwrap()
            .with_tags("ui")
            .unwrap(),
    ];
    let full = render_report(&sessions);
    let summary = render_report_summary(&sessions);
    assert!(full.contains("## Sessions") && full.contains("Second"));
    assert!(!summary.contains("## Sessions") && !summary.contains("Second"));
    for section in [
        "- Total time: 1h 10m",
        "## Pairs",
        "## Driving balance",
        "## Tags",
    ] {
        assert!(summary.contains(section), "{section}");
    }
    assert!(full.starts_with(&summary));
    assert_eq!(render_report_summary(&[]), render_report(&[]));
}

#[test]
fn recent_weeks_fill_gaps_and_end_on_the_given_week() {
    let sessions = vec![
        Session::new("2026-11-30", "A", "B", 30, "Old").unwrap(),
        Session::new("2026-12-08", "A", "B", 40, "Tue").unwrap(),
        Session::new("2026-12-10", "A", "B", 20, "Thu").unwrap(),
        Session::new("2026-12-23", "A", "B", 99, "After the window").unwrap(),
    ];
    // 2026-12-20 is a Sunday, so its week starts Monday 2026-12-14.
    let weeks = recent_weeks(&sessions, "2026-12-20", 3);
    let summary: Vec<(&str, usize, u32)> = weeks
        .iter()
        .map(|week| (week.week_of.as_str(), week.sessions, week.minutes))
        .collect();
    assert_eq!(
        summary,
        vec![
            ("2026-11-30", 1, 30),
            ("2026-12-07", 2, 60),
            ("2026-12-14", 0, 0)
        ]
    );
    // Across a year boundary.
    let weeks = recent_weeks(&[], "2027-01-02", 2);
    assert_eq!(weeks[0].week_of, "2026-12-21");
    assert_eq!(weeks[1].week_of, "2026-12-28");
}
