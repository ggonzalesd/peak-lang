//! What `std/sync` needs from the compiler: its native functions, which are
//! instructions, and what a `Mutex` does not let a task do.

use peak_bytecode::program::{Type, types};
use peak_ir::{CellOp, FunctionId, Op};
use peak_source::{Result, Span};
use peak_syntax::ast::{Expr, ExprKind, Module};

use crate::base::error;
use crate::state::{Checker, Kind};
use crate::warnings::is_library;

const LIBRARY: &str = "std/sync";

const NATIVES: [(&str, CellOp); 25] = [
  ("queue", CellOp::Queue),
  ("keep", CellOp::Keep),
  ("put", CellOp::Put),
  ("take", CellOp::Take),
  ("take_before", CellOp::TakeBefore),
  ("shut", CellOp::Shut),
  ("lock", CellOp::Hold),
  ("release", CellOp::Release),
  ("read", CellOp::Read),
  ("values", CellOp::Values),
  ("count", CellOp::Count),
  ("enter", CellOp::Enter),
  ("leave", CellOp::Leave),
  ("list", CellOp::List),
  ("table", CellOp::Table),
  ("stamp", CellOp::Stamp),
  ("find", CellOp::Find),
  ("swap", CellOp::Swap),
  ("push", CellOp::Push),
  ("pop", CellOp::Pop),
  ("length", CellOp::Length),
  ("clear", CellOp::Clear),
  ("own", CellOp::Own),
  ("follow", CellOp::Follow),
  ("force", CellOp::Force),
];

impl<'t> Checker<'t> {
  fn is_from(&self, module: Module, library: &str) -> bool {
    let Module::File(file) = module else { return false };
    self.tree.scripts.get(file as usize).is_some_and(|script| script.std_module() == Some(library))
  }

  fn is_sync(&self, module: Module) -> bool {
    self.is_from(module, LIBRARY)
  }

  pub(crate) fn is_library_type(&self, ty: Type, library: &str, name: &str) -> bool {
    self.is_named(ty) && {
      let found = self.definition(self.layout(ty));
      found.name.as_deref() == Some(name) && self.is_from(found.module, library)
    }
  }

  fn is_sync_type(&self, ty: Type, name: &str) -> bool {
    self.is_library_type(ty, LIBRARY, name)
  }

  /// What is inside belongs to no thread, so a record can have it.
  pub(crate) fn is_cell(&self, ty: Type) -> bool {
    self.is_sync_type(ty, "Cell")
  }

  /// A function that only gives the task of another one, as `receive`. Who
  /// awaits it is the only one that has the task.
  pub(crate) fn hands_task(&self, function: FunctionId) -> bool {
    let function = self.function(function);
    self.is_sync(function.module) && matches!(&*function.name, "receive" | "next" | "lock" | "acquire")
  }

  pub(crate) fn sync_native(name: &str) -> Option<CellOp> {
    let name = name.strip_prefix(LIBRARY)?.strip_prefix('.')?;
    NATIVES.iter().find(|(native, _)| *native == name).map(|&(_, op)| op)
  }

  /// The parameters are on the stack.
  pub(crate) fn sync_body(&mut self, id: FunctionId, op: CellOp, span: Span) {
    let function = self.function(id);
    let result = self.body_result(function);
    let given = match op {
      CellOp::Hold => self.payload_type(function.parameters[0], 0),
      CellOp::Enter => types::VOID,
      _ => result,
    };
    self.emit(Op::Cell(op), given, span);
    // No other task can run between taking something and having what gives it
    // back.
    let mut count = 2;
    match op {
      CellOp::Hold => {
        let (value, cell) = (self.payload_type(result, 0), self.payload_type(result, 1));
        if value != given {
          self.emit(Op::UnwrapOption, value, span);
        }
        self.read_slot(cell, 0, span);
        count += 1;
      }
      CellOp::Enter => {
        self.emit(Op::Drop, types::EMPTY, span);
        self.read_slot(self.payload_type(result, 0), 0, span);
      }
      _ => return,
    }
    self.emit(Op::Boolean(true), types::BOOLEAN, span);
    self.emit(Op::Struct { order: (0..count).collect() }, result, span);
  }

  /// What the types of a call to `std/sync` do not say.
  pub(crate) fn check_sync_call(
    &mut self,
    function: FunctionId,
    arguments: &[Type],
    span: Span,
  ) -> Result<()> {
    if !self.is_sync(self.function(function).module) || is_library(self.tree, span.file) {
      return Ok(());
    }
    // What one of these has stays in its thread.
    let arguments = match arguments {
      [first, ..] if ["Bridge", "Subscription"].iter().any(|name| self.is_sync_type(*first, name)) => &[],
      _ => arguments,
    };
    for &argument in arguments {
      self.require_crossing(argument, span)?;
    }
    let adds = &*self.function(function).name == "add";
    if adds && arguments.first().is_some_and(|&ty| ty != types::INTEGER && !self.is_abstract(ty)) {
      return Err(error(span, "C349", "Only an 'Atomic<int>' has 'add'"));
    }
    Ok(())
  }

  /// The `.await` or the call that gives the value of a `using`.
  pub(crate) fn opening_mark(value: &Expr) -> Option<Span> {
    matches!(value.kind, ExprKind::Await { .. } | ExprKind::Call { .. }).then_some(value.mark)
  }

  /// A `Mutex` that nobody closes would stop everybody else.
  pub(crate) fn require_using(&self, result: Type, mark: Span) -> Result<()> {
    let wrapped = self.is_tuple(result) || matches!(self.kind(result), Some(Kind::Option | Kind::Result));
    let members = if wrapped { self.members(result) } else { &[] };
    let mut found = members.iter().map(|member| member.payload).chain([result]);
    if !found.any(|ty| self.is_sync_type(ty, "Locked")) || self.opening == Some(mark) {
      return Ok(());
    }
    let message = "Only a 'using' can have the value of a Mutex, as in 'using state = bank.lock().await;'";
    Err(error(mark, "C348", message))
  }

  /// A task that waits while it has a `Mutex` could wait for who wants it.
  pub(crate) fn reject_wait(&self, span: Span) -> Result<()> {
    let mut open = self.closers.iter().skip(self.closer_floor);
    if !open.any(|closer| self.is_sync_type(closer.ty, "Locked")) {
      return Ok(());
    }
    let message = "This waits while it has a Mutex, so everybody else would wait too. Close its 'using' \
      before, or wait first";
    Err(error(span, "C348", message))
  }
}
