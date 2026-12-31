//! Tests, cases and the blocks of assert.stops and assert.prints.

use crate::base::missing;
use crate::state::{Checker, Exits};
use peak_ir::Event;
use peak_source::{Result, Span};
use peak_syntax::ast::{Statement, TestNode};

impl<'t> Checker<'t> {
  pub(crate) fn test_event(&mut self, event: Event, span: Span) {}

  pub(crate) fn test_code(&mut self, start: Span, body: &'t [Statement]) -> Result<()> {
    Err(missing("test_code"))
  }

  pub(crate) fn test_case(&mut self, node: &'t Statement) -> Result<()> {
    Err(missing("test_case"))
  }

  pub(crate) fn test_body(&mut self, node: &'t Statement) -> Result<()> {
    Err(missing("test_body"))
  }

  pub(crate) fn add_test(&mut self, node: &'t TestNode) -> u32 {
    0
  }

  pub(crate) fn expectation(&mut self, node: &'t Statement) -> Result<Exits> {
    Err(missing("expectation"))
  }
}
