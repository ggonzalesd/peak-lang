//! If, if let and the branches of tests.

use crate::base::internal;
use crate::matching::deep::Bound;
use crate::matching::pattern::{PatternTest, is_deep, pattern_names};
use crate::recovery::consequence;
use crate::state::{Checker, Exits, GroupId, Invalid};
use peak_bytecode::program::types;
use peak_ir::{Expectation, Op, Region, Slot};
use peak_source::{Result, Span};
use peak_syntax::ast::{Condition, Conditional, ExprKind, Pattern, Statement, StatementKind, TestKind};

/// The instruction that holds the branches. It is pushed after them.
enum Head<'t> {
  If,
  Variant {
    pattern: &'t Pattern,
    test: PatternTest,
  },
  /// An `if let` with patterns inside others, which is already tested.
  Deep(Vec<Bound<'t>>),
  Stops,
  Prints,
  /// The position of its `Selected`.
  Test {
    selected: usize,
  },
}

struct Branches<'t> {
  head: Head<'t>,
  body: &'t [Statement],
  otherwise: &'t [Statement],
}

/// A local before the branches, or after the first one.
#[derive(Clone, Copy)]
struct Snapshot {
  group: GroupId,
  invalid: Option<Invalid>,
  escaped: bool,
}

impl<'t> Checker<'t> {
  /// An `if`, a test or the block of an `assert`.
  pub(crate) fn conditional(&mut self, node: &'t Statement) -> Result<Exits> {
    let mut saved = self.locals.len();
    let head = match self.attempt(|checker| checker.branch_head(node)) {
      Some(head) => head,
      None => return self.branches_alone(node),
    };
    let Some(Branches { head, body, otherwise }) = head else {
      return Ok(Exits::FALLS);
    };
    if matches!(head, Head::Deep(_)) {
      // The value of an `if let` keeps its place until the end of the block.
      saved = self.locals.len();
    }
    // Both branches start with the same permissions. Only paths reaching
    // the join can invalidate later reads or expose an alias.
    let before: Vec<Snapshot> = self
      .locals
      .iter()
      .map(|local| Snapshot {
        group: local.group,
        invalid: local.invalid,
        escaped: self.groups[local.group].escaped,
      })
      .collect();
    let outer = self.enter();
    let mut payload = 0;
    if let Head::Variant { pattern, test } = &head
      && test.variant.payload != types::EMPTY
    {
      payload = self.bind_payload(pattern, &test.variant)?;
      self.unpack_payload(pattern, &test.variant, payload)?;
    }
    if let Head::Deep(found) = &head {
      self.bind_found(found)?;
    }
    let mut left = Exits::NONE;
    let mut selected = None;
    if let Head::Test { selected: position } = head {
      self.test_body(node)?;
      selected = Some((position, self.tests.len() as u32));
    } else {
      left = self.block(body);
    }
    let after = self.restore_locals(&before, saved);
    let body = self.leave(outer);
    let (otherwise, right) = self.nested(|checker| Ok(checker.block(otherwise)))?;
    if let Some((position, end)) = selected
      && let Some(Op::Selected { count, .. }) = self.region.get_mut(position).map(|i| &mut i.op)
    {
      *count = end;
    }
    self.push_branches(head, body, otherwise, payload, node.start);
    self.merge_branches(&before, &after, left, right);
    Ok(left.or(right))
  }

  /// The condition failed. The branches can have errors of their own.
  fn branches_alone(&mut self, node: &'t Statement) -> Result<Exits> {
    let saved = self.locals.len();
    if let StatementKind::If(Conditional { condition, body, otherwise }) = &node.kind {
      self.block_level += 1;
      if let Condition::Pattern { pattern, .. } = condition {
        self.define_unknown(pattern_names(pattern), false);
      }
      self.block(body);
      self.locals.truncate(saved);
      self.block(otherwise);
    }
    Err(consequence())
  }

  /// Emits the condition. None for a test that is still to be written.
  fn branch_head(&mut self, node: &'t Statement) -> Result<Option<Branches<'t>>> {
    Ok(Some(match &node.kind {
      StatementKind::If(conditional) => {
        let head = match &conditional.condition {
          Condition::Pattern { pattern, value } => {
            let test = self.pattern_test(pattern, value)?;
            if is_deep(pattern) {
              Head::Deep(self.deep_condition(pattern, test.ty)?)
            } else {
              Head::Variant { pattern, test }
            }
          }
          Condition::Value(value) => {
            let found = self.expression(value)?;
            if found != types::BOOLEAN {
              return Err(self.mismatch(
                value.whole(),
                "C216",
                "The condition has to be",
                types::BOOLEAN,
                found,
              ));
            }
            Head::If
          }
        };
        Branches { head, body: &conditional.body, otherwise: &conditional.otherwise }
      }
      StatementKind::Expect { value, body } => {
        let ExprKind::Call { left, .. } = &value.kind else {
          return Err(internal("a block without its call"));
        };
        let stops = matches!(&left.kind, ExprKind::Member { name, .. } if &*name.text == "stops");
        let head = if stops { Head::Stops } else { Head::Prints };
        Branches { head, body, otherwise: &[] }
      }
      StatementKind::Test(test) => {
        let index = self.add_test(test);
        if test.kind == TestKind::Todo {
          return Ok(None);
        }
        let op = Op::Selected { first: index, count: 0 };
        let selected = self.emit(op, types::BOOLEAN, node.start);
        Branches { head: Head::Test { selected }, body: &test.body, otherwise: &[] }
      }
      _ => return Err(internal("not a conditional")),
    }))
  }

  /// Gives the second branch the locals that the first one had, and returns
  /// how the first one left them.
  fn restore_locals(&mut self, before: &[Snapshot], saved: usize) -> Vec<Snapshot> {
    let after = self
      .locals
      .iter()
      .zip(before)
      .map(|(local, before)| Snapshot {
        group: local.group,
        invalid: local.invalid,
        escaped: self.groups[before.group].escaped,
      })
      .collect();
    for (local, before) in self.locals.iter_mut().zip(before) {
      local.invalid = before.invalid;
      local.group = before.group;
    }
    for before in before {
      self.groups[before.group].escaped = before.escaped;
    }
    self.locals.truncate(saved);
    after
  }

  fn push_branches(&mut self, head: Head<'t>, body: Region, otherwise: Region, payload: Slot, span: Span) {
    match head {
      Head::Variant { pattern, test } => {
        let op = Op::IfVariant { tag: test.tag, slot: payload, body, otherwise };
        self.emit(op, test.variant.payload, pattern.start);
      }
      Head::Stops => {
        self.emit(Op::Stops { kind: Expectation::Stop, body }, types::EMPTY, span);
      }
      Head::Prints => {
        self.emit(Op::Prints(body), types::TEXT, span);
      }
      Head::If | Head::Deep(_) | Head::Test { .. } => {
        self.emit(Op::If { body, otherwise }, types::EMPTY, span);
      }
    }
  }

  fn merge_branches(&mut self, before: &[Snapshot], after: &[Snapshot], left: Exits, right: Exits) {
    let jumps = |exits: Exits| exits.falls || exits.breaks || exits.continues;
    for ((local, before), after) in self.locals.iter_mut().zip(before).zip(after) {
      let group = &mut self.groups[before.group];
      if !right.falls {
        local.invalid = before.invalid;
      }
      if left.falls && after.invalid.is_some() {
        local.invalid = after.invalid;
      }
      // A loop jump can carry an escaped reference past this join.
      if !jumps(right) {
        group.escaped = before.escaped;
      }
      if jumps(left) {
        group.escaped |= after.escaped;
      }
    }
    // A variable reassigned on one side can hold either record afterwards.
    for (i, after) in after.iter().enumerate() {
      let group = self.locals[i].group;
      if !left.falls || group == after.group {
        continue;
      }
      if right.falls {
        self.escape(group);
        self.escape(after.group);
        self.locals[i].group = 0;
      } else {
        self.locals[i].group = after.group;
      }
    }
  }
}
