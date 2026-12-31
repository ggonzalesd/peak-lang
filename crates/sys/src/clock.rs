//! The local time zone, which std does not know.
#![expect(unsafe_code, reason = "only the C library reads the time zone of the system")]

use std::ffi::c_int;

/// The start of `struct tm`, which is the same in Linux, macOS and the BSDs.
/// The rest has the space for the fields that each system adds.
#[repr(C, align(8))]
struct LocalTime {
  second: c_int,
  minute: c_int,
  hour: c_int,
  rest: [c_int; 29],
}

#[cfg(all(unix, target_pointer_width = "64"))]
unsafe extern "C" {
  fn localtime_r(seconds: *const i64, result: *mut LocalTime) -> *mut LocalTime;
}

/// Seconds since the local midnight, from the seconds since 1970.
pub fn time_of_day(seconds: i64) -> Option<i64> {
  let mut local = LocalTime { second: 0, minute: 0, hour: 0, rest: [0; 29] };
  // SAFETY: both pointers are valid during the call. A time_t has 64 bits in
  // these systems, and LocalTime has 128 bytes, more than any struct tm.
  let result = unsafe { localtime_r(&seconds, &mut local) };
  if result.is_null() {
    return None;
  }
  Some(i64::from(local.hour) * 3600 + i64::from(local.minute) * 60 + i64::from(local.second))
}

#[cfg(test)]
mod tests {
  use super::time_of_day;

  #[test]
  fn a_quarter_of_an_hour_keeps_the_minute() {
    // Every zone in use today is a multiple of 15 minutes away from UTC.
    let time = time_of_day(1_798_761_600 + 61).unwrap();
    assert_eq!(time % 900, 61);
    assert!(time_of_day(i64::MAX).is_none());
  }
}
