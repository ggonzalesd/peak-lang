//! `peak test`: finds the tests, runs them and shows the results.

mod discovery;
mod report;
mod running;

use crate::Status;
use crate::arguments::TestOptions;
use crate::diagnostics::{Stream, print_error};

use discovery::Discovery;
use report::Totals;
use running::Runner;

pub(crate) fn test(options: &TestOptions<'_>) -> Status {
  let mut found = Discovery::new();
  if options.paths.is_empty() {
    found.add(".".as_ref(), true);
  }
  for path in &options.paths {
    found.add(path, true);
  }
  let Discovery { suites, only, broken, .. } = found;
  let mut totals = Totals { broken, ..Totals::default() };
  if !suites.is_empty() {
    let filter = options.filter.map(|filter| filter.as_encoded_bytes());
    let mut runner = match Runner::new(filter, only, options.timeout) {
      Ok(runner) => runner,
      Err(error) => {
        print_error(format_args!("peak: Cannot limit the time of a test: {error}"));
        return Status::Failure;
      }
    };
    for suite in &suites {
      runner.run(suite, &mut totals);
    }
  }
  if totals.total() == 0 && broken == 0 {
    Stream::Output.write(b"No tests found\n");
    return Status::Failure;
  }
  Stream::Output.write(totals.summary().as_bytes());
  let forbidden = options.ci && only;
  if forbidden {
    Stream::Output.write(b"Remove .only before publishing the tests\n");
  }
  match totals.failed > 0 || broken > 0 || forbidden {
    true => Status::Failure,
    false => Status::Success,
  }
}
