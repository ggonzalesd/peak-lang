//! Tests, cases and the blocks of assert.stops and assert.prints.

use crate::base::{error, internal};
use crate::calls::arguments::call_arguments;
use crate::state::{Checker, Exits};
use crate::testing::show::Detail;
use crate::using::Exit;
use peak_bytecode::program::{Test, TestKind as Kind, types};
use peak_ir::{Comparison, Event, Op};
use peak_source::{Result, Span};
use peak_syntax::ast::{ExprKind, Statement, StatementKind, TestKind, TestNode};

impl<'t> Checker<'t> {
  pub(crate) fn test_event(&mut self, event: Event, span: Span) {
    self.emit(Op::Event(event), types::EMPTY, span);
  }

  pub(crate) fn test_code(&mut self, start: Span, body: &'t [Statement]) -> Result<()> {
    let floor = self.loop_floor;
    self.loop_floor = self.loops.len();
    self.test_event(Event::Started, start);
    if self.block(body).falls {
      // The program ends here, so what the file and the groups opened closes too.
      self.close_from(0, Exit::Done, start)?;
      self.test_event(Event::Passed, start);
    }
    self.loop_floor = floor;
    Ok(())
  }

  /// The runner starts the program again for each case.
  pub(crate) fn test_case(&mut self, node: &'t Statement) -> Result<()> {
    let StatementKind::Test(test) = &node.kind else {
      return Err(internal("not a test"));
    };
    self.emit(Op::Case, types::BOOLEAN, node.start);
    let (body, ()) = self.nested(|checker| {
      checker.expected_expression(&test.title, types::TEXT)?;
      checker.emit(Op::Title, types::EMPTY, test.title.start);
      checker.test_code(node.start, &test.body)
    })?;
    self.emit(Op::If { body, otherwise: Vec::new() }, types::EMPTY, node.start);
    Ok(())
  }

  /// The program ends with the selected test, so the code after it never sees
  /// what its body moved.
  pub(crate) fn test_body(&mut self, node: &'t Statement) -> Result<()> {
    let StatementKind::Test(test) = &node.kind else {
      return Err(internal("not a test"));
    };
    let saved = self.testing;
    self.testing = true;
    if test.kind == TestKind::Group {
      self.test_depth += 1;
      self.block(&test.body);
      self.test_depth -= 1;
    } else {
      self.single_test(node, test)?;
    }
    self.testing = saved;
    Ok(())
  }

  fn single_test(&mut self, node: &'t Statement, test: &'t TestNode) -> Result<()> {
    if let Some(condition) = &test.condition {
      let found = self.expected_expression(condition, types::EMPTY)?;
      if found != types::BOOLEAN {
        return Err(self.mismatch(
          condition.whole(),
          "C216",
          "The condition has to be",
          types::BOOLEAN,
          found,
        ));
      }
      let (body, ()) = self.nested(|checker| {
        checker.test_event(Event::Skipped, node.start);
        Ok(())
      })?;
      self.emit(Op::If { body, otherwise: Vec::new() }, types::EMPTY, node.start);
    }
    match &test.cases {
      Some(cases) => {
        self.block_level += 1;
        self.repetition(cases, test.cases_start, Some(node))?;
        self.block_level -= 1;
        self.test_event(Event::NoCase, node.start);
        Ok(())
      }
      None => self.test_code(node.start, &test.body),
    }
  }

  pub(crate) fn add_test(&mut self, node: &'t TestNode) -> u32 {
    let kind = match node.kind {
      TestKind::Normal => Kind::Normal,
      TestKind::Skip => Kind::Skip,
      TestKind::Only => Kind::Only,
      TestKind::Todo => Kind::Todo,
      TestKind::Failing => Kind::Failing,
      TestKind::Group => Kind::Group,
    };
    self.tests.push(Test {
      kind,
      depth: self.test_depth,
      has_cases: node.cases.is_some(),
      name: node.name.to_string(),
      reason: node.reason.as_deref().map(str::to_owned),
      stops: node.stops.as_deref().map(str::to_owned),
      timeout: node.timeout,
    });
    (self.tests.len() - 1) as u32
  }

  /// The block of assert.stops can end at any point, so it counts as a branch.
  pub(crate) fn expectation(&mut self, node: &'t Statement) -> Result<Exits> {
    let StatementKind::Expect { value: call, .. } = &node.kind else {
      return Err(internal("not an expectation"));
    };
    let name = match &call.kind {
      ExprKind::Call { left, .. } => match &left.kind {
        ExprKind::Member { left: owner, name, .. } if self.is_assert(owner) => Some(name),
        _ => None,
      },
      _ => None,
    };
    let Some(name) = name else {
      return Err(error(node.start, "C100", "Expected ';'"));
    };
    let stops = &*name.text == "stops";
    if !stops && &*name.text != "prints" {
      return Err(error(name.span, "C327", "Only assert.stops and assert.prints have a block"));
    }
    if self.active.is_some() || !self.testing {
      let message = format!("Use assert.{} inside a test", name.text);
      return Err(error(node.start, "C327", message));
    }
    if !stops && call_arguments(call).is_empty() {
      return Err(error(call.close, "C104", "Expected the printed text"));
    }
    self.expected_text(call, 0, node.start)?;
    let expected = if stops { 0 } else { self.store_hidden(types::TEXT, node.start) };
    let floor = self.loop_floor;
    self.loop_floor = self.loops.len();
    self.conditional(node)?;
    self.loop_floor = floor;
    if !stops {
      self.compare_printed(expected, node.start)?;
    }
    Ok(Exits::FALLS)
  }

  fn compare_printed(&mut self, expected: u32, span: Span) -> Result<()> {
    let printed = self.store_hidden(types::TEXT, span);
    self.read_slot(types::TEXT, printed, span);
    self.read_slot(types::TEXT, expected, span);
    let op = Op::Compare { operator: Comparison::Equal, operand: types::TEXT };
    self.emit(op, types::BOOLEAN, span);
    let mut detail = Detail::default();
    let outer = self.begin_failure(None, span)?;
    self.show_value(&mut detail, "  printed:  ", types::TEXT, printed, None, span)?;
    self.show_value(&mut detail, "  expected: ", types::TEXT, expected, None, span)?;
    self.end_failure(&detail, outer, span);
    Ok(())
  }
}
