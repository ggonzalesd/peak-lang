use std::io::{ErrorKind, Read};
use std::sync::atomic::Ordering;

use super::Alarm;

#[test]
fn a_limit_interrupts_a_read() {
  // The other end stays open, so the read waits.
  let (mut waiting, _open) = std::io::pipe().unwrap();
  let mut alarm = Alarm::install().unwrap();
  assert!(Alarm::install().is_err() || cfg!(not(unix)));
  alarm.start(20);
  let mut byte = [0];
  if cfg!(any(target_os = "linux", target_os = "macos")) {
    let error = waiting.read(&mut byte).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Interrupted);
  }
  alarm.stop();
  assert!(alarm.flag().load(Ordering::Relaxed));
  alarm.start(0);
  assert!(!alarm.flag().load(Ordering::Relaxed));
}
