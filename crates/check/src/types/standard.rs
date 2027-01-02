//! Types that are built from other types, and the ones that every program has.

use peak_bytecode::program::{FAILURE_TAG, SUCCESS_TAG, Type, types};
use peak_source::{Result, Span};
use peak_syntax::ast::{Module, Name, Text};

use crate::base::error;
use crate::state::{Checker, Definition, Kind, Variant};

/// The standard types, in the order in which `standard_types` registers them.
pub(crate) const LINE_OPTION: Type = types::FIRST_ENUM;
pub(crate) const IO_ERROR: Type = types::FIRST_ENUM + 1;
pub(crate) const LINE_RESULT: Type = types::FIRST_ENUM + 2;
pub(crate) const WRITE_RESULT: Type = types::FIRST_ENUM + 3;
pub(crate) const CAST_ERROR: Type = types::FIRST_ENUM + 4;
pub(crate) const PARSE_ERROR: Type = types::FIRST_ENUM + 5;
pub(crate) const INDEX_ERROR: Type = types::FIRST_ENUM + 6;
pub(crate) const TASK_CANCELLED: Type = types::FIRST_ENUM + 7;
pub(crate) const EXIT: Type = types::FIRST_ENUM + 8;
pub(crate) const TASK_ERROR: Type = types::FIRST_ENUM + 9;

/// A definition that is not a view, a version or abstract.
pub(crate) fn plain_definition(name: Option<Text>, kind: Kind, members: Vec<Variant>) -> Definition {
  Definition {
    name,
    module: Module::Builtin,
    kind,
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
    is_abstract: false,
    nesting: 0,
  }
}

fn variant(name: &str, payload: Type) -> Variant {
  Variant { name: Some(name.into()), payload, ..Variant::default() }
}

/// Members without a name, as in lists and functions.
pub(crate) fn unnamed(payload: Type) -> Variant {
  Variant { payload, ..Variant::default() }
}

impl<'t> Checker<'t> {
  pub(crate) fn register_type(&mut self, mut value: Definition) -> Type {
    // A view stays in the module of its type.
    value.module = match value.base {
      Some(base) => self.definition(base).module,
      None => self.module,
    };
    // The members of other named types are not known yet.
    if value.name.is_none() || matches!(value.kind, Kind::Option | Kind::Result) {
      let members = match value.base {
        Some(base) => &self.definition(base).members,
        None => &value.members,
      };
      for member in members {
        value.is_abstract |= self.is_abstract(member.payload);
        if self.nesting(member.payload) >= value.nesting {
          value.nesting = self.nesting(member.payload) + 1;
        }
      }
    }
    if let Kind::Method { function, .. } = value.kind {
      value.is_abstract = self.function(function).is_abstract;
    }
    let number = self.next_type();
    self.types.push(value);
    number
  }

  pub(crate) fn standard_enum(
    &mut self,
    kind: Kind,
    success: Type,
    failure: Type,
    span: Span,
  ) -> Result<Type> {
    let (success_tag, failure_tag) = (SUCCESS_TAG as usize, FAILURE_TAG as usize);
    let found = self.types.iter().position(|definition| {
      definition.kind == kind
        && definition.members[success_tag].payload == success
        && definition.members[failure_tag].payload == failure
    });
    if let Some(index) = found {
      return Ok(types::FIRST_ENUM + index as Type);
    }
    let [name, good, bad] = match kind {
      Kind::Option => ["Option", "Some", "None"],
      _ => ["Result", "Ok", "Err"],
    };
    let members = vec![variant(good, success), variant(bad, failure)];
    let number = self.register_type(plain_definition(Some(name.into()), kind, members));
    if self.types_ready && self.instantiating == 0 && self.enum_depth(number) == 0 {
      return Err(error(span, "C238", "Enum nesting limit exceeded"));
    }
    Ok(number)
  }

  /// A length of zero makes a list.
  pub(crate) fn list_type(&mut self, element: Type, length: u32) -> Type {
    let kind = if length == 0 { Kind::List } else { Kind::Array { length } };
    let found = self.types.iter().position(|definition| {
      definition.kind == kind && definition.base.is_none() && definition.members[0].payload == element
    });
    match found {
      Some(index) => types::FIRST_ENUM + index as Type,
      None => self.register_type(plain_definition(None, kind, vec![unnamed(element)])),
    }
  }

  pub(crate) fn standard_types(&mut self) -> Result<()> {
    let none = Span::default();
    self.standard_enum(Kind::Option, types::TEXT, types::EMPTY, none)?;
    let text = |name| variant(name, types::TEXT);
    self.register_named(
      "IoError",
      vec![
        text("Read"),
        text("Write"),
        text("NotFound"),
        text("AlreadyExists"),
        text("Denied"),
        text("Other"),
      ],
    );
    self.standard_enum(Kind::Result, LINE_OPTION, IO_ERROR, none)?;
    self.standard_enum(Kind::Result, types::VOID, IO_ERROR, none)?;
    self.register_named("CastError", vec![text("OutOfRange")]);
    self.register_named("ParseError", vec![text("Invalid"), text("OutOfRange")]);
    self.register_named("IndexError", vec![text("OutOfRange")]);
    let empty = |name| variant(name, types::EMPTY);
    self.register_named("TaskCancelled", vec![empty("Cancelled")]);
    self.register_named("Exit", vec![empty("Done"), empty("Failed"), empty("Cancelled")]);
    self.register_named("TaskError", vec![text("Stopped"), empty("Cancelled")]);
    Ok(())
  }

  fn register_named(&mut self, name: &str, members: Vec<Variant>) {
    self.register_type(plain_definition(Some(name.into()), Kind::Enum, members));
  }

  /// A new type parameter.
  pub(crate) fn opaque_type(&mut self, name: Text) -> Type {
    let mut value = plain_definition(Some(name), Kind::Parameter, Vec::new());
    value.is_abstract = true;
    self.register_type(value)
  }

  pub(crate) fn tuple_type(&mut self, parts: &[Type]) -> Type {
    // Digits cannot clash with the field names of a program.
    let fields: Vec<Variant> =
      parts.iter().enumerate().map(|(index, &part)| variant(&format!("{index:03}"), part)).collect();
    self.intern_shape(&fields, false)
  }

  /// The parts are what it takes and then what it returns.
  pub(crate) fn function_type(&mut self, parts: &[Type]) -> Type {
    let found = self.types.iter().position(|definition| {
      definition.kind == Kind::Function
        && definition.members.len() == parts.len()
        && definition.members.iter().zip(parts).all(|(member, &part)| member.payload == part)
    });
    match found {
      Some(index) => types::FIRST_ENUM + index as Type,
      None => {
        let members = parts.iter().map(|&part| unnamed(part)).collect();
        self.register_type(plain_definition(None, Kind::Function, members))
      }
    }
  }

  /// An anonymous struct or, with `is_record`, an anonymous record.
  pub(crate) fn intern_shape(&mut self, fields: &[Variant], is_record: bool) -> Type {
    let found = self.types.iter().position(|definition| {
      definition.kind == Kind::Record
        && definition.name.is_none()
        && definition.base.is_none()
        && definition.is_record == is_record
        && definition.members.len() == fields.len()
        && definition
          .members
          .iter()
          .zip(fields)
          .all(|(member, field)| member.payload == field.payload && member.name == field.name)
    });
    match found {
      Some(index) => types::FIRST_ENUM + index as Type,
      None => {
        let mut definition = plain_definition(None, Kind::Record, fields.to_vec());
        definition.is_record = is_record;
        definition.members.iter_mut().for_each(|member| member.readonly |= is_record);
        self.register_type(definition)
      }
    }
  }

  pub(crate) fn intern_view(&mut self, owner: Type, frozen: &[bool], tracking: bool) -> Type {
    let mut frozen = frozen.to_vec();
    frozen.resize(self.members(owner).len(), false);
    let found = self.types.iter().position(|definition| {
      definition.base == Some(owner)
        && definition.tracking_receiver == tracking
        && !definition.is_readonly
        && definition.frozen == frozen
    });
    if let Some(index) = found {
      return types::FIRST_ENUM + index as Type;
    }
    let view = self.new_view(owner);
    let definition = self.definition_mut(view);
    definition.tracking_receiver = tracking;
    definition.frozen = frozen;
    view
  }

  /// A view with the same permissions as its base.
  pub(crate) fn new_view(&mut self, owner: Type) -> Type {
    let base = self.definition(owner);
    let view = Definition {
      name: base.name.clone(),
      module: base.module,
      kind: base.kind,
      members: Vec::new(),
      depth: base.depth,
      visiting: base.visiting,
      base: Some(owner),
      is_record: base.is_record,
      is_pack: base.is_pack,
      is_extern: base.is_extern,
      is_parallel: base.is_parallel,
      tracking_receiver: false,
      is_readonly: false,
      readonly: None,
      changes: base.changes,
      frozen: vec![false; base.members.len()],
      generic: base.generic,
      arguments: base.arguments.clone(),
      is_abstract: base.is_abstract,
      nesting: base.nesting,
    };
    self.register_type(view)
  }
}

/// Keeps the fields sorted by name and remembers their place in the source.
pub(crate) fn insert_field(fields: &mut Vec<Variant>, order: &mut Vec<u32>, name: &Name) -> Result<()> {
  if fields.len() == 255 {
    return Err(error(name.span, "C230", "Too many fields"));
  }
  let text: &str = &name.text;
  let index = fields.iter().take_while(|field| field.name.as_deref() < Some(text)).count();
  if fields.get(index).is_some_and(|field| field.name.as_deref() == Some(text)) {
    return Err(error(name.span, "C252", format!("Duplicate field '{text}'")));
  }
  for place in order.iter_mut() {
    if *place >= index as u32 {
      *place += 1;
    }
  }
  order.push(index as u32);
  fields.insert(index, Variant { name: Some(name.text.clone()), ..Variant::default() });
  Ok(())
}
