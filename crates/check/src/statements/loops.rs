//! Loops and the jumps out of them.

use crate::base::{error, internal};
use crate::functions::lookup::Method;
use crate::recovery::{binding_names, consequence};
use crate::state::{Checker, Exits, Kind, Local, LoopState};
use crate::statements::bindings::Defining;
use crate::using::Exit;
use crate::variables::{fixed_binding, hidden};
use peak_bytecode::program::{MAX_BLOCKS, SUCCESS_TAG, Type, types};
use peak_bytecode::text::TextOperation;
use peak_ir::{Instruction, Op, Place, Region, Slot};
use peak_source::{Result, Span, clip};
use peak_syntax::ast::{Binding, Expr, Lap, Loop, LoopKind, Name, Statement, Unwraps};

/// The start of a loop over an `Iterator`. The body of the loop goes in the
/// branch that has an item.
#[derive(Debug)]
pub(crate) struct IteratorLoop {
  /// The instructions of the loop before that branch.
  pub head: Region,
  pub item: Type,
}

/// The instruction of a loop. It is pushed after its body.
enum Header {
  Forever,
  Range {
    slot: Slot,
    number: Type,
    inclusive: bool,
  },
  /// The characters or bytes of a text, at the span of its method.
  Each {
    slot: Slot,
    item: Type,
    span: Span,
  },
  EachItem {
    slot: Slot,
  },
  Iterator {
    slot: Slot,
    lap: IteratorLoop,
  },
}

impl<'t> Checker<'t> {
  /// The number of loops if no loop has the label.
  pub(crate) fn label_distance(&self, label: &str) -> usize {
    let inside = self.loops.iter().skip(self.loop_floor).rev();
    let found = inside.enumerate().find(|(_, state)| state.label.as_deref() == Some(label));
    found.map_or(self.loops.len(), |(distance, _)| distance)
  }

  /// Turns the value of a for into a list or an Iterator. Returns the method
  /// that gives the next item of an Iterator.
  pub(crate) fn iterator_method(&mut self, source: &mut Type, span: Span) -> Result<Option<Method>> {
    let mut choices = match self.is_list(*source) {
      true => Vec::new(),
      false => self.operator_methods(*source, "Iterable")?,
    };
    if let Some(choice) = choices.first() {
      if matches!(self.kind(*source), Some(Kind::Parameter)) {
        // Only the versions of this function know what gives the items.
        let item = choice.arguments.first().copied();
        let item = item.ok_or_else(|| internal("Iterable without an item type"))?;
        *source = self.list_type(item, 0);
        return Ok(None);
      }
      *source = self.call_method(choice.method.clone(), *source, span)?;
    }
    choices = match self.is_list(*source) {
      true => Vec::new(),
      false => self.operator_methods(*source, "Iterator")?,
    };
    Ok(choices.into_iter().next().map(|choice| choice.method))
  }

  /// Takes the value or the error out of the item, as `?` and `!` do, and then
  /// gives it its names.
  fn open_item(
    &mut self,
    header: &Header,
    binding: &'t Binding,
    (mark, unwraps): (Span, Unwraps),
    start: Span,
    end: Span,
  ) -> Result<()> {
    let slot = header.slot().ok_or_else(|| internal("an item without a loop variable"))?;
    let mut ty = self.locals[slot as usize + self.first_local()].ty;
    self.read_slot(ty, slot, start);
    let fails = self.active().is_some_and(|function| function.fallible);
    if unwraps != Unwraps::Delegates || (fails && self.kind(ty) == Some(Kind::Result)) {
      ty = self.unwrap_at(ty, unwraps != Unwraps::Stops, mark)?;
    }
    self.origin = 0;
    let defining = Defining { each: true, ..Defining::default() };
    match binding {
      Binding::One(name) => self.define(defining, name, ty, 0),
      Binding::Tuple(names) => self.unpack(defining, names, start, end, ty),
    }
  }

  /// A loop that waits for each item of an `AsyncIterator`.
  fn visit_waiting(&mut self, source: Type, mut local: Local, mark: Span, span: Span) -> Result<Header> {
    self.require_async(mark)?;
    let Some(choice) = self.operator_methods(source, "AsyncIterator")?.into_iter().next() else {
      let text = self.type_text(source);
      let message = format!("'.await' needs an 'AsyncIterator', but this is '{}'", clip(&text, 120));
      return Err(error(mark, "C337", message));
    };
    let waits = self.generator_kind(source) == Some(true);
    let slot = self.store_hidden(source, span);
    if waits {
      self.open_generator(slot, source, true, span);
    }
    let (head, item) = self.nested(|checker| {
      checker.read_slot(source, slot, span);
      let task = checker.call_method(choice.method, source, span)?;
      let result = checker.payload_type(task, 0);
      if checker.gave_new_task() {
        checker.emit(Op::Own, types::EMPTY, span);
      }
      checker.wait_open(result, span)?;
      Ok(checker.payload_type(result, SUCCESS_TAG as usize))
    })?;
    local.ty = item;
    Ok(Header::Iterator { slot: self.add_local(local), lap: IteratorLoop { head, item } })
  }

  /// Opens a loop that ends when the iterator has no more items.
  pub(crate) fn visit_iterator(&mut self, next: Method, iterator: Type, span: Span) -> Result<IteratorLoop> {
    let slot = self.store_hidden(iterator, span);
    if self.generator_kind(iterator) == Some(false) {
      self.open_generator(slot, iterator, false, span);
    }
    let (head, item) = self.nested(|checker| {
      checker.read_slot(iterator, slot, span);
      let result = checker.call_method(next, iterator, span)?;
      Ok(checker.payload_type(result, SUCCESS_TAG as usize))
    })?;
    Ok(IteratorLoop { head, item })
  }

  pub(crate) fn repetition(
    &mut self,
    node: &'t Loop,
    start: Span,
    tested: Option<&'t Statement>,
  ) -> Result<Exits> {
    if self.loops.len() == MAX_BLOCKS as usize {
      return Err(error(start, "C106", "Block nesting limit exceeded"));
    }
    if let Some(label) = &node.label
      && self.label_distance(&label.text) != self.loops.len()
    {
      return Err(error(label.span, "C226", format!("Duplicate loop label '{}'", label.text)));
    }
    let mut saved = self.locals.len();
    let closers = self.closers.len();
    let Some(header) = self.attempt(|checker| checker.loop_header(node, start)) else {
      self.closers.truncate(closers);
      return self.loop_alone(node, tested);
    };
    let header = match &node.kind {
      LoopKind::Each { .. } => {
        if matches!(header, Header::Iterator { .. }) {
          // The iterator stays in its variable until the block ends.
          saved = self.locals.len() - 1;
        }
        header
      }
      _ => header,
    };
    let outer = self.enter();
    if let LoopKind::While(condition) = &node.kind {
      let tested = self.attempt(|checker| {
        let found = checker.expression(condition)?;
        if found != types::BOOLEAN {
          return Err(checker.mismatch(
            condition.whole(),
            "C216",
            "The condition has to be",
            types::BOOLEAN,
            found,
          ));
        }
        checker.emit(Op::Test, types::EMPTY, condition.start);
        Ok(())
      });
      if tested.is_none() {
        return self.loop_alone(node, None);
      }
    }
    // An anonymous function in the header can have loops of its own.
    let label = node.label.as_ref().map(|label| label.text.clone());
    self.loops.push(LoopState { label, has_break: false });
    self.block_level += 1;
    let mut exits = Exits::FALLS;
    if let LoopKind::Each { binding, lap: Lap { unwraps: Some(unwraps), .. }, value } = &node.kind {
      let opened =
        self.attempt(|checker| checker.open_item(&header, binding, *unwraps, start, value.whole()));
      if opened.is_none() {
        self.define_unknown(binding_names(binding), false);
      }
    } else if let LoopKind::Each { binding: Binding::Tuple(names), value, .. } = &node.kind {
      let slot = header.slot().ok_or_else(|| internal("a tuple without a loop variable"))?;
      let ty = self.locals[slot as usize + self.first_local()].ty;
      let place = Place { slot, variable: None, shared: None };
      self.emit(Op::Get { place, unopened: false }, ty, start);
      let defining = Defining { each: true, ..Defining::default() };
      self.unpack(defining, names, start, value.whole(), ty)?;
    }
    match tested {
      Some(test) => self.test_case(test)?,
      None => exits = self.block(&node.body),
    }
    self.block_level -= 1;
    let state = self.loops.pop().ok_or_else(|| internal("a lost loop"))?;
    let body = self.leave(outer);
    self.push_loop(header, body, start);
    self.closers.truncate(closers);
    self.locals.truncate(saved);
    let falls = !matches!(node.kind, LoopKind::Forever) || state.has_break;
    Ok(Exits { falls, returns: exits.returns, ..Exits::NONE })
  }

  fn loop_header(&mut self, node: &'t Loop, start: Span) -> Result<Header> {
    match &node.kind {
      LoopKind::Range { name, first, last, inclusive } => self.range_header(name, first, last, *inclusive),
      LoopKind::Each { binding, lap, value } => self.each_header(binding, lap, value, start),
      LoopKind::Forever | LoopKind::While(_) => Ok(Header::Forever),
    }
  }

  /// The header failed. The body can have errors of its own.
  fn loop_alone(&mut self, node: &'t Loop, tested: Option<&'t Statement>) -> Result<Exits> {
    self.block_level += 1;
    match &node.kind {
      LoopKind::Range { name, .. } => self.define_unknown([name], false),
      LoopKind::Each { binding, .. } => self.define_unknown(binding_names(binding), false),
      LoopKind::Forever | LoopKind::While(_) => {}
    }
    let label = node.label.as_ref().map(|label| label.text.clone());
    self.loops.push(LoopState { label, has_break: false });
    match tested {
      Some(test) => self.test_case(test)?,
      None => {
        self.block(&node.body);
      }
    }
    Err(consequence())
  }

  /// A range evaluates both ends once. Its slot belongs to the body.
  fn range_header(
    &mut self,
    name: &'t Name,
    first: &'t Expr,
    last: &'t Expr,
    inclusive: bool,
  ) -> Result<Header> {
    let mut index = fixed_binding(name, "it is a loop index")?;
    let mut start = self.expression(first)?;
    let literal = self.literal;
    let mut end = self.expression(last)?;
    self.unify(&mut start, literal, &mut end, self.literal)?;
    if !peak_bytecode::number::is_integer(start) {
      return Err(error(first.whole(), "C223", "Expected an integer range start"));
    }
    if !peak_bytecode::number::is_integer(end) {
      return Err(error(last.whole(), "C224", "Expected an integer range end"));
    }
    let operator = if inclusive { "..=" } else { ".." };
    crate::expressions::binary::require_same_number(start, end, operator, first.whole())?;
    index.ty = start;
    Ok(Header::Range { slot: self.add_local(index), number: start, inclusive })
  }

  fn each_header(
    &mut self,
    binding: &'t Binding,
    form: &Lap,
    value: &'t Expr,
    start: Span,
  ) -> Result<Header> {
    let mut source = self.expected_expression(value, types::EMPTY)?;
    self.note_output(source, value);
    // The names of an item that can fail come after its `?`.
    let hides = form.unwraps.is_some();
    let delegated = matches!(form.unwraps, Some((_, Unwraps::Delegates)));
    let waiting = match delegated {
      true => form.waits.or((self.generator_kind(source) == Some(true)).then_some(value.start)),
      false => form.waits,
    };
    if let Some(mark) = waiting {
      let item = if hides { hidden(types::EMPTY) } else { loop_variable(binding)? };
      return self.visit_waiting(source, item, mark, start);
    }
    if !self.is_list(source)
      && source > types::VOID
      && !self.operator_methods(source, "AsyncIterator")?.is_empty()
    {
      return Err(error(value.start, "C337", "Each value of this has to wait. Write '.await' before 'in'"));
    }
    let next = self.iterator_method(&mut source, value.start)?;
    if self.is_named(source) && next.is_none() {
      let text = self.type_text(source);
      let message = format!("Implement 'Iterable' for '{}' to visit it", clip(&text, 150));
      return Err(error(value.whole(), "C108", message));
    }
    if !self.is_list(source) && next.is_none() {
      let message = match source == types::TEXT {
        true => "Use chars() or bytes() to visit a string",
        false => "Expected a range, a list or an array",
      };
      return Err(error(value.whole(), "C108", message));
    }
    let mut item = if hides { hidden(types::EMPTY) } else { loop_variable(binding)? };
    if let Some(next) = next {
      let lap = self.visit_iterator(next, source, start)?;
      item.ty = lap.item;
      return Ok(Header::Iterator { slot: self.add_local(item), lap });
    }
    item.ty = self.payload_type(source, 0);
    let ty = item.ty;
    // Read a text directly instead of building its list.
    let characters = [TextOperation::Chars as u32, TextOperation::Bytes as u32];
    let text =
      self.region.pop_if(|last| matches!(last.op, Op::TextMethod(method) if characters.contains(&method)));
    let slot = self.add_local(item);
    Ok(match text {
      Some(Instruction { span, .. }) => Header::Each { slot, item: ty, span },
      None => Header::EachItem { slot },
    })
  }

  fn push_loop(&mut self, header: Header, body: Region, span: Span) {
    match header {
      Header::Forever => {
        self.emit(Op::Loop(body), types::EMPTY, span);
      }
      Header::Range { slot, number, inclusive } => {
        self.emit(Op::Range { slot, number, inclusive, body }, types::EMPTY, span);
      }
      Header::Each { slot, item, span } => {
        // The kind is the element type, which is a basic one.
        self.emit(Op::Each { slot, kind: item as u8, body }, types::EMPTY, span);
      }
      Header::EachItem { slot } => {
        self.emit(Op::EachItem { slot, body }, types::EMPTY, span);
      }
      Header::Iterator { slot, lap } => {
        let otherwise = vec![Instruction { span, ty: types::EMPTY, op: Op::Break(0) }];
        let outer = self.enter();
        self.region = lap.head;
        let op = Op::IfVariant { tag: SUCCESS_TAG, slot, body, otherwise };
        self.emit(op, lap.item, span);
        let all = self.leave(outer);
        self.emit(Op::Loop(all), types::EMPTY, span);
      }
    }
  }

  pub(crate) fn loop_exit(&mut self, label: Option<&'t Name>, stop: bool, start: Span) -> Result<Exits> {
    if self.loops.len() == self.loop_floor {
      let word = if stop { "break" } else { "continue" };
      return Err(error(start, "C225", format!("'{word}' outside a loop")));
    }
    let mut distance = 0;
    if let Some(label) = label {
      distance = self.label_distance(&label.text);
      if distance == self.loops.len() {
        return Err(error(label.span, "C227", format!("Unknown loop label '{}'", label.text)));
      }
    }
    if stop {
      let target = self.loops.len().checked_sub(distance + 1);
      let target = target.and_then(|index| self.loops.get_mut(index));
      target.ok_or_else(|| internal("a break without its loop"))?.has_break = true;
    }
    let target = self.loops.len().saturating_sub(distance);
    let first = self
      .closers
      .iter()
      .skip(self.closer_floor)
      .position(|closer| closer.loops >= target || (stop && closer.iterates && closer.loops + 1 == target));
    if let Some(first) = first {
      self.close_from(self.closer_floor + first, Exit::Done, start)?;
    }
    let op = if stop { Op::Break(distance as u32) } else { Op::Continue(distance as u32) };
    self.emit(op, types::EMPTY, start);
    Ok(if stop { Exits::BREAKS } else { Exits::CONTINUES })
  }
}

fn loop_variable(binding: &Binding) -> Result<Local> {
  match binding {
    Binding::One(name) => fixed_binding(name, "it is a loop variable"),
    Binding::Tuple(_) => Ok(hidden(types::EMPTY)),
  }
}

impl Header {
  /// Where the loop puts each item.
  fn slot(&self) -> Option<Slot> {
    match self {
      Self::Forever => None,
      Self::Range { slot, .. }
      | Self::Each { slot, .. }
      | Self::EachItem { slot }
      | Self::Iterator { slot, .. } => Some(*slot),
    }
  }
}
