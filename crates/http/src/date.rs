//! The date of a response.

use std::time::{SystemTime, UNIX_EPOCH};

const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
const MONTHS: [&str; 12] =
  ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub(crate) fn now() -> String {
  let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
  date(seconds)
}

/// As `Sun, 06 Nov 1994 08:49:37 GMT`.
pub(crate) fn date(seconds: u64) -> String {
  let (days, time) = (seconds / 86_400, seconds % 86_400);
  // Years that start in March, in eras of 400.
  let shifted = days + 719_468;
  let (era, day) = (shifted / 146_097, shifted % 146_097);
  let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
  let day = day - (365 * year + year / 4 - year / 100);
  let month = (5 * day + 2) / 153;
  let number = day - (153 * month + 2) / 5 + 1;
  let month = if month < 10 { month + 2 } else { month - 10 };
  let year = era * 400 + year + u64::from(month < 2);
  let name = |names: &[&'static str], index: u64| names.get(index as usize).copied().unwrap_or("");
  format!(
    "{}, {number:02} {} {year} {:02}:{:02}:{:02} GMT",
    name(&DAYS, days % 7),
    name(&MONTHS, month),
    time / 3600,
    time / 60 % 60,
    time % 60
  )
}
