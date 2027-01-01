//! Compares, hashes and describes a value with the function that fits its type.

use crate::functions::lookup::Method;
use crate::state::{Build, Checker, Function, Kind};
use peak_bytecode::program::{Type, types};
use peak_ir::{Comparison, FunctionId, Op};
use peak_source::{Result, Span};

impl<'t> Checker<'t> {
  /// The body of the function is written after checking the program.
  pub(crate) fn call_built(&mut self, build: Build, ty: Type, span: Span) -> Result<()> {
    let function = self.built_function(build, ty, span);
    self.call_method(Method { function, known: Vec::new() }, types::EMPTY, span)?;
    Ok(())
  }

  pub(crate) fn built_function(&mut self, build: Build, ty: Type, span: Span) -> FunctionId {
    let found = self
      .functions
      .iter()
      .position(|function| function.build == build && function.parameters.first() == Some(&ty));
    match found {
      Some(index) => index as FunctionId,
      None => self.add_built(build, ty, span),
    }
  }

  fn add_built(&mut self, build: Build, ty: Type, span: Span) -> FunctionId {
    let count =
      if matches!(build, Build::Describe | Build::Show | Build::Cells | Build::Hash | Build::Unheard) {
        1
      } else {
        2
      };
    let result = match build {
      Build::Cells => self.list_type(types::TEXT, 0),
      Build::Equal => types::BOOLEAN,
      Build::Hash => types::INTEGER,
      // It never returns: the value is always an error.
      Build::Unheard => self.payload_type(ty, 0),
      _ => types::TEXT,
    };
    let index = self.next_function();
    self.functions.push(Function {
      name: "".into(),
      node: None,
      origin: None,
      scope: Default::default(),
      is_abstract: self.is_abstract(ty),
      module: self.prelude(),
      position: 0,
      result,
      owner: types::EMPTY,
      implementation: None,
      defaults: Vec::new(),
      contract: None,
      references: [types::EMPTY; 2],
      writes: Vec::new(),
      writes_in: None,
      fresh_result: false,
      receiver: false,
      restricted: false,
      fallible: false,
      is_async: false,
      generator: None,
      parameters: vec![ty; count],
      body: Vec::new(),
      calls: Vec::new(),
      receiver_calls: Vec::new(),
      fresh_calls: Vec::new(),
      converts: false,
      uses_shared: false,
      stores_reference: false,
      needs: None,
      build,
      is_damaged: false,
      span,
      outer: None,
      first_slot: 0,
    });
    index
  }

  /// Replaces two values with whether they are equal.
  pub(crate) fn equal_values(&mut self, ty: Type, span: Span) -> Result<()> {
    let ty = self.layout(ty);
    if ty < types::VOID {
      self.emit(Op::Compare { operator: Comparison::Equal, operand: ty }, types::BOOLEAN, span);
      return Ok(());
    }
    let choices = self.operator_methods(ty, "Equal")?;
    if let Some(choice) = choices.first() {
      self.call_method(choice.method.clone(), types::EMPTY, span)?;
    } else if self.is_list(ty) {
      self.call_prelude("equal_lists", &[ty], span)?;
    } else {
      self.call_built(Build::Equal, ty, span)?;
    }
    Ok(())
  }

  /// Replaces a hash and a value with the hash of both.
  pub(crate) fn hash_value(&mut self, ty: Type, span: Span) -> Result<()> {
    let ty = self.layout(ty);
    let mut basic = ty;
    if ty > types::VOID {
      let choices = self.operator_methods(ty, "Hash")?;
      if let Some(choice) = choices.first() {
        self.call_method(choice.method.clone(), types::EMPTY, span)?;
      } else if self.is_list(ty) {
        self.call_prelude("hash_list", &[ty], span)?;
      } else {
        self.call_built(Build::Hash, ty, span)?;
      }
      basic = types::INTEGER;
    }
    self.emit(Op::Hash(basic), types::INTEGER, span);
    Ok(())
  }

  /// Replaces a value with its text. False if the type has no `Display`.
  pub(crate) fn display_value(&mut self, ty: Type, span: Span) -> Result<bool> {
    if self.written_display(ty, span)? {
      return Ok(true);
    }
    let ty = self.layout(ty);
    if ty <= types::VOID || self.kind(ty) == Some(Kind::Parameter) || self.part_without_text(ty)?.is_some() {
      return Ok(false);
    }
    if self.is_list(ty) {
      self.call_prelude("show_list", &[ty], span)?;
    } else {
      self.call_built(Build::Show, ty, span)?;
    }
    Ok(true)
  }

  /// The type without `Display` that leaves this one without a text: itself
  /// or one of its parts.
  pub(crate) fn part_without_text(&mut self, ty: Type) -> Result<Option<Type>> {
    let ty = self.layout(ty);
    if ty <= types::VOID {
      return Ok((ty == types::EMPTY || ty == types::VOID).then_some(ty));
    }
    if self.written_implementation(ty, "Display")?.is_some() {
      return Ok(None);
    }
    let parts = match self.kind(ty) {
      Some(Kind::List | Kind::Array { .. }) => 1,
      Some(Kind::Option | Kind::Result) => self.members(ty).len(),
      _ if self.is_tuple(ty) => self.members(ty).len(),
      _ => return Ok(Some(ty)),
    };
    for index in 0..parts {
      let part = self.payload_type(ty, index);
      // `None` has no value, and the one of `void ! E` is written as `Ok()`.
      if self.is_failure(ty) && matches!(part, types::EMPTY | types::VOID) {
        continue;
      }
      if let Some(found) = self.part_without_text(part)? {
        return Ok(Some(found));
      }
    }
    Ok(None)
  }

  /// The `Display` that the program or a library wrote for this type.
  fn written_display(&mut self, ty: Type, span: Span) -> Result<bool> {
    let choices = self.operator_methods(ty, "Display")?;
    let Some(choice) = choices.first() else {
      return Ok(false);
    };
    self.call_method(choice.method.clone(), ty, span)?;
    Ok(true)
  }

  /// Replaces any value with a text for the person that reads a failed assert.
  pub(crate) fn describe_value(&mut self, ty: Type, span: Span) -> Result<()> {
    let ty = self.layout(ty);
    let opaque =
      matches!(self.kind(ty), Some(Kind::Method { .. } | Kind::Function | Kind::Task | Kind::Parameter));
    if ty < types::VOID {
      let name = match ty {
        types::TEXT => "describe_text",
        types::CHAR => "describe_char",
        _ => "to_string",
      };
      self.call_prelude(name, &[ty], span)?;
    } else if ty == types::VOID || opaque {
      self.emit(Op::Drop, types::EMPTY, span);
      let text = self.type_text(ty);
      self.emit(Op::Text(text.into()), types::TEXT, span);
    } else if !self.written_display(ty, span)? {
      if self.is_list(ty) {
        self.call_prelude("describe_list", &[ty], span)?;
      } else {
        self.call_built(Build::Describe, ty, span)?;
      }
    }
    Ok(())
  }

  /// Replaces two values with the path and values of their first difference, or
  /// with an empty text.
  pub(crate) fn differ_values(&mut self, ty: Type, span: Span) -> Result<()> {
    let ty = self.layout(ty);
    if ty < types::VOID
      || self.kind(ty) == Some(Kind::Parameter)
      || !self.operator_methods(ty, "Equal")?.is_empty()
    {
      self.call_prelude("differ_values", &[ty], span)?;
    } else if self.is_list(ty) {
      self.call_prelude("differ_lists", &[ty], span)?;
    } else {
      self.call_built(Build::Differ, ty, span)?;
    }
    Ok(())
  }
}
