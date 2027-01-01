//! What a name means: a variable, a function, a type or a stream.

use crate::base::{error, internal};
use crate::calls::arguments::{call_arguments, only_argument, unexpected_argument};
use crate::expressions::binary::number_name;
use crate::expressions::expression::{ChainKind, require, upcoming};
use crate::functions::lookup::Method;
use crate::imports::builtin_module;
use crate::notes::Meaning;
use crate::offers::Place;
use crate::recovery::consequence;
use crate::state::{Chain, Checker, Kind};
use crate::types::WRITE_RESULT;
use peak_bytecode::number;
use peak_bytecode::program::{Type, types};
use peak_ir::{Op, VariableId};
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{Expr, ExprKind, ItemKind, Module, Name, TypeNode};

const LOG_TYPE: &str = "(value, ...) -> void";
const CONSOLE: &[(&str, &str)] = &[
  ("log", LOG_TYPE),
  ("info", LOG_TYPE),
  ("warn", LOG_TYPE),
  ("error", LOG_TYPE),
  ("debug", "<T: Display>(value: T) -> T"),
];

impl<'t> Checker<'t> {
  /// `console.log`, `stdout.write_line` and `stdin.read_line().await`.
  pub(crate) fn stream_method(&mut self, name: &str, node: &'t Expr, chain: &mut Chain<'t>) -> Result<Type> {
    let ExprKind::Name { name: written, .. } = &node.kind else {
      return Err(internal("a stream that is not a name"));
    };
    let next = require(chain, ChainKind::Member, written.after, '.')?;
    let ExprKind::Member { name: method, .. } = &next.kind else {
      return Err(internal("not a member"));
    };
    let input = name == "stdin";
    let known: &[(&str, &str)] = match name {
      "stdin" => &[("read_line", "() -> Option<string> ! IoError")],
      "console" => CONSOLE,
      _ => &[("write_line", "(text: string) -> void ! IoError")],
    };
    let found = known.iter().find(|(known, _)| *known == &*method.text);
    if self.notes.is_some() {
      let owner = match name {
        "stdin" => "stdin",
        "console" => "console",
        _ => "stdout",
      };
      if self.at_cursor(method) {
        self.offer_given(Place::Member, owner, Meaning::Method, known);
      } else if let Some((_, detail)) = found {
        self.note_given(method, owner, Meaning::Method, || (*detail).to_owned());
      }
    }
    if found.is_none() {
      let names: Vec<_> = known.iter().map(|(name, _)| format!("'{name}'")).collect();
      let expected = match names.split_last() {
        Some((last, [first, rest @ ..])) => {
          let rest: String = rest.iter().map(|name| format!(", {name}")).collect();
          format!("{first}{rest} or {last}")
        }
        _ => names.concat(),
      };
      return Err(error(method.span, "C102", format!("Expected {expected}")));
    }
    let call = require(chain, ChainKind::Call, method.after, '(')?;
    if input {
      return self.read_line(call, node, chain);
    }
    if name == "console" {
      return self.console_method(&method.text, call, node.start);
    }
    let argument = only_argument(call)?;
    if self.expected_expression(argument, types::EMPTY)? != types::TEXT {
      return Err(error(argument.start, "C208", "write_line expects a string"));
    }
    let op = if name == "stderr" { Op::WriteError } else { Op::Write };
    self.emit(op, WRITE_RESULT, node.start);
    self.origin = 0;
    Ok(WRITE_RESULT)
  }

  /// Nobody handles the error of a log: the program stops, and the one that
  /// wants it has `stdout`.
  fn console_method(&mut self, method: &str, call: &'t Expr, span: Span) -> Result<Type> {
    if method == "debug" {
      return self.debug_value(call, span);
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

  /// `stdin.read_line().await`
  fn read_line(&mut self, call: &'t Expr, node: &'t Expr, chain: &mut Chain<'t>) -> Result<Type> {
    if !call_arguments(call).is_empty() {
      return Err(error(unexpected_argument(call, 0), "C100", "Too many arguments"));
    }
    let wait = require(chain, ChainKind::Await, call.after, '.')?;
    self.require_async(wait.mark)?;
    // The machine can only leave the `.await` of a task.
    if self.has_open() {
      let task = self.call_prelude("read_line", &[], node.start)?;
      return self.await_value(task, wait);
    }
    self.emit(Op::ReadLine, crate::types::LINE_RESULT, node.start);
    Ok(crate::types::LINE_RESULT)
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

  /// `code` is the one of the error for a type without `Display`.
  pub(crate) fn require_text(&mut self, ty: Type, value: &Expr, code: &'static str) -> Result<()> {
    let Some(part) = self.part_without_text(ty)? else { return Ok(()) };
    self.reject_parameter(part, "print it", value.start)?;
    let message = match self.kind(part) {
      _ if part == types::VOID => "void has no value to print".to_owned(),
      _ if self.is_named(part) => {
        format!("Implement 'Display' for '{}' to print it", clip(&self.type_text(part), 150))
      }
      Some(Kind::Function | Kind::Method { .. }) => "A function has no text. Call it with (...)".to_owned(),
      Some(Kind::Task) => "A task has no text. Use '.await' to get its value".to_owned(),
      Some(Kind::Record) => "An anonymous struct has no text. Print its fields".to_owned(),
      _ => "This value has no text".to_owned(),
    };
    Err(error(value.whole(), code, message))
  }

  /// A conversion that can lose the value returns a Result.
  pub(crate) fn conversion(&mut self, to: Type, call: &'t Expr) -> Result<Type> {
    let argument = only_argument(call)?;
    let from = self.expected_expression(argument, types::EMPTY)?;
    self.origin = 0;
    if from == types::TEXT {
      let name = number_name(to)?;
      let message = format!("Use {name}.parse(text) to read a number");
      return Err(error(argument.start, "C296", message));
    }
    if !number::is_number(from) && from != types::CHAR {
      return Err(error(argument.start, "C296", "Expected a number to convert"));
    }
    let lossy =
      (from == types::CHAR && number::is_float(to)) || (to == types::CHAR && number::is_float(from));
    if from != to && lossy {
      return Err(error(argument.start, "C296", "Only integers convert to and from char"));
    }
    if from == to {
      return Ok(to);
    }
    let safe = contains_all(from, to);
    let result =
      if safe { to } else { self.standard_enum(Kind::Result, to, crate::types::CAST_ERROR, call.mark)? };
    let op = if safe { Op::Convert { from } } else { Op::ConvertChecked { from } };
    self.emit(op, result, call.mark);
    Ok(result)
  }

  pub(crate) fn note_limit(&self, name: &Name, ty: Type) {
    self.note_given(name, "number", Meaning::Method, || {
      let text = self.type_text(ty);
      match &*name.text {
        "parse" => format!("(string) -> {text} ! ParseError"),
        "wrap" => format!("(value) -> {text}"),
        _ => format!(": {text}"),
      }
    });
  }

  /// `int.min`, `int.max`, `int.parse` and `int.wrap`.
  pub(crate) fn number_member(&mut self, ty: Type, chain: &mut Chain<'t>, after: Span) -> Result<Type> {
    let next = require(chain, ChainKind::Member, after, '.')?;
    let ExprKind::Member { name, .. } = &next.kind else {
      return Err(internal("not a member"));
    };
    if ty == types::CHAR {
      return Err(error(name.span, "C102", "Convert with char(...)"));
    }
    let smallest = &*name.text == "min";
    let integer = number::is_integer(ty);
    self.note_limit(name, ty);
    if integer && (smallest || &*name.text == "max") {
      let limit = if smallest { number::minimum(ty) } else { number::maximum(ty) };
      self.emit(Op::Integer { number: limit, large: None }, ty, name.span);
      return Ok(ty);
    }
    let parse = &*name.text == "parse";
    if !parse && (!integer || &*name.text != "wrap") {
      let wanted = if integer { "'parse', 'wrap', 'min' or 'max'" } else { "'parse'" };
      return Err(error(name.span, "C102", format!("Expected {wanted}")));
    }
    let argument = only_argument(require(chain, ChainKind::Call, name.after, '(')?)?;
    let from = self.expected_expression(argument, types::EMPTY)?;
    self.origin = 0;
    if parse {
      if from != types::TEXT {
        return Err(error(argument.start, "C208", "parse expects a string"));
      }
      let result = self.standard_enum(Kind::Result, ty, crate::types::PARSE_ERROR, name.after)?;
      self.emit(Op::Parse, result, name.span);
      return Ok(result);
    }
    if !number::is_integer(from) {
      return Err(error(argument.start, "C296", "wrap expects an integer"));
    }
    if from != ty {
      self.emit(Op::Wrap { from }, ty, name.span);
    }
    Ok(ty)
  }

  pub(crate) fn name_expression(&mut self, node: &'t Expr, chain: &mut Chain<'t>) -> Result<Type> {
    let ExprKind::Name { name, ty: written } = &node.kind else {
      return Err(internal("not a name"));
    };
    if let Some(ty) = self.variable_value(name)? {
      return Ok(ty);
    }
    let member = upcoming(chain, ChainKind::Member).is_some();
    if matches!(&*name.text, "Some" | "None" | "Ok" | "Err") {
      return self.standard_constructor(node, chain);
    }
    if let Some(import) = self.find_import(&name.text)
      && import.module == Module::Builtin
    {
      return self.stream_method(&import.name, node, chain);
    }
    let declared = self.is_space(&name.text) || self.is_type_name(&name.text);
    if member && &*name.text == "console" && !declared {
      return self.stream_method("console", node, chain);
    }
    if member
      && !declared
      && let Some(library) = builtin_module(&name.text)
    {
      let message = format!("Import '{}' from \"{library}\" first", name.text);
      return Err(error(name.span, "C207", message));
    }
    self.named_expression(name, written.as_deref(), chain)
  }

  fn variable_value(&mut self, name: &Name) -> Result<Option<Type>> {
    if let Some(at) = self.find_local(&name.text) {
      self.note_local(name, at);
      self.require_live(at, name.span)?;
      let local = &self.locals[at];
      let (ty, group, variable) = (local.ty, local.group, local.variable);
      let captured = self.is_captured(at);
      // An anonymous function in main code shares it like any other function.
      if captured && let Some(variable) = variable {
        self.use_global(variable);
        self.get_global(variable, ty, name.span);
        return Ok(Some(ty));
      }
      self.origin = if captured { 0 } else { group };
      self.read_local(at, false, name.span)?;
      return Ok(Some(ty));
    }
    let Some(variable) = self.find_global(&name.text) else {
      return Ok(None);
    };
    self.note_global(name, variable);
    self.require_known(variable)?;
    self.use_global(variable);
    let ty = self.variables[variable as usize].ty;
    self.get_global(variable, ty, name.span);
    Ok(Some(ty))
  }

  fn get_global(&mut self, variable: VariableId, ty: Type, span: Span) {
    let place = peak_ir::Place { slot: 0, variable: Some(variable), shared: None };
    self.emit(Op::Get { place, unopened: false }, ty, span);
  }

  /// The type that a name before a dot or a call stands for, and whether its
  /// type arguments are still unknown.
  fn named_value_type(
    &mut self,
    name: &Name,
    written: Option<&'t TypeNode>,
    member: bool,
  ) -> Result<(Type, bool, bool)> {
    let generic = if member { self.find_generic(&name.text) } else { None };
    // Without arguments, infer them from the values and the context.
    let open = generic.is_some() && written.is_none();
    if open
      && let Some(id) = generic
      && matches!(self.generics[id].item.kind, ItemKind::Alias { .. })
    {
      self.applied_type(id, name, &[])?;
    }
    let named = match generic {
      None => self.named_type(name)?,
      Some(id) => match written {
        Some(written) => self.applied_type(id, &written.name, crate::types::written_arguments(written))?,
        None => {
          self.note_type(name);
          self.generics[id].this.ok_or_else(|| internal("a generic type without type"))?
        }
      },
    };
    Ok((named, open, generic.is_some()))
  }

  /// The cursor is after the name of a type, or of something unknown.
  fn offer_type(&mut self, ty: Type) -> Result<Type> {
    if ty != types::EMPTY {
      self.offer_statics(ty)?;
    }
    Err(consequence())
  }

  fn named_expression(
    &mut self,
    name: &'t Name,
    written: Option<&'t TypeNode>,
    chain: &mut Chain<'t>,
  ) -> Result<Type> {
    let member = upcoming(chain, ChainKind::Member).is_some();
    let (mut named, open, generic) = self.named_value_type(name, written, member)?;
    let mut number_type = number::from_name(&name.text);
    // A variant goes before a method, and int.max before one of an interface.
    if named == types::EMPTY && member {
      named = match &*name.text {
        _ if number_type != types::EMPTY => number_type,
        "string" => types::TEXT,
        "bool" => types::BOOLEAN,
        _ => types::EMPTY,
      };
    }
    let method = match chain.nodes.get(chain.next).map(|next| &next.kind) {
      Some(ExprKind::Member { name, .. }) if member => Some(name),
      _ => None,
    };
    if method.is_some_and(|method| self.at_cursor(method)) {
      return self.offer_type(if named == types::EMPTY { number_type } else { named });
    }
    if let Some(method) = method {
      self.require_declared(&method.text)?;
    }
    if named != types::EMPTY
      && let Some(method) = method
    {
      let variant = self.is_enum(named) && self.find_member(named, &method.text).is_some();
      let parameter = self.scope.iter().any(|entry| entry.name == name.text);
      let limit =
        number::is_number(named) && !parameter && matches!(&*method.text, "min" | "max" | "parse" | "wrap");
      if !variant && !limit && !self.is_struct(named) && self.find_method(named, &method.text)?.is_some() {
        let next = require(chain, ChainKind::Member, name.after, '.')?;
        return self.method_call(named, open, next, false, chain);
      }
    }
    if named >= types::FIRST_ENUM && member {
      if !generic && written.is_some() {
        let message = format!("'{}' has no type parameters", name.text);
        return Err(error(name.span, "C315", message));
      }
      if self.is_enum(named) {
        return self.constructor(named, open, chain, name.after);
      }
      if !self.is_struct(named) {
        self.reject_parameter(named, "use its members", name.span)?;
        return Err(error(name.span, "C215", "Expected a struct or an enum"));
      }
      let next = require(chain, ChainKind::Member, name.after, '.')?;
      return self.method_call(named, open, next, false, chain);
    }
    if let Some(ty) = self.named_call(name, written, chain)? {
      return Ok(ty);
    }
    if !member
      && named == types::EMPTY
      && let Some(function) = self.find_function(types::EMPTY, &name.text)
    {
      return self.function_reference(name, function);
    }
    if number::is_number(named) || named == types::CHAR {
      number_type = named;
    }
    if number_type != types::EMPTY && member {
      return self.number_member(number_type, chain, name.after);
    }
    if number_type != types::EMPTY
      && let Some(arguments) = upcoming(chain, ChainKind::Call)
    {
      chain.next += 1;
      return self.conversion(number_type, arguments);
    }
    if member && self.find_interface(&name.text).is_some() {
      let message = format!("'{}' is an interface. Call its methods on a type or a value", name.text);
      return Err(error(name.span, "C325", message));
    }
    if &*name.text == "this" {
      return Err(error(name.span, "C260", "No 'this' receiver in this function"));
    }
    Err(self.unknown_value(name, !member && upcoming(chain, ChainKind::Call).is_some()))
  }

  /// A call of a function with this name, or of one that only the prelude has.
  fn named_call(
    &mut self,
    name: &Name,
    written: Option<&'t TypeNode>,
    chain: &mut Chain<'t>,
  ) -> Result<Option<Type>> {
    let Some(call) = upcoming(chain, ChainKind::Call) else {
      return Ok(None);
    };
    let prelude = self.module == self.prelude();
    if prelude && matches!(&*name.text, "describe" | "differ" | "mix_hash") {
      chain.next += 1;
      let mut ty = types::EMPTY;
      for argument in crate::calls::arguments::call_arguments(call) {
        ty = self.expected_expression(argument, types::EMPTY)?;
      }
      if &*name.text == "mix_hash" {
        self.hash_value(ty, name.span)?;
        return Ok(Some(types::INTEGER));
      }
      if &*name.text == "differ" {
        self.differ_values(ty, name.span)?;
      } else {
        self.describe_value(ty, name.span)?;
      }
      return Ok(Some(types::TEXT));
    }
    let Some(function) = self.find_function(types::EMPTY, &name.text) else {
      return Ok(None);
    };
    self.note_function(name, function);
    chain.next += 1;
    if !self.function(function).scope.is_empty() {
      let method = Method { function, known: Vec::new() };
      let hint = self.final_type(chain);
      return self.generic_call(method, call, types::EMPTY, false, written, hint).map(Some);
    }
    if written.is_some() {
      let message = format!("'{}' has no type parameters", name.text);
      return Err(error(name.span, "C315", message));
    }
    self.call_function(function, call, false, false).map(Some)
  }

  fn function_reference(&mut self, name: &Name, function: peak_ir::FunctionId) -> Result<Type> {
    if !self.function(function).scope.is_empty() {
      let text = &name.text;
      let message = format!("'{text}' has type parameters. Call it inside a function, as in x => {text}(x)");
      return Err(error(name.span, "C330", message));
    }
    self.note_function(name, function);
    self.use_function(function, name.span);
    let ty = self.signature_type(function, false);
    Ok(self.closure(ty, function, name.span))
  }
}

/// Every value of the first type has a value in the second.
pub(crate) fn contains_all(from: Type, to: Type) -> bool {
  number::is_float(to) || (!number::is_float(from) && number::widens(from, to))
}
