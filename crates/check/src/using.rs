//! `using`: what a block closes, whichever way the code leaves it.

use peak_bytecode::program::{FAILURE_TAG, SUCCESS_TAG, Type, types};
use peak_ir::{Op, Place, Slot, VariantCase};
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{Expr, ExprKind, Name};

use crate::base::{error, internal};
use crate::expressions::expression::{ChainKind, upcoming};
use crate::functions::lookup::Method;
use crate::state::{Chain, Checker, Exits, Kind};
use crate::statements::bindings::Defining;
use crate::types::{EXIT, TASK_CANCELLED, WRITE_RESULT};
use crate::variables::hidden;

/// How the code leaves a block. The numbers are the variants of `Exit`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Exit {
  Done = 0,
  Failed = 1,
  Cancelled = 2,
}

#[derive(Clone, Debug)]
enum Closing {
  /// `Close`.
  Direct(Method),
  /// `AsyncClose`, with the type of its error.
  Waits(Method, Type),
  /// A task is cancelled. The type is its result.
  Task(Type),
  /// The generator of a loop. Whether it waits.
  Generator(bool),
}

/// A variable of a `using` that is still open.
#[derive(Clone, Debug)]
pub(crate) struct Closer {
  place: Place,
  pub ty: Type,
  closing: Closing,
  /// How many loops are around it.
  pub loops: usize,
  /// The loop at that level visits it, so a `break` closes it too.
  pub iterates: bool,
  span: Span,
}

impl<'t> Checker<'t> {
  /// Whether something has to close if the current function ends here.
  pub(crate) fn has_open(&self) -> bool {
    self.closers.len() > self.closer_floor
  }

  /// `using name = value;`, which closes at the end of the block.
  pub(crate) fn using_rest(&mut self, name: &'t Name, value: &'t Expr) -> Result<()> {
    if self.active.is_none() && self.block_level == 0 && name.span.file != 0 {
      let message = "A file that others import never ends. Write 'using' inside a function or with a block";
      return Err(error(name.span, "C341", message));
    }
    self.open_using(name, value)?;
    if let Some(Closer { ty, closing: Closing::Waits(..), .. }) = self.closers.last() {
      let name = self.type_text(*ty);
      let message = format!(
        "Closing '{}' waits and can fail. Give it a block, as in 'using {} = ... {{ }}.await?'",
        clip(&name, 60),
        clip(&self.locals.last().map(|local| local.name.to_string()).unwrap_or_default(), 60)
      );
      return Err(error(value.start, "C341", message));
    }
    Ok(())
  }

  fn open_using(&mut self, name: &'t Name, value: &'t Expr) -> Result<()> {
    self.opening = Self::opening_mark(value);
    let (ty, group) = self.expression_value(value, types::EMPTY)?;
    self.opening = None;
    self.escape(group);
    let Some(closing) = self.closing_of(ty)? else {
      let text = self.type_text(ty);
      let message = format!("'{}' has no 'close'. 'using' needs 'impl Close' for it", clip(&text, 120));
      return Err(error(value.start, "C340", message));
    };
    if matches!(closing, Closing::Waits(..)) {
      self.reject_wait(value.start)?;
    }
    let noted = self.fallible_tasks.len();
    self.define(Defining { constant: true, ..Defining::default() }, name, ty, group)?;
    self.fallible_tasks.truncate(noted);
    let index = self.locals.len() - 1;
    let slot = (index - self.first_local()) as u32;
    let local = self.locals.get(index).ok_or_else(|| internal("a using without variable"))?;
    let place = Place { slot, variable: local.variable, shared: local.shared };
    self.closers.push(Closer {
      place,
      ty,
      closing,
      loops: self.loops.len(),
      iterates: false,
      span: name.span,
    });
    self.guard(true, name.span);
    Ok(())
  }

  fn closing_of(&mut self, ty: Type) -> Result<Option<Closing>> {
    if ty == types::VOID {
      return Ok(None);
    }
    if self.kind(ty) == Some(Kind::Task) {
      return Ok(Some(Closing::Task(self.payload_type(ty, 0))));
    }
    if let Some(choice) = self.operator_methods(ty, "Close")?.into_iter().next() {
      return Ok(Some(Closing::Direct(choice.method)));
    }
    let Some(choice) = self.operator_methods(ty, "AsyncClose")?.into_iter().next() else { return Ok(None) };
    let failure = choice.arguments.first().copied().ok_or_else(|| internal("an AsyncClose without error"))?;
    Ok(Some(Closing::Waits(choice.method, failure)))
  }

  /// A cancellation does not leave a loop while something is open.
  fn guard(&mut self, opens: bool, span: Span) {
    if self.parallel {
      self.emit(Op::Guard(opens), types::EMPTY, span);
    }
  }

  /// Leaves a `Result<void, E>` on the stack if closing waits.
  fn close_one(&mut self, closer: &Closer, exit: Exit, span: Span) -> Result<()> {
    self.close_value(closer, exit, span)?;
    self.guard(false, span);
    Ok(())
  }

  fn close_value(&mut self, closer: &Closer, exit: Exit, span: Span) -> Result<()> {
    self.emit(Op::Get { place: closer.place, unopened: false }, closer.ty, span);
    match &closer.closing {
      Closing::Task(result) => {
        self.cancel_task(*result, span)?;
      }
      Closing::Generator(waits) => {
        let task = self.payload_type(closer.ty, 0);
        self.emit(Op::Field(0), task, span);
        if !waits {
          self.emit(Op::Retire, types::VOID, span);
        } else {
          self.emit(Op::Advance { closes: true }, task, span);
          self.emit(Op::Hold, types::EMPTY, span);
          self.emit(Op::Await, self.payload_type(task, 0), span);
        }
      }
      Closing::Direct(method) | Closing::Waits(method, _) => {
        self.construct(EXIT, exit as u32, span);
        let given = self.call_method(method.clone(), closer.ty, span)?;
        if matches!(closer.closing, Closing::Waits(..)) {
          // Nobody can cut it, or a transaction could stay half closed.
          self.emit(Op::Hold, types::EMPTY, span);
          self.emit(Op::Await, self.payload_type(given, 0), span);
          return Ok(());
        }
      }
    }
    self.emit(Op::Drop, types::EMPTY, span);
    Ok(())
  }

  /// The generator that the next loop visits closes at every way out of it.
  pub(crate) fn open_generator(&mut self, slot: Slot, ty: Type, waits: bool, span: Span) {
    let place = Place { slot, variable: None, shared: None };
    let loops = self.loops.len();
    self.closers.push(Closer { place, ty, closing: Closing::Generator(waits), loops, iterates: true, span });
    self.guard(true, span);
  }

  /// Closes from the last one to `first`. They stay open for the other ways
  /// out.
  pub(crate) fn close_from(&mut self, first: usize, exit: Exit, span: Span) -> Result<()> {
    let open: Vec<Closer> = self.closers.iter().skip(first).rev().cloned().collect();
    for closer in &open {
      let span = if span == Span::default() { closer.span } else { span };
      let Closing::Waits(_, failure) = closer.closing else {
        self.close_one(closer, exit, span)?;
        continue;
      };
      if exit == Exit::Done {
        let message =
          "Leave the block of 'using' at its end: only the '.await' after it sees if closing failed";
        return Err(error(span, "C341", message));
      }
      self.close_one(closer, exit, span)?;
      self.show_failure(failure, span)?;
    }
    Ok(())
  }

  /// The code already leaves with another error, so this one goes to stderr.
  fn show_failure(&mut self, failure: Type, span: Span) -> Result<()> {
    let saved = self.locals.len();
    let slot = self.add_local(hidden(failure));
    let (body, ()) = self.nested(|checker| {
      checker.emit(Op::Text("Closing failed: ".into()), types::TEXT, span);
      checker.read_slot(failure, slot, span);
      checker.describe_value(failure, span)?;
      checker.emit(Op::Concat(2), types::TEXT, span);
      checker.emit(Op::WriteError, WRITE_RESULT, span);
      checker.emit(Op::Drop, types::EMPTY, span);
      checker.emit(Op::Unit, types::VOID, span);
      Ok(())
    })?;
    self.emit(Op::Recover { slot: Some(slot), body }, types::VOID, span);
    self.emit(Op::Drop, types::EMPTY, span);
    self.locals.truncate(saved);
    Ok(())
  }

  /// The end of a block, where the ones after `first` close if the code gets
  /// there.
  pub(crate) fn end_closers(&mut self, first: usize, falls: bool, span: Span) -> Result<()> {
    let closed = match falls && self.closers.len() > first {
      true => self.close_from(first, Exit::Done, span),
      false => Ok(()),
    };
    self.closers.truncate(first);
    closed
  }

  /// Closes everything of the function below the value that it returns.
  pub(crate) fn close_under(&mut self, ty: Type, exit: Exit, span: Span) -> Result<()> {
    if ty == types::VOID {
      self.emit(Op::Drop, types::EMPTY, span);
      self.close_from(self.closer_floor, exit, span)?;
      self.emit(Op::Unit, types::VOID, span);
      return Ok(());
    }
    let slot = self.store_hidden(ty, span);
    self.close_from(self.closer_floor, exit, span)?;
    self.read_slot(ty, slot, span);
    Ok(())
  }

  /// A `?` inside a `using`: it closes before the function returns.
  pub(crate) fn leave_failed(&mut self, ty: Type, span: Span) -> Result<()> {
    if self.kind(ty) != Some(Kind::Option) {
      return self.convert_error(ty, span);
    }
    let function = self.active().ok_or_else(|| internal("a propagation in main code"))?;
    let result = self.body_result(function);
    let (body, ()) = self.nested(|checker| {
      checker.close_from(checker.closer_floor, Exit::Failed, span)?;
      checker.construct(result, FAILURE_TAG, span);
      checker.emit(Op::Return, types::EMPTY, span);
      Ok(())
    })?;
    self.emit(Op::Recover { slot: None, body }, self.payload_type(ty, SUCCESS_TAG as usize), span);
    Ok(())
  }

  /// Awaits a task. Inside a `using`, a cancellation closes before it leaves.
  pub(crate) fn wait_open(&mut self, result: Type, span: Span) -> Result<()> {
    self.reject_wait(span)?;
    if !self.has_open() || (self.active.is_none() && self.testing) {
      self.emit(Op::Await, result, span);
      return Ok(());
    }
    let option = self.standard_enum(Kind::Option, result, types::EMPTY, span)?;
    self.emit(Op::AwaitOpen, option, span);
    let (body, ()) = self.nested(|checker| {
      checker.close_from(checker.closer_floor, Exit::Cancelled, span)?;
      checker.emit(Op::Leave, types::EMPTY, span);
      Ok(())
    })?;
    self.emit(Op::Recover { slot: None, body }, result, span);
    Ok(())
  }

  /// `{ ... }` or `using name = value { ... }`, with its own variables. The
  /// chain has the `.await` that closing may need.
  pub(crate) fn scoped_value(
    &mut self,
    node: &'t Expr,
    chain: Option<&mut Chain<'t>>,
    discarded: bool,
    exits: &mut Exits,
  ) -> Result<Type> {
    let saved = self.locals.len();
    let closers = self.closers.len();
    let expected = self.expected;
    self.block_level += 1;
    let (body, ty) = self.nested(|checker| match &node.kind {
      ExprKind::Block(body) => checker.body_value(body.into(), expected, discarded, exits),
      ExprKind::Using { name, value, body: Some(body) } => {
        checker.open_using(name, value)?;
        let closer = checker.closers.last().cloned().ok_or_else(|| internal("a lost using"))?;
        let Closing::Waits(_, failure) = closer.closing else {
          let ty = checker.body_value(body.into(), types::EMPTY, discarded, exits)?;
          checker.end_closers(closers, exits.falls, body.close)?;
          return Ok(ty);
        };
        let wait = chain.and_then(|chain| {
          let found = upcoming(chain, ChainKind::Await);
          chain.next += usize::from(found.is_some());
          found
        });
        let Some(wait) = wait else {
          let message = "Closing this waits and can fail, so write '.await' after the block";
          return Err(error(body.close, "C341", message));
        };
        checker.require_async(wait.mark)?;
        let ty = checker.body_value(body.into(), types::EMPTY, false, exits)?;
        checker.closers.truncate(closers);
        if ty == types::EMPTY {
          // It never gets to the end, as a server that waits for requests.
          return checker.standard_enum(Kind::Result, types::VOID, failure, body.close);
        }
        checker.close_with_value(&closer, ty, failure, body.close)
      }
      _ => Err(error(node.start, "C341", "Here 'using' needs a block, as in 'using a = b { ... }'")),
    })?;
    self.block_level -= 1;
    self.locals.truncate(saved);
    if ty == types::EMPTY && !discarded {
      return Err(error(node.start, "C342", "This block never gives a value"));
    }
    // The only variant of this type makes a region that always runs.
    self.construct(TASK_CANCELLED, 0, node.start);
    self.emit(Op::Match(vec![VariantCase { tag: 0, slot: None, body }]), ty, node.start);
    self.origin = 0;
    Ok(ty)
  }

  /// The value of the block only arrives if closing goes well.
  fn close_with_value(&mut self, closer: &Closer, ty: Type, failure: Type, span: Span) -> Result<Type> {
    if ty == types::VOID {
      self.emit(Op::Drop, types::EMPTY, span);
      self.close_one(closer, Exit::Done, span)?;
      return self.standard_enum(Kind::Result, types::VOID, failure, span);
    }
    let value = self.store_hidden(ty, span);
    self.close_one(closer, Exit::Done, span)?;
    let whole = self.standard_enum(Kind::Result, ty, failure, span)?;
    let empty = self.add_local(hidden(types::VOID));
    let lost = self.add_local(hidden(failure));
    let mut cases = Vec::with_capacity(2);
    for (tag, slot, from, given) in [(SUCCESS_TAG, empty, value, ty), (FAILURE_TAG, lost, lost, failure)] {
      let (body, ()) = self.nested(|checker| {
        checker.read_slot(given, from, span);
        checker.construct(whole, tag, span);
        Ok(())
      })?;
      cases.push(VariantCase { tag, slot: Some(slot), body });
    }
    self.emit(Op::Match(cases), whole, span);
    Ok(whole)
  }
}
