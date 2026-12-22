//! Reading a session length the way people type it: `45`, `45m`, `2h`,
//! `1h30m`, `1h 30m`, `1.5h`, or `1:30`.

/// Parse a session length into whole minutes.
///
/// Accepted forms (case and spaces don't matter):
/// - a bare number of minutes: `45`
/// - minutes or hours with a unit: `45m`, `45min`, `2h`, `2hr`, `2 hours`
/// - both: `1h30m`, `1h 30`, `1 hr 30 min`
/// - decimal hours: `1.5h` (rounded to the nearest minute)
/// - hours and minutes with a colon: `1:30`
///
/// The result must be 1 to 1440 minutes (one day).
pub fn parse_duration(raw: &str) -> Result<u32, String> {
    let text = raw.trim().to_lowercase();
    let invalid = || {
        format!("length must look like 45, 45m, 1h30m, 1.5h, or 1:30 (1 minute to 24 hours), got {raw:?}")
    };
    if text.is_empty() {
        return Err(invalid());
    }

    let minutes = if let Some((hours, mins)) = text.split_once(':') {
        // `1:30`, never `1:5` or `1:75`.
        let mins = mins.trim();
        if mins.len() != 2 {
            return Err(invalid());
        }
        let hours: u64 = whole(hours).ok_or_else(invalid)?;
        let mins: u64 = whole(mins).filter(|mins| *mins < 60).ok_or_else(invalid)?;
        hours * 60 + mins
    } else {
        parse_units(&text).ok_or_else(invalid)?
    };

    match u32::try_from(minutes) {
        Ok(minutes @ 1..=1_440) => Ok(minutes),
        _ => Err(invalid()),
    }
}

/// `1h30m`, `2 hours`, `90`, `1.5h`: a number, then an optional unit, at most
/// one hours part followed by at most one minutes part.
fn parse_units(text: &str) -> Option<u64> {
    let mut rest = text.trim();
    let mut total = 0.0_f64;
    let mut seen_hours = false;
    let mut seen_minutes = false;
    while !rest.is_empty() {
        let number_end = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(rest.len());
        let number = &rest[..number_end];
        if number.is_empty() || number.matches('.').count() > 1 || number.ends_with('.') {
            return None;
        }
        let value: f64 = number.parse().ok()?;
        rest = rest[number_end..].trim_start();

        let unit_end = rest
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(rest.len());
        let unit = &rest[..unit_end];
        rest = rest[unit_end..].trim_start();

        match unit {
            "h" | "hr" | "hrs" | "hour" | "hours" if !seen_hours && !seen_minutes => {
                seen_hours = true;
                total += value * 60.0;
            }
            // A bare number after hours means minutes: `1h 30`.
            "m" | "min" | "mins" | "minute" | "minutes" | "" if !seen_minutes => {
                if number.contains('.') {
                    return None;
                }
                seen_minutes = true;
                total += value;
            }
            _ => return None,
        }
    }
    if total > 100_000.0 {
        return None;
    }
    Some(total.round() as u64)
}

fn whole(text: &str) -> Option<u64> {
    let text = text.trim();
    if text.is_empty() || !text.chars().all(|c| c.is_ascii_digit()) || text.len() > 6 {
        return None;
    }
    text.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::parse_duration;

    #[test]
    fn reads_the_usual_ways_of_writing_a_length() {
        for (input, minutes) in [
            ("45", 45),
            (" 45 ", 45),
            ("45m", 45),
            ("45 min", 45),
            ("2h", 120),
            ("2 Hours", 120),
            ("1h30m", 90),
            ("1h 30m", 90),
            ("1H30", 90),
            ("1 hr 30 min", 90),
            ("1.5h", 90),
            ("0.25h", 15),
            ("1:30", 90),
            ("0:05", 5),
            ("24h", 1_440),
        ] {
            assert_eq!(parse_duration(input), Ok(minutes), "{input:?}");
        }
    }

    #[test]
    fn rejects_what_it_cannot_read_or_is_out_of_range() {
        for input in [
            "",
            "0",
            "0m",
            "25h",
            "1441",
            "abc",
            "h",
            "1x",
            "30m1h",
            "1h1h",
            "1.5m",
            "1.2.3h",
            "1:5",
            "1:75",
            ":30",
            "1:",
            "-5",
            "5.",
            "1h 30m 10",
        ] {
            let error = parse_duration(input).expect_err(input);
            assert!(error.contains("45, 45m, 1h30m"), "{input:?}: {error}");
        }
    }
}
