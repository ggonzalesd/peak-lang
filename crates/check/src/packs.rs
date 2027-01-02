//! Lists of types: `<...A>`, `fn(...A) -> R`, `(...values) =>` and
//! `f(...values)`. Where the types are known, a list of them is a tuple.

use peak_bytecode::program::{MAX_MEMBERS, Type, types};
use peak_ir::{Op, Place};
use peak_source::{Diagnostic, Result, Span, clip};
use peak_syntax::ast::{Expr, ExprKind, Lambda, Parameter, TypeNode};

use crate::base::error;
use crate::functions::bodies::PARAMETER_REASON;
use crate::generics::infer::Inference;
use crate::state::{Checker, Kind, ScopeEntry};
use crate::types::{plain_definition, unnamed};
use crate::variables::{fixed_binding, hidden};

pub(crate) fn misplaced_spread(argument: &Expr) -> Box<Diagnostic> {
  let message = "'...' only goes in the call of a function that is in a variable, as in f(...values)";
  error(argument.start, "C371", message)
}

impl<'t> Checker<'t> {
  /// A list of types: the parameter of `<...A>`, or what took its place.
  fn is_pack(&self, ty: Type) -> bool {
    self.is_tuple(ty) || (self.has_kind(ty, Kind::Parameter) && self.definition(ty).is_pack)
  }

  /// Each type of a list, or only `...A` while nobody knows them.
  fn spread(&mut self, pack: Type) -> Vec<Type> {
    if self.is_tuple(pack) {
      return self.members(pack).iter().map(|member| member.payload).collect();
    }
    let found = self.types.iter().position(|definition| {
      definition.kind == Kind::Spread && definition.members.first().is_some_and(|inner| inner.payload == pack)
    });
    vec![match found {
      Some(index) => types::FIRST_ENUM + index as Type,
      None => self.register_type(plain_definition(None, Kind::Spread, vec![unnamed(pack)])),
    }]
  }

  /// The list of types that `parts` are. Nothing else can go with `...A`.
  fn pack_of(&mut self, parts: &[Type]) -> Option<Type> {
    match parts {
      [only] if self.has_kind(*only, Kind::Spread) => Some(self.payload_type(*only, 0)),
      _ if parts.iter().any(|&part| self.has_kind(part, Kind::Spread)) => None,
      _ => Some(self.tuple_type(parts)),
    }
  }

  /// The `A` of `fn(...A) -> R`.
  pub(crate) fn spread_annotation(&mut self, node: &'t TypeNode) -> Result<Vec<Type>> {
    let ty = self.annotation(node)?;
    let declared = self.scope.iter().any(|entry| entry.is_pack && entry.name == node.name.text);
    if declared && self.is_pack(ty) {
      return Ok(self.spread(ty));
    }
    if declared && self.scouting {
      return Ok(vec![ty]);
    }
    let text = clip(&node.name.text, 80);
    let message = match self.has_kind(ty, Kind::Parameter) {
      true => format!("'{text}' is one type. Declare it as <...{text}> to be a list of them"),
      false => format!("'{text}' is not a list of types, such as the 'A' of <...A>"),
    };
    Err(error(node.name.span, "C371", message))
  }

  /// Only a list of types takes the place of `...A`.
  pub(crate) fn require_packs(&self, scope: &[ScopeEntry], arguments: &[Type], span: Span) -> Result<()> {
    let wrong = scope.iter().zip(arguments).find(|(entry, ty)| entry.is_pack && !self.is_pack(**ty));
    let Some((entry, &ty)) = wrong.filter(|_| !self.scouting) else { return Ok(()) };
    let (name, text) = (clip(&entry.name, 60), self.type_text(ty));
    let message =
      format!("'...{name}' takes a list of types, as in (int, string), not '{}'", clip(&text, 80));
    Err(error(span, "C371", message))
  }

  /// The parts of two functions that go together. `...A` takes all the ones that
  /// are left.
  pub(crate) fn pair_parts(&mut self, wanted: &[Type], found: &[Type]) -> Vec<(Type, Type)> {
    let pairs = |wanted: &[Type], found: &[Type]| -> Vec<(Type, Type)> {
      wanted.iter().copied().zip(found.iter().copied()).collect()
    };
    let Some(at) = wanted.iter().position(|&part| self.has_kind(part, Kind::Spread)) else {
      return pairs(wanted, found);
    };
    let after = wanted.len() - at - 1;
    let Some(end) = found.len().checked_sub(after).filter(|&end| end >= at) else { return Vec::new() };
    let mut result = pairs(&wanted[..at], found);
    result.extend(pairs(&wanted[at + 1..], &found[end..]));
    if let Some(pack) = self.pack_of(&found[at..end]) {
      result.push((self.payload_type(wanted[at], 0), pack));
    }
    result
  }

  /// The parts of a function with the types that are known. The others are
  /// `EMPTY`, also a whole list of them.
  pub(crate) fn substitute_parts(
    &mut self,
    inference: &Inference,
    parts: &[Type],
    span: Span,
  ) -> Result<Vec<Type>> {
    let mut result = Vec::with_capacity(parts.len());
    for &part in parts {
      if !self.has_kind(part, Kind::Spread) {
        result.push(self.substitute(inference, part, span)?);
        continue;
      }
      match self.substitute(inference, self.payload_type(part, 0), span)? {
        types::EMPTY => result.push(types::EMPTY),
        pack => result.extend(self.spread(pack)),
      }
    }
    match result.len() > MAX_MEMBERS as usize {
      true => Err(error(span, "C221", "Too many parameters")),
      false => Ok(result),
    }
  }

  /// An anonymous function says how many types an unknown `...A` has.
  pub(crate) fn open_pack(&self, wanted: &[Type], parts: &mut Vec<Type>, value: &Expr) {
    let ExprKind::Lambda(source) = &value.kind else { return };
    let Some(at) = wanted.iter().position(|&part| self.has_kind(part, Kind::Spread)) else { return };
    if source.has_rest || parts.get(at) != Some(&types::EMPTY) {
      return;
    }
    let others = wanted.len().saturating_sub(2);
    if let Some(count) = source.parameters.len().checked_sub(others) {
      parts.splice(at..=at, std::iter::repeat_n(types::EMPTY, count));
    }
  }

  /// The context gives as many values as the anonymous function takes.
  pub(crate) fn check_count(&self, source: &Lambda, known: &[Type], span: Span) -> Result<()> {
    let count = source.parameters.len();
    let takes = known.len().saturating_sub(1);
    if source.has_rest && takes + 1 >= count {
      return Ok(());
    }
    if let Some(&spread) = known.iter().find(|&&part| self.has_kind(part, Kind::Spread)) {
      let text = self.type_text(spread);
      let message =
        format!("This function takes '{0}'. Write (...values) => to have them all", clip(&text, 80));
      return Err(error(span, "C329", message));
    }
    if count == takes {
      return Ok(());
    }
    let plural = if takes == 1 { "" } else { "s" };
    Err(error(span, "C329", format!("Expected a function that takes {takes} value{plural}")))
  }

  /// The types of `...values`, which are written or come from the context.
  pub(crate) fn rest_parts(&mut self, rest: &'t Parameter, given: Option<&[Type]>) -> Result<Vec<Type>> {
    let name = &rest.name;
    let text = clip(&name.text, 60);
    let given = given.filter(|given| !given.contains(&types::EMPTY));
    if let Some(written) = &rest.ty {
      let ty = self.value_annotation(written)?;
      if !self.is_pack(ty) {
        let found = self.type_text(ty);
        let message =
          format!("'...{text}' takes a list of types, as in (int, string), not '{}'", clip(&found, 80));
        return Err(error(written.name.span, "C371", message));
      }
      let parts = self.spread(ty);
      if given.is_some_and(|given| given != parts) {
        let message = format!("'...{text}' receives other types here");
        return Err(error(name.span, "C329", message));
      }
      return Ok(parts);
    }
    let Some(given) = given else {
      let message = format!("Write the types of '...{text}', as in (...{text}: (int, string)) => ...");
      return Err(error(name.span, "C329", message));
    };
    if self.pack_of(given).is_none() {
      let message = format!("'...{text}' takes only the list of types. Give a name to the values before it");
      return Err(error(name.span, "C329", message));
    }
    Ok(given.to_vec())
  }

  /// Takes the last parameters, and puts all of them in the variable of
  /// `...values`.
  pub(crate) fn collect_rest(&mut self, source: &Lambda, rest: &Parameter, taken: &[Type]) -> Result<()> {
    let name = &rest.name;
    if &*name.text != "_" && source.parameters.iter().filter(|other| other.name.text == name.text).count() > 1
    {
      return Err(error(name.span, "C206", format!("Duplicate variable '{}'", name.text)));
    }
    let slots: Vec<_> = taken.iter().map(|&ty| (self.add_local(hidden(ty)), ty)).collect();
    for (slot, ty) in slots {
      self.read_slot(ty, slot, name.span);
    }
    let pack = self.pack_of(taken).ok_or_else(|| crate::base::internal("a list of types with others"))?;
    if self.is_tuple(pack) {
      self.emit(Op::Struct { order: (0..taken.len() as u32).collect() }, pack, name.span);
    }
    let mut local = fixed_binding(name, PARAMETER_REASON)?;
    local.ty = pack;
    let slot = self.add_local(local);
    self.emit(Op::Set(Place { slot, variable: None, shared: None }), pack, name.span);
    Ok(())
  }

  /// Puts each value of `...values` on the stack, and gives their types.
  pub(crate) fn spread_argument(&mut self, value: &'t Expr) -> Result<Vec<Type>> {
    let ty = self.expected_expression(value, types::EMPTY)?;
    if !self.is_pack(ty) {
      let text = self.type_text(ty);
      let message =
        format!("'...' needs a tuple or the values of '(...values) =>', not '{}'", clip(&text, 80));
      return Err(error(value.whole(), "C371", message));
    }
    let parts = self.spread(ty);
    if self.is_tuple(ty) {
      let slot = self.store_hidden(ty, value.start);
      for index in 0..parts.len() {
        self.read_field(slot, ty, index as u32, value.start);
      }
    }
    Ok(parts)
  }
}
