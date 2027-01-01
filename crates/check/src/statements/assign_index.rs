//! Assignments to the positions of a value.

use crate::base::{error, internal};
use crate::calls::overload::Choice;
use crate::state::{Checker, Literal};
use crate::statements::assign::Assignment;
use crate::statements::bindings::value_span;
use peak_bytecode::program::{Type, types};
use peak_ir::Op;
use peak_source::{Result, clip};
use peak_syntax::ast::ExprKind;

impl<'t> Checker<'t> {
  /// Writes with `IndexSet`. `a[k] += b` also reads with `Index`, and
  /// evaluates a and k only once.
  pub(crate) fn assign_key(&mut self, node: Assignment<'t>, owner: Type, choices: &[Choice]) -> Result<()> {
    let target = node.target;
    let mut key = types::EMPTY;
    let (method, chosen) = self.key_method(owner, choices, target, &mut key)?;
    let wanted = choices.get(chosen).and_then(|choice| choice.arguments.get(1).copied());
    let wanted = wanted.ok_or_else(|| internal("IndexSet without a value type"))?;
    let mark = target.mark;
    let value = match node.operator {
      Some(operator) => {
        let key_slot = self.store_hidden(key, mark);
        let slot = self.store_hidden(owner, mark);
        for _ in 0..2 {
          self.read_slot(owner, slot, mark);
          self.read_slot(key, key_slot, mark);
        }
        let readers = self.operator_methods(owner, "Index")?;
        let reader = self.choose(&readers, key, Literal::default());
        let Some(reader) = readers.get(reader) else {
          let text = self.type_text(owner);
          let message = format!("Implement 'Index' for '{}' to read the position", clip(&text, 150));
          return Err(error(mark, "C303", message));
        };
        let element = self.call_method(reader.method.clone(), owner, mark)?;
        let value = self.compound_value(element, operator, node)?;
        self.escape(self.origin);
        value
      }
      None => {
        let (value, source) = self.transfer(node.value, wanted)?;
        self.escape(source);
        value
      }
    };
    if value != wanted {
      return Err(self.mismatch(value_span(node.value), "C305", "This element is", wanted, value));
    }
    self.call_method(method, owner, mark)?;
    self.emit(Op::Drop, types::EMPTY, mark);
    Ok(())
  }

  pub(crate) fn assign_index(&mut self, node: Assignment<'t>) -> Result<()> {
    let target = node.target;
    let ExprKind::Index { left, .. } = &target.kind else {
      return Err(internal("not a position"));
    };
    let owner = self.expected_expression(left, types::EMPTY)?;
    self.reject_copy(left, target.mark)?;
    let choices = self.operator_methods(owner, "IndexSet")?;
    if !choices.is_empty() {
      return self.assign_key(node, owner, &choices);
    }
    let mark = target.mark;
    if self.is_named(owner) && !self.operator_methods(owner, "Index")?.is_empty() {
      let text = self.type_text(owner);
      let message = format!("Implement 'IndexSet' for '{}' to assign to its positions", clip(&text, 150));
      return Err(error(mark, "C303", message));
    }
    if !self.is_list(owner) {
      return Err(error(mark, "C303", "Expected a list or an array before the position"));
    }
    self.write_list(owner, "", mark)?;
    self.index_operand(target)?;
    self.known_position(owner, target)?;
    let element = self.payload_type(owner, 0);
    let value = match node.operator {
      Some(operator) => {
        self.emit(Op::IndexKeep, element, mark);
        let value = self.compound_value(element, operator, node)?;
        self.escape(self.origin);
        value
      }
      None => {
        let (value, source) = self.transfer(node.value, element)?;
        self.escape(source);
        value
      }
    };
    if value != element {
      return Err(self.mismatch(value_span(node.value), "C305", "This element is", element, value));
    }
    if value >= types::FIRST_ENUM
      && let Some(function) = self.active_mut()
    {
      function.stores_reference = true;
    }
    self.emit(Op::SetIndex, types::EMPTY, mark);
    Ok(())
  }
}
