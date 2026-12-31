//! Writes the methods of a mock.

use crate::base::internal;
use crate::built::helpers::joined;
use crate::functions::lookup::Method;
use crate::state::Checker;
use crate::types::insert_field;
use crate::variables::hidden;
use peak_bytecode::program::{Type, types};
use peak_ir::{FunctionId, Op, Slot};
use peak_source::{Result, Span};

impl<'t> Checker<'t> {
  /// Records the arguments, and stops if the test has no response for the call.
  pub(crate) fn build_mock(&mut self, function: FunctionId) -> Result<()> {
    let built = self.function(function);
    let (span, mock, name, result, node) =
      (built.span, built.owner, built.name.clone(), built.result, built.node);
    let parameters = built.parameters.clone();
    for &ty in &parameters {
      self.add_local(hidden(ty));
    }
    let field = self.find_member(mock, &name).ok_or_else(|| internal("a mock without its method"))?;
    let method = self.payload_type(mock, field);
    self.read_field(0, mock, field as u32, span);
    let mut fields = Vec::new();
    let mut order = Vec::new();
    for (i, &ty) in parameters.iter().enumerate().skip(1) {
      let parameter = node.and_then(|node| node.parameters.get(i));
      let parameter = parameter.ok_or_else(|| internal("a mock without parameters"))?;
      insert_field(&mut fields, &mut order, &parameter.name)?;
      self.read_slot(ty, i as Slot, span);
    }
    let calls = self.payload_type(method, 0);
    let record = self.payload_type(calls, 0);
    self.emit(Op::Struct { order }, record, span);
    let record = self.mock_call(method, "record")?;
    self.call_method(record, types::EMPTY, span)?;
    if result != types::VOID {
      self.emit(Op::Drop, types::EMPTY, span);
      self.read_field(0, mock, field as u32, span);
      // "mock Mailer" gives "Mailer.send".
      let written = self.definition(mock).name.clone();
      let written = written.as_deref().and_then(|text| text.get("mock ".len()..));
      let written = written.ok_or_else(|| internal("a mock without a name"))?;
      self.emit_text(&joined(written, ".", &name), span);
      self.stop_on_problem(method, span)?;
      self.read_field(0, mock, field as u32, span);
      let respond = self.mock_call(method, "respond")?;
      self.call_method(respond, types::EMPTY, span)?;
    }
    self.emit(Op::Return, types::EMPTY, span);
    Ok(())
  }

  fn mock_call(&mut self, ty: Type, name: &str) -> Result<Method> {
    let method = self.find_method(ty, name)?;
    method.ok_or_else(|| internal("a method of a mock is missing"))
  }

  fn stop_on_problem(&mut self, method: Type, span: Span) -> Result<()> {
    let problem = self.mock_call(method, "problem")?;
    let ty = self.call_method(problem, types::EMPTY, span)?;
    let problem = self.store_hidden(ty, span);
    self.read_slot(types::TEXT, problem, span);
    self.emit_text("", span);
    let op = Op::Compare { operator: peak_ir::Comparison::Different, operand: types::TEXT };
    self.emit(op, types::BOOLEAN, span);
    let (body, ()) = self.nested(|checker| {
      checker.read_slot(types::TEXT, problem, span);
      checker.emit_text("", span);
      checker.emit(Op::Assert, types::EMPTY, span);
      Ok(())
    })?;
    self.emit(Op::If { body, otherwise: Vec::new() }, types::EMPTY, span);
    Ok(())
  }
}
