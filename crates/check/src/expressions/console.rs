//! `console`: what a program writes for the person who runs it.

use crate::base::error;
use crate::calls::arguments::{call_arguments, only_argument};
use crate::state::{Build, Checker};
use crate::types::WRITE_RESULT;
use peak_bytecode::program::{Type, types};
use peak_ir::Op;
use peak_source::{Result, Span};
use peak_syntax::ast::Expr;

const LOG_TYPE: &str = "(value, ...) -> void";
/// The methods of `console` and their types.
pub(crate) const CONSOLE: &[(&str, &str)] = &[
  ("log", LOG_TYPE),
  ("info", LOG_TYPE),
  ("warn", LOG_TYPE),
  ("error", LOG_TYPE),
  ("table", "(rows: T[]) -> void"),
  ("timer", "(label: string) -> Close"),
  ("debug", "<T: Display>(value: T) -> T"),
];

impl<'t> Checker<'t> {
  /// Nobody handles the error of a log: the program stops, and the one that
  /// wants it has `stdout`.
  pub(crate) fn console_method(&mut self, method: &str, call: &'t Expr, span: Span) -> Result<Type> {
    match method {
      "debug" => return self.debug_value(call, span),
      "timer" => return self.start_timer(call, span),
      "table" => return self.write_table(call, span),
      _ => {}
    }
    self.logged_values(call)?;
    let op = if matches!(method, "warn" | "error") { Op::WriteError } else { Op::Write };
    self.write_or_stop(op, span)?;
    self.origin = 0;
    Ok(types::VOID)
  }

  fn write_or_stop(&mut self, op: Op, span: Span) -> Result<()> {
    self.emit(op, WRITE_RESULT, span);
    self.unwrap_result(WRITE_RESULT, false, span)
  }

  /// Writes the place and the value, which goes on as if nobody looked.
  fn debug_value(&mut self, call: &'t Expr, span: Span) -> Result<Type> {
    let argument = only_argument(call)?;
    let ty = self.expected_expression(argument, types::EMPTY)?;
    self.require_text(ty, argument, "C236")?;
    self.emit(Op::Duplicate, ty, span);
    if !self.display_value(ty, span)? {
      self.format_number(ty, span);
      self.emit(Op::Concat(1), types::TEXT, span);
    }
    let path = self.tree.files.get(span.file as usize).map_or("", |path| &**path);
    self.emit(Op::Text(format!("{path}:{}: ", span.line).into()), types::TEXT, span);
    self.call_prelude("debug_line", &[], span)?;
    self.write_or_stop(Op::WriteError, span)?;
    self.emit(Op::Drop, types::EMPTY, span);
    Ok(ty)
  }

  /// One printable value, or a text with all of them and a space between each two.
  fn logged_values(&mut self, call: &'t Expr) -> Result<()> {
    let arguments = call_arguments(call);
    if arguments.is_empty() {
      self.emit(Op::Text("".into()), types::TEXT, call.start);
    }
    for (index, argument) in arguments.iter().enumerate() {
      if index > 0 {
        self.emit(Op::Text(" ".into()), types::TEXT, argument.start);
      }
      let ty = self.expected_expression(argument, types::EMPTY)?;
      if !self.display_value(ty, argument.start)? {
        let code = if ty == types::VOID { "C292" } else { "C236" };
        self.require_text(ty, argument, code)?;
        self.format_number(ty, argument.start);
      }
    }
    if arguments.len() > 1 {
      self.emit(Op::Concat(arguments.len() as u32 * 2 - 1), types::TEXT, call.start);
    }
    Ok(())
  }

  /// Only its `close` writes the time, so somebody has to close it.
  fn start_timer(&mut self, call: &'t Expr, span: Span) -> Result<Type> {
    let opens = self.opening == Some(call.mark);
    let argument = only_argument(call)?;
    let found = self.expected_expression(argument, types::TEXT)?;
    if found != types::TEXT {
      return Err(self.wrong_argument(argument, (1, Some("label")), "timer", (types::TEXT, found)));
    }
    if !opens {
      let message = "A timer ends with its block. Write 'using _ = console.timer(\"load\");'";
      return Err(error(call.whole(), "C341", message));
    }
    self.call_prelude("start_timer", &[], span)
  }

  /// A row for each value of the list, and a column for each field.
  fn write_table(&mut self, call: &'t Expr, span: Span) -> Result<Type> {
    let argument = only_argument(call)?;
    let list = self.expected_expression(argument, types::EMPTY)?;
    let element = if self.is_list(list) { self.layout(self.payload_type(list, 0)) } else { types::EMPTY };
    let columns = self.columns(element);
    if columns.is_empty() {
      let found = self.short_type(list);
      let message = format!("A table needs a list of structs or tuples, found {found}");
      return Err(error(argument.whole(), "C210", message));
    }
    for &(index, _) in &columns {
      self.require_text(self.payload_type(element, index), argument, "C236")?;
    }
    for (_, name) in &columns {
      self.emit(Op::Text(name.as_str().into()), types::TEXT, span);
    }
    let texts = self.list_type(types::TEXT, 0);
    self.emit(Op::List { count: columns.len() as u32 }, texts, span);
    self.call_prelude("table_text", &[list], span)?;
    self.write_or_stop(Op::Write, span)?;
    self.origin = 0;
    Ok(types::VOID)
  }

  /// The position and the name of each field that is not private.
  fn columns(&self, ty: Type) -> Vec<(usize, String)> {
    if ty <= types::VOID || !self.is_struct(ty) {
      return Vec::new();
    }
    let fields = self.members(ty).iter().enumerate().filter(|(_, field)| !field.restricted);
    fields.map(|(index, _)| (index, self.field_name(ty, index))).collect()
  }

  /// Replaces a struct with the texts of its columns.
  pub(crate) fn cells_of(&mut self, ty: Type, span: Span) -> Result<Type> {
    self.call_built(Build::Cells, self.layout(ty), span)?;
    Ok(self.list_type(types::TEXT, 0))
  }

  /// The body of the function for one type.
  pub(crate) fn build_cells(&mut self, ty: Type, span: Span) -> Result<()> {
    let columns = self.columns(ty);
    for &(index, _) in &columns {
      let field = self.payload_type(ty, index);
      self.read_field(0, ty, index as u32, span);
      if !self.display_value(field, span)? {
        self.format_number(field, span);
        self.emit(Op::Concat(1), types::TEXT, span);
      }
    }
    let texts = self.list_type(types::TEXT, 0);
    self.emit(Op::List { count: columns.len() as u32 }, texts, span);
    self.emit(Op::Return, types::EMPTY, span);
    Ok(())
  }
}
