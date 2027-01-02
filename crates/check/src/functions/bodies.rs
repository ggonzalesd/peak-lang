//! Checks the body of every function.

use peak_bytecode::program::{SUCCESS_TAG, Type, types};
use peak_ir::{FunctionId, Op};
use peak_source::{Result, Span};
use peak_syntax::ast::Module;

use crate::base::{error, internal};
use crate::state::{Active, Build, Checker, Function, Local, Node, Scope};

pub(crate) const PARAMETER_REASON: &str = "it is a parameter";

impl<'t> Checker<'t> {
  pub(crate) fn native_name(&self, function: &Function<'t>) -> Result<String> {
    let script = match function.module {
      Module::File(file) => self.tree.scripts.get(file as usize),
      Module::Builtin => None,
    };
    match script.and_then(|script| script.library.as_deref()) {
      Some(library) => Ok(format!("{library}.{}", function.name)),
      None => {
        let node = function.node.ok_or_else(|| internal("a native without a node"))?;
        let message = "Only std modules can declare native functions";
        Err(error(node.name.span, "C313", message))
      }
    }
  }

  pub(crate) fn check_native(&self, function: &Function<'t>) -> Result<()> {
    if let Some(node) = function.node
      && let Some(foreign) = &node.foreign
    {
      return self.check_foreign(function, node, foreign);
    }
    if self.is_sleep(function)? {
      return Ok(());
    }
    let name = self.native_name(function)?;
    if Self::is_promise_native(&name) {
      return Ok(());
    }
    let valid = (self.find_native)(&name).is_some_and(|native| {
      !function.fallible
        && native.result == function.result
        && native.parameters == function.parameters.as_slice()
    });
    if !valid {
      let node = function.node.ok_or_else(|| internal("a native without a node"))?;
      let message = format!("'{name}' does not match its C function");
      return Err(error(node.name.span, "C314", message));
    }
    Ok(())
  }

  pub(crate) fn start_body(&mut self, id: FunctionId, scope: Scope) {
    self.active = Some(Active::Function(id));
    self.scope = scope;
    self.module = self.function(id).module;
    self.locals.clear();
    self.closers.clear();
    self.region = Vec::new();
  }

  pub(crate) fn finish_body(&mut self, id: FunctionId) {
    self.function_mut(id).body = std::mem::take(&mut self.region);
    self.active = None;
  }

  pub(crate) fn build_function(&mut self, function: FunctionId) -> Result<()> {
    let found = self.function(function);
    if found.is_abstract || matches!(found.build, Build::Lambda | Build::Body) {
      return Ok(());
    }
    let (build, span) = (found.build, found.span);
    let ty = found.parameters.first().copied();
    let ty = ty.ok_or_else(|| internal("a built function without a type"))?;
    self.start_body(function, Scope::default());
    match build {
      Build::Equal => self.build_equal(ty, span)?,
      Build::Describe | Build::Show => self.build_describe(ty, span)?,
      Build::Cells => self.build_cells(ty, span)?,
      Build::Hash => self.build_hash(ty, span)?,
      Build::Unheard => self.build_unheard(ty, span)?,
      Build::Mock => self.build_mock(function)?,
      _ => self.build_differ(ty, span)?,
    }
    self.finish_body(function);
    Ok(())
  }

  pub(crate) fn check_function(&mut self, function: FunctionId) -> Result<()> {
    let found = self.function(function);
    if found.build != Build::Written {
      return self.build_function(function);
    }
    // The functions of the prelude only work with the types that use them.
    if found.module == self.prelude() && found.is_abstract {
      return Ok(());
    }
    let node = found.node.ok_or_else(|| internal("a function without a node"))?;
    // The generic function already covers a version with unknown types.
    if (found.is_abstract && found.origin.is_some()) || node.is_required {
      return Ok(());
    }
    if found.origin.is_some_and(|origin| self.function(origin).is_damaged) {
      return Ok(());
    }
    let (scope, parameters) = (found.scope.clone(), found.parameters.clone());
    let task = (found.is_async && !node.is_parallel).then(|| self.body_result(found));
    let function = if node.is_parallel { self.parallel_body(function, node)? } else { function };
    self.start_body(function, scope);
    if let Some(waits) = self.function(function).generator {
      let output = self.output_of(self.function(function).result).is_some();
      self.emit(Op::Generate { waits, output }, types::EMPTY, node.name.span);
    }
    if let Some(result) = task {
      self.begin_task(result, node.name.span);
    }
    for (parameter, &ty) in node.parameters.iter().zip(&parameters) {
      self.add_local(Local {
        name: parameter.name.text.clone(),
        declared: parameter.name.span,
        ty,
        group: 0,
        invalid: None,
        fixed: Some(PARAMETER_REASON),
        loop_depth: 0,
        module: Module::Builtin,
        variable: None,
        shared: None,
      });
    }
    if node.is_native {
      self.native_body(function, node, &parameters)?;
    } else if self.block(&node.body).falls {
      self.fall_through(function, node.after)?;
    }
    self.finish_body(function);
    Ok(())
  }

  fn native_body(&mut self, id: FunctionId, node: Node<'t>, parameters: &[Type]) -> Result<()> {
    let span = node.name.span;
    for (slot, &ty) in parameters.iter().enumerate() {
      self.read_slot(ty, slot as u32, span);
    }
    let function = self.function(id);
    if node.foreign.is_some() {
      self.foreign_body(node, parameters, self.body_result(function))?;
    } else if self.is_sleep(function)? {
      self.emit(Op::Pause, types::EMPTY, span);
      self.emit(Op::Unit, types::VOID, span);
    } else if !self.promise_native(id, span)? {
      let function = self.function(id);
      let (name, result) = (self.native_name(function)?, function.result);
      self.emit(Op::Native(name.into()), result, span);
    }
    self.emit(Op::Return, types::EMPTY, span);
    Ok(())
  }

  /// The end of a body that reaches it.
  fn fall_through(&mut self, id: FunctionId, end: Span) -> Result<()> {
    if self.function(id).generator.is_some() {
      if self.output_of(self.function(id).result).is_some() {
        let message = format!("Missing return in '{}'", self.function(id).name);
        return Err(self.unless_damaged(error(end, "C222", message)));
      }
      return self.end_generator(end);
    }
    let function = self.function(id);
    let (result, fallible) = (self.body_result(function), function.fallible);
    let success = match fallible {
      true => self.payload_type(result, SUCCESS_TAG as usize),
      false => result,
    };
    if success != types::VOID {
      let message = format!("Missing return in '{}'", function.name);
      return Err(self.unless_damaged(error(end, "C222", message)));
    }
    self.emit(Op::Unit, types::VOID, end);
    if fallible {
      self.construct(result, SUCCESS_TAG, end);
    }
    self.emit(Op::Return, types::EMPTY, end);
    Ok(())
  }
}
