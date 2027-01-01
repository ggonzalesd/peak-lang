use peak_bytecode::program::{Test, TestEvent, TestKind};
use peak_vm::{TestOutcome, Trace};

use super::{contains, groups, verdict};

fn outcome(failure: Option<&str>, event: TestEvent) -> TestOutcome {
  let failure = failure.map(|text| text.as_bytes().to_vec());
  TestOutcome { failure, trace: Trace { event, ..Trace::default() }, left: false, status: 0 }
}

#[test]
fn verdicts() {
  let plain = Test::default();
  let stops = Test { stops: Some("over".into()), ..Test::default() };
  let text = |test, outcome| verdict(test, &outcome).map(|reason| String::from_utf8(reason).unwrap());
  assert_eq!(text(&plain, outcome(None, TestEvent::Passed)), None);
  assert_eq!(text(&plain, outcome(None, TestEvent::Started)).as_deref(), Some("it did not run"));
  assert_eq!(text(&plain, outcome(Some("overflow"), TestEvent::Started)).as_deref(), Some(""));
  assert_eq!(text(&stops, outcome(Some("overflow"), TestEvent::Started)), None);
  assert_eq!(text(&stops, outcome(Some("overflow"), TestEvent::Waiting)).as_deref(), Some(""));
  let expected = Some("expected it to stop with \"over\"");
  assert_eq!(text(&stops, outcome(Some("zero"), TestEvent::Started)).as_deref(), expected);
  assert_eq!(text(&stops, outcome(None, TestEvent::Passed)).as_deref(), expected);
}

#[test]
fn groups_around_a_test() {
  let test = |kind, depth| Test { kind, depth, ..Test::default() };
  let (group, normal) = (TestKind::Group, TestKind::Normal);
  let tests = [test(group, 0), test(group, 1), test(normal, 2), test(group, 1), test(normal, 2)];
  assert_eq!(groups(&tests, 4), [(0, 0), (1, 3)]);
  assert_eq!(groups(&tests, 0), []);
  assert!(contains(b"abc", b"") && contains(b"abc", b"bc") && !contains(b"abc", b"abcd"));
}
