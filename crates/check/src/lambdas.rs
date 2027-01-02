//! Anonymous functions.

use crate::base::{error, internal};
use crate::functions::bodies::PARAMETER_REASON;
use crate::state::{Active, Build, Checker, Definition, Environment, Frame, Function, Kind, Variant};
use crate::statements::blocks::BodyRef;
use crate::variables::{fixed_binding, hidden};
use peak_bytecode::program::{MAX_MEMBERS, SUCCESS_TAG, Type, types};
use peak_ir::Op;
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{Expr, ExprKind, Lambda, Module};

impl<'t> Checker<'t> {
  /// What a value of an anonymous function should be. A fallible one can also
  /// give the whole Result.
  pub(crate) fn lambda_context(&mut self, value: &'t Expr) -> Result<Type> {
    let function = self.active().ok_or_else(|| internal("a lambda without a function"))?;
    let result = function.result;
    if !function.fallible {
      return Ok(result);
    }
    let mut root = value;
    while let Some(left) = left_of(root) {
      root = left;
    }
    let whole = matches!(&root.kind, ExprKind::Name { name, .. } if matches!(&*name.text, "Ok" | "Err"));
    let whole = whole && !self.is_open(result);
    Ok(if whole { result } else { self.payload_type(result, SUCCESS_TAG as usize) })
  }

  /// The type that it returns, from its first value.
  pub(crate) fn lambda_result(&mut self, ty: Type, span: Span) -> Result<Type> {
    if self.is_method(ty) {
      return self.method_value(ty, span);
    }
    // The receiver of a method writes through its own view.
    if self.is_tracking(ty) {
      return self.as_expected(ty, self.layout(ty), span);
    }
    Ok(ty)
  }

  pub(crate) fn lambda_body(&mut self, lambda: &'t Lambda) -> Result<()> {
    let body = &lambda.body;
    let function = self.active().ok_or_else(|| internal("a lambda body without a function"))?;
    let (result, fallible) = (function.result, function.fallible);
    let mut success = if fallible { self.payload_type(result, SUCCESS_TAG as usize) } else { result };
    // Without a type to return, the value of a call does not matter.
    let discarded = result == types::VOID;
    let mut exits = Default::default();
    let mut value = {
      let body = BodyRef { lambda: true, ..BodyRef::from(body) };
      self.body_value(body, types::EMPTY, discarded, &mut exits)?
    };
    // A return inside the body may have given the result.
    let function = self.active_mut().ok_or_else(|| internal("a lambda body without a function"))?;
    if !exits.falls {
      if function.result == types::EMPTY {
        function.result = types::VOID;
      }
      return Ok(());
    }
    let mut result = function.result;
    if !fallible {
      success = result;
    }
    let end = body.value.as_ref().map_or(body.close, |value| value.whole());
    if discarded {
      self.emit(Op::Unit, types::VOID, end);
    } else if body.value.is_none() {
      if result != types::EMPTY && success != types::VOID && !self.is_open(result) {
        let problem = error(body.close, "C222", "Missing return in this function");
        return Err(self.unless_damaged(problem));
      }
      if self.is_open(result) {
        success = types::VOID;
        result = self.close_result(success, end)?;
      }
      if result == types::EMPTY {
        result = types::VOID;
        self.set_lambda_result(result)?;
      }
    } else {
      self.escape(self.origin);
      if result == types::EMPTY {
        value = self.lambda_result(value, end)?;
        success = value;
        result = value;
        self.set_lambda_result(result)?;
      } else if self.is_open(result) {
        value = self.lambda_result(value, end)?;
        result = self.close_result(value, end)?;
        success = self.payload_type(result, SUCCESS_TAG as usize);
      } else if fallible {
        // A return may have given the value.
        success = self.payload_type(result, SUCCESS_TAG as usize);
      }
      value = self.converted_result(value, success, end)?;
      if value != success && !(fallible && value == result) {
        return Err(self.mismatch(end, "C218", "This function has to return", success, value));
      }
    }
    if fallible && value != result {
      self.construct(result, SUCCESS_TAG, end);
    }
    self.emit(Op::Return, types::EMPTY, end);
    Ok(())
  }

  fn set_lambda_result(&mut self, result: Type) -> Result<()> {
    let function = self.active_mut().ok_or_else(|| internal("a lambda body without a function"))?;
    function.result = result;
    Ok(())
  }

  /// `known` has the parameters and the result that the context gives.
  pub(crate) fn lambda(&mut self, node: &'t Expr, known: Option<&[Type]>) -> Result<Type> {
    let ExprKind::Lambda(source) = &node.kind else {
      return Err(internal("not an anonymous function"));
    };
    let count = source.parameters.len();
    if count >= MAX_MEMBERS as usize {
      return Err(error(node.start, "C221", "Too many parameters"));
    }
    if let Some(known) = known {
      self.check_count(source, known, node.start)?;
    }
    // The context knows the task, and the body gives the value inside it.
    let mut inner = known.map(<[Type]>::to_vec);
    if source.is_async
      && let Some(last) = inner.as_mut().and_then(|parts| parts.last_mut())
      && *last != types::EMPTY
    {
      if self.kind(*last) != Some(Kind::Task) {
        let text = self.type_text(*last);
        let message = format!("Expected a function that returns '{}'", clip(&text, 150));
        return Err(error(node.start, "C218", message));
      }
      *last = self.payload_type(*last, 0);
    }
    let known = inner.as_deref();
    let mut function = self.lambda_function(node.start);
    function.is_async = source.is_async;
    function.converts = source.converts_result;
    // The types belong to the code around the function.
    let mut parts = self.lambda_parameters(source, known)?;
    function.result = self.lambda_signature(node, source, known)?;
    function.fallible = matches!(self.kind(function.result), Some(Kind::Result));
    let open = function.result;
    let (mut function, captured) = self.lambda_code(source, &parts, function)?;
    self.finish_open(&mut function.body, open, function.result);
    if captured.len() > MAX_MEMBERS as usize {
      let message = "This function uses too many variables of the code around it";
      return Err(error(node.start, "C230", message));
    }
    let extra = !captured.is_empty();
    function.first_slot = u32::from(!extra);
    function.parameters = extra.then_some(types::EMPTY).into_iter().chain(parts.iter().copied()).collect();
    if source.is_async {
      let outer = self.enter();
      self.begin_task(function.result, node.start);
      let mut body = self.leave(outer);
      body.append(&mut function.body);
      function.body = body;
      function.result = self.task_type(function.result);
    }
    parts.push(function.result);
    if extra {
      self.lambda_environment(&mut function, &captured, node.start)?;
    }
    let id = self.add_function(function);
    // Creating it counts as calling it, because it can run at any time.
    self.use_function(id, node.start);
    let ty = self.function_type(&parts);
    Ok(self.closure(ty, id, node.start))
  }

  /// The function before its signature and its body.
  fn lambda_function(&self, span: Span) -> Function<'t> {
    let position = self.declared_function().map_or(self.item_position, |user| user.position);
    let outer = self.active();
    // Its writes go to the declared function around it.
    let writes_in = outer.and_then(|outer| match (outer.build, self.active) {
      (Build::Lambda, _) => outer.writes_in,
      (_, Some(Active::Function(id))) => Some(id),
      _ => None,
    });
    Function {
      name: "".into(),
      node: None,
      origin: None,
      scope: Default::default(),
      is_abstract: outer.is_some_and(|outer| outer.is_abstract),
      module: self.module,
      position,
      result: types::EMPTY,
      owner: outer.map_or(types::EMPTY, |outer| outer.owner),
      implementation: None,
      defaults: Vec::new(),
      contract: None,
      references: [types::EMPTY; 2],
      writes: Vec::new(),
      writes_in,
      fresh_result: false,
      receiver: false,
      restricted: false,
      fallible: false,
      is_async: false,
      generator: None,
      parameters: Vec::new(),
      body: Vec::new(),
      calls: Vec::new(),
      receiver_calls: Vec::new(),
      fresh_calls: Vec::new(),
      converts: false,
      uses_shared: false,
      stores_reference: false,
      needs: None,
      build: Build::Lambda,
      is_damaged: false,
      span,
      outer: self.active,
      first_slot: 0,
    }
  }

  fn lambda_parameters(&mut self, source: &'t Lambda, known: Option<&[Type]>) -> Result<Vec<Type>> {
    let mut parts = Vec::with_capacity(source.parameters.len() + 1);
    let count = source.parameters.len() - usize::from(source.has_rest);
    for (i, parameter) in source.parameters.iter().take(count).enumerate() {
      let given = known.and_then(|known| known.get(i).copied()).unwrap_or(types::EMPTY);
      let ty = match &parameter.ty {
        Some(ty) => self.value_annotation(ty)?,
        None => given,
      };
      let name = &parameter.name;
      if ty == types::EMPTY {
        let message = format!("Write the type of '{0}', as in ({0}: int) => ...", name.text);
        return Err(error(name.span, "C329", message));
      }
      if parameter.ty.is_some() && given != types::EMPTY && ty != given {
        let text = self.type_text(given);
        let message = format!("'{}' receives '{}' here", name.text, clip(&text, 150));
        return Err(error(name.span, "C329", message));
      }
      parts.push(ty);
    }
    if let Some(rest) = source.parameters.get(count) {
      let given = known.and_then(|known| known.get(count..known.len().saturating_sub(1)));
      parts.extend(self.rest_parts(rest, given)?);
    }
    Ok(parts)
  }

  /// The result that is written or that the context gives.
  fn lambda_signature(&mut self, node: &'t Expr, source: &'t Lambda, known: Option<&[Type]>) -> Result<Type> {
    let given = known.and_then(|known| known.last().copied()).unwrap_or(types::EMPTY);
    let mut result = match &source.result {
      Some(ty) => self.annotation(ty)?,
      None => given,
    };
    if let Some(failure) = &source.error {
      let failure = self.value_annotation(failure)?;
      result = self.standard_enum(Kind::Result, result, failure, node.mark)?;
    }
    if source.result.is_some() && given != types::EMPTY && !self.is_open(given) && result != given {
      let text = self.type_text(given);
      let message = format!("Expected a function that returns '{}'", clip(&text, 150));
      return Err(error(node.start, "C218", message));
    }
    Ok(result)
  }

  /// Checks the body and returns the function and the locals that it uses.
  fn lambda_code(
    &mut self,
    source: &'t Lambda,
    parts: &[Type],
    function: Function<'t>,
  ) -> Result<(Function<'t>, Vec<usize>)> {
    let base = self.locals.len();
    let outer_region = self.enter();
    let outer_floor = self.move_floor;
    let (outer_loop, outer_level) = (self.loop_floor, self.block_level);
    let outer_closers = self.closer_floor;
    self.closer_floor = self.closers.len();
    let (outer_expected, outer_compared) = (self.expected, self.compared);
    self.expected = types::EMPTY;
    self.loop_floor = self.loops.len();
    self.frames.push(Frame { base, loop_depth: self.loops.len(), captured: Vec::new() });
    self.active = Some(Active::Pending(self.pending.len()));
    self.pending.push(function);
    self.add_local(hidden(types::EMPTY)); // Holds the captured values.
    let count = source.parameters.len() - usize::from(source.has_rest);
    for (i, (parameter, &ty)) in source.parameters.iter().take(count).zip(parts).enumerate() {
      let name = &parameter.name;
      let repeated = source.parameters[..i].iter().any(|other| other.name.text == name.text);
      if repeated && &*name.text != "_" {
        return Err(error(name.span, "C206", format!("Duplicate variable '{}'", name.text)));
      }
      let mut local = fixed_binding(name, PARAMETER_REASON)?;
      local.ty = ty;
      self.add_local(local);
    }
    if let (Some(rest), Some(taken)) = (source.parameters.get(count), parts.get(count..)) {
      self.collect_rest(source, rest, taken)?;
    }
    self.move_floor = base;
    self.lambda_body(source)?;
    let mut function = self.pending.pop().ok_or_else(|| internal("a lost anonymous function"))?;
    let frame = self.frames.pop().ok_or_else(|| internal("a lost frame"))?;
    self.active = function.outer;
    self.locals.truncate(base);
    self.move_floor = outer_floor;
    self.loop_floor = outer_loop;
    self.closer_floor = outer_closers;
    self.block_level = outer_level;
    self.expected = outer_expected;
    self.compared = outer_compared;
    function.body = self.leave(outer_region);
    Ok((function, frame.captured))
  }

  /// Puts the captured values in a record, which is the first parameter.
  fn lambda_environment(
    &mut self,
    function: &mut Function<'t>,
    captured: &[usize],
    span: Span,
  ) -> Result<()> {
    let mut members = Vec::with_capacity(captured.len());
    let mut boxes = Vec::with_capacity(captured.len());
    let mut values = Vec::with_capacity(captured.len());
    for &index in captured {
      let local = &self.locals[index];
      let (ty, shared) = (local.ty, local.shared);
      members.push(Variant { name: Some("".into()), payload: self.layout(ty), ..Variant::default() });
      boxes.push(shared);
      values.push((local.name.clone(), ty));
      self.read_local(index, true, span)?;
    }
    let ty = self.register_type(Definition {
      name: Some("<captured>".into()),
      module: Module::Builtin,
      kind: Kind::Record,
      members,
      depth: None,
      visiting: false,
      base: None,
      is_record: false,
      is_pack: false,
      is_extern: false,
      is_parallel: false,
      tracking_receiver: false,
      is_readonly: false,
      readonly: None,
      changes: false,
      frozen: Vec::new(),
      generic: None,
      arguments: Vec::new(),
      is_abstract: function.is_abstract,
      nesting: 0,
    });
    if let Some(first) = function.parameters.first_mut() {
      *first = ty;
    }
    self.environments.push(Environment { ty, boxes, values });
    let order = (0..captured.len() as u32).collect();
    self.emit(Op::Struct { order }, ty, span);
    Ok(())
  }
}

pub(crate) fn left_of(expr: &Expr) -> Option<&Expr> {
  match &expr.kind {
    ExprKind::Member { left, .. }
    | ExprKind::Index { left, .. }
    | ExprKind::Call { left, .. }
    | ExprKind::Await { left }
    | ExprKind::Unwrap { left }
    | ExprKind::Propagate { left }
    | ExprKind::Catch { left, .. }
    | ExprKind::Binary { left, .. } => Some(left),
    _ => None,
  }
}
