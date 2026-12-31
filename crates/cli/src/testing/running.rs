//! Runs the tests of a file within their time limit.

#[cfg(test)]
mod tests;

use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use peak_bytecode::program::{Test, TestEvent, TestKind};
use peak_sys::timer::Alarm;
use peak_vm::TestOutcome;

use super::discovery::Suite;
use super::report::{Mark, Totals, indent, line};
use crate::console::Console;
use crate::diagnostics::{Runtime, Stream, report_runtime};

/// A passed test shows its time from this many milliseconds.
const SLOW: u128 = 300;
/// The bytes of a name that a filter looks at, and of a reason.
const NAME: usize = 4095;
const REASON: usize = 511;

pub(super) struct Runner<'a> {
  filter: Option<&'a [u8]>,
  only: bool,
  /// In milliseconds, or zero without a limit.
  timeout: u32,
  alarm: Alarm,
  console: Console<'static>,
  interrupted: &'static AtomicBool,
}

impl<'a> Runner<'a> {
  pub fn new(filter: Option<&'a [u8]>, only: bool, timeout: u32) -> io::Result<Self> {
    let alarm = Alarm::install()?;
    let interrupted = alarm.flag();
    let console = Console::new(interrupted);
    Ok(Self { filter, only, timeout, alarm, console, interrupted })
  }

  pub fn run(&mut self, suite: &Suite, totals: &mut Totals) {
    let tests = &suite.program.program().tests;
    let mut titled = false;
    // The headers before this test are not pending.
    let mut shown = 0;
    for (index, test) in tests.iter().enumerate() {
      if test.kind == TestKind::Group || !self.matches(tests, index) {
        continue;
      }
      if self.only && test.kind != TestKind::Only {
        totals.ignored += 1;
        continue;
      }
      if !titled {
        print(suite.path.clone().into_bytes());
        titled = true;
      }
      for (level, position) in groups(tests, index) {
        if position >= shown
          && let Some(group) = tests.get(position)
        {
          let mut header = indent(level);
          header.extend_from_slice(group.name.as_bytes());
          print(header);
        }
      }
      shown = index + 1;
      match test.kind {
        TestKind::Skip => {
          skip(test, test.name.as_bytes());
          totals.skipped += 1;
        }
        TestKind::Todo => {
          let mut text = line(test.depth, Mark::Skipped, test.name.as_bytes());
          text.extend_from_slice(b" (todo)");
          print(text);
          totals.pending += 1;
        }
        _ => {
          let Ok(index) = u32::try_from(index) else { continue };
          let mut case = 0;
          while self.run_case(suite, test, index, case, totals) {
            case = case.saturating_add(1);
          }
        }
      }
    }
  }

  fn matches(&self, tests: &[Test], index: usize) -> bool {
    let Some(filter) = self.filter else { return true };
    let mut name = Vec::new();
    let around = groups(tests, index);
    let positions = around.iter().map(|&(_, position)| position).chain([index]);
    for (level, test) in positions.filter_map(|position| tests.get(position)).enumerate() {
      if level > 0 {
        name.push(b' ');
      }
      name.extend_from_slice(test.name.as_bytes());
    }
    name.truncate(NAME);
    contains(&name, filter)
  }

  /// Returns false when there are no more cases.
  fn run_case(&mut self, suite: &Suite, test: &Test, index: u32, case: u32, totals: &mut Totals) -> bool {
    let limit = match test.timeout {
      Some(own) if own > 0 && self.timeout > 0 => own,
      _ => self.timeout,
    };
    let start = Instant::now();
    self.alarm.start(limit);
    let mut outcome = peak_vm::run_test(&suite.program, index, case, &mut self.console, self.interrupted);
    self.alarm.stop();
    let time = start.elapsed().as_millis();
    if self.interrupted.load(Ordering::Relaxed) {
      // The signal can end a read, which must not fail in the next test.
      self.console.reopen();
      outcome.failure = Some(std::format!("it took more than {limit} ms").into_bytes());
      outcome.trace.detail = None;
    }
    finish(suite, test, case, outcome, time, totals)
  }
}

/// Shows the result of a case and counts it. Returns true if another follows.
fn finish(
  suite: &Suite,
  test: &Test,
  case: u32,
  mut outcome: TestOutcome,
  time: u128,
  totals: &mut Totals,
) -> bool {
  let event = outcome.trace.event;
  let title = std::mem::take(&mut outcome.trace.title);
  let name = if title.is_empty() { test.name.as_bytes() } else { &title };
  let passed_over = outcome.failure.is_none();
  if passed_over && event == TestEvent::NoCase && case > 0 {
    return false;
  }
  if passed_over && event == TestEvent::Skipped {
    skip(test, name);
    totals.skipped += 1;
    return false;
  }
  let mut reason = match passed_over && event == TestEvent::NoCase {
    true => Some(b"it has no cases".to_vec()),
    false => verdict(test, &outcome),
  };
  let started = matches!(event, TestEvent::Started | TestEvent::Passed);
  if test.kind == TestKind::Failing && started {
    if reason.is_some() {
      let mut text = line(test.depth, Mark::Known, name);
      text.extend_from_slice(b" (known failure)");
      print(text);
      totals.known += 1;
      return test.has_cases;
    }
    reason = Some(b"it passes now, remove .failing".to_vec());
    outcome.failure = None;
  }
  let Some(reason) = reason else {
    let mut text = line(test.depth, Mark::Passed, name);
    if time >= SLOW {
      text.extend_from_slice(std::format!(" ({time} ms)").as_bytes());
    }
    print(text);
    totals.passed += 1;
    return test.has_cases;
  };
  totals.failed += 1;
  let mut text = line(test.depth, Mark::Failed, name);
  if !reason.is_empty() {
    text.extend_from_slice(b": ");
    text.extend_from_slice(&reason);
  }
  print(text);
  if let Some(message) = &outcome.failure {
    let program = suite.program.program();
    let trace = &outcome.trace;
    let error = Runtime { path: &suite.path, program, trace, message, from_source: true };
    report_runtime(Stream::Output, &error);
  }
  // An error before the test starts would repeat for every case.
  test.has_cases && started
}

/// Why the test failed. An empty reason leaves the explanation to the error of
/// the program.
fn verdict(test: &Test, outcome: &TestOutcome) -> Option<Vec<u8>> {
  let event = outcome.trace.event;
  match (&outcome.failure, &test.stops) {
    (Some(error), Some(stops)) if event == TestEvent::Started && outcome.trace.detail.is_none() => {
      if contains(error, stops.as_bytes()) {
        return None;
      }
    }
    (Some(_), _) => return Some(Vec::new()),
    (None, _) if event != TestEvent::Passed => return Some(b"it did not run".to_vec()),
    (None, None) => return None,
    (None, Some(_)) => {}
  }
  let stops = test.stops.as_deref().unwrap_or_default();
  let mut reason = std::format!("expected it to stop with \"{stops}\"").into_bytes();
  reason.truncate(REASON);
  Some(reason)
}

/// The groups around a test and their positions, the outermost first.
fn groups(tests: &[Test], index: usize) -> Vec<(u32, usize)> {
  let depth = tests.get(index).map_or(0, |test| test.depth);
  let before = tests.get(..index).unwrap_or_default();
  let group = |level| {
    let found = before.iter().rposition(|test| test.kind == TestKind::Group && test.depth == level);
    found.map(|position| (level, position))
  };
  (0..depth).filter_map(group).collect()
}

fn contains(text: &[u8], part: &[u8]) -> bool {
  part.is_empty() || text.windows(part.len()).any(|window| window == part)
}

fn skip(test: &Test, name: &[u8]) {
  let mut text = line(test.depth, Mark::Skipped, name);
  match &test.reason {
    Some(reason) => text.extend_from_slice(std::format!(" (skip: {reason})").as_bytes()),
    None => text.extend_from_slice(b" (skip)"),
  }
  print(text);
}

fn print(mut text: Vec<u8>) {
  text.push(b'\n');
  Stream::Output.write(&text);
}
