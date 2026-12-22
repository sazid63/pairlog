//! Calendar helpers: date validation, local and UTC "today", and day arithmetic, with no date crate beyond `chrono` for the local time zone.

use std::time::{SystemTime, UNIX_EPOCH};

/// Validate a `YYYY-MM-DD` calendar date.
pub fn validate_date(date: &str) -> Result<(), String> {
    let bytes = date.as_bytes();
    let shape_ok = bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit());

    if !shape_ok {
        return Err(format!("date must use YYYY-MM-DD format: {date:?}"));
    }

    let year = date[0..4]
        .parse::<u32>()
        .map_err(|_| format!("invalid year in date: {date}"))?;
    let month = date[5..7]
        .parse::<u32>()
        .map_err(|_| format!("invalid month in date: {date}"))?;
    let day = date[8..10]
        .parse::<u32>()
        .map_err(|_| format!("invalid day in date: {date}"))?;

    if year == 0 || !(1..=12).contains(&month) {
        return Err(format!("invalid calendar date: {date}"));
    }
    if day == 0 || day > days_in_month(year, month) {
        return Err(format!("invalid calendar date: {date}"));
    }
    Ok(())
}

fn is_leap_year(year: u32) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Today's date in the computer's local time zone as `YYYY-MM-DD`.
///
/// This is the default for new sessions, so a session logged at 2 AM in
/// Dhaka (UTC+6) is dated today, not yesterday as it would be in UTC.
pub fn today_local() -> String {
    chrono::Local::now()
        .date_naive()
        .format("%Y-%m-%d")
        .to_string()
}

/// Yesterday's date in the computer's local time zone as `YYYY-MM-DD`.
pub fn yesterday_local() -> String {
    let today = chrono::Local::now().date_naive();
    today
        .pred_opt()
        .unwrap_or(today)
        .format("%Y-%m-%d")
        .to_string()
}

/// Today's date in UTC as `YYYY-MM-DD`.
pub fn today_utc() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let (year, month, day) = civil_from_days((seconds / 86_400) as i64);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Days since 1970-01-01 for a civil date (the inverse of `civil_from_days`).
pub(crate) fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month = i64::from(month);
    let month_prime = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * month_prime + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

/// The Monday that starts the week containing `date` (a valid `YYYY-MM-DD`).
pub fn week_start(date: &str) -> String {
    let year = date[0..4].parse::<i64>().unwrap_or(1970);
    let month = date[5..7].parse::<u32>().unwrap_or(1);
    let day = date[8..10].parse::<u32>().unwrap_or(1);
    let days = days_from_civil(year, month, day);
    // 1970-01-01 was a Thursday, so Monday is 3 days before it.
    let monday = days - (days + 3).rem_euclid(7);
    let (year, month, day) = civil_from_days(monday);
    format!("{year:04}-{month:02}-{day:02}")
}

pub(crate) fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let shifted = days_since_epoch + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * month_prime + 2) / 5 + 1) as u32;
    let month = (if month_prime < 10 {
        month_prime + 3
    } else {
        month_prime - 9
    }) as u32;
    (year + if month <= 2 { 1 } else { 0 }, month, day)
}
