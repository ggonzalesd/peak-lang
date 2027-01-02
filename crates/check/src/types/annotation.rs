//! Turns the types that a program writes into type numbers.

use peak_bytecode::number;
use peak_bytecode::program::{MAX_MEMBERS, Type, types};
use peak_source::{Result, Span};
use peak_syntax::ast::{Member, Name, TypeKind, TypeNode};

use crate::base::{error, internal};
use crate::state::{Checker, GenericId, Kind};
use crate::types::insert_field;

/// The type of a field, which only the variants of an enum lack.
fn field_type(member: &Member) -> Result<&TypeNode> {
  member.ty.as_ref().ok_or_else(|| internal("a field without a type"))
}

fn plural(count: usize) -> &'static str {
  if count == 1 { "" } else { "s" }
}

impl<'t> Checker<'t> {
  /// A type that has values.
  pub(crate) fn value_annotation(&mut self, node: &'t TypeNode) -> Result<Type> {
    let ty = self.annotation(node)?;
    // A type parameter can be `void`.
    if ty == types::VOID && &*node.name.text == "void" {
      return Err(error(node.name.span, "C292", "void has no value to store"));
    }
    Ok(ty)
  }

  pub(crate) fn applied_type(
    &mut self,
    generic: GenericId,
    name: &Name,
    arguments: &'t [TypeNode],
  ) -> Result<Type> {
    self.note_type(name);
    let generic = match arguments {
      [_, _] => self.with_output(generic).unwrap_or(generic),
      _ => generic,
    };
    let scope = self.generics[generic].scope.clone();
    let count = scope.len();
    if arguments.len() != count {
      if self.notes.is_some() {
        // An editor wants to know about the ones that are already there.
        self.type_arguments(arguments)?;
      }
      let text = &name.text;
      if self.target.is_some() && arguments.is_empty() {
        let names: Vec<&str> = scope.iter().map(|entry| &*entry.name).collect();
        let names = names.join(", ");
        let message = format!("Write the type parameters, as in impl<{names}> {text}<{names}>");
        return Err(error(name.span, "C315", message));
      }
      let more = if count == 1 { "" } else { ", ..." };
      let message = format!("'{text}' needs {count} type argument{}, as in {text}<int{more}>", plural(count));
      return Err(error(name.span, "C315", message));
    }
    let types = self.type_arguments(arguments)?;
    self.require_packs(&scope, &types, name.span)?;
    self.require_bounds(&scope, &types, 0, name.span)?;
    self.instantiate_type(generic, &types, name.span, false)
  }

  /// The arguments of a generic type, which can be `void`.
  fn type_arguments(&mut self, nodes: &'t [TypeNode]) -> Result<Vec<Type>> {
    nodes.iter().map(|node| self.annotation(node)).collect()
  }

  pub(crate) fn annotation(&mut self, node: &'t TypeNode) -> Result<Type> {
    let name = &node.name;
    match &node.kind {
      TypeKind::Shape { is_record, fields } => self.shape_annotation(fields, *is_record, name.span),
      TypeKind::List { element, length } => {
        let element = self.value_annotation(element)?;
        Ok(self.list_type(element, length.unwrap_or(0) as u32))
      }
      TypeKind::Readonly(inner) => self.readonly_annotation(inner, name.span),
      TypeKind::Tuple { values } => {
        if values.len() > MAX_MEMBERS as usize {
          return Err(error(name.span, "C230", "Too many values"));
        }
        let mut parts = Vec::with_capacity(values.len());
        for value in values {
          parts.push(self.value_annotation(field_type(value)?)?);
        }
        Ok(self.tuple_type(&parts))
      }
      TypeKind::Function { parameters, result, error: failure } => {
        let mut parts = Vec::with_capacity(parameters.len() + 1);
        for node in parameters {
          match &node.kind {
            TypeKind::Spread(inner) => parts.extend(self.spread_annotation(inner)?),
            _ => parts.push(self.value_annotation(node)?),
          }
        }
        if parts.len() >= MAX_MEMBERS as usize {
          return Err(error(name.span, "C221", "Too many parameters"));
        }
        let mut result = self.annotation(result)?;
        if let Some(failure) = failure {
          let failure = self.value_annotation(failure)?;
          result = self.standard_enum(Kind::Result, result, failure, name.after)?;
        }
        parts.push(result);
        Ok(self.function_type(&parts))
      }
      TypeKind::Spread(_) => Err(internal("a list of types out of a function")),
      TypeKind::Family { arguments } => {
        let Some(first) = arguments.first() else { return Err(internal("a family without types")) };
        let success = self.annotation(first)?;
        let (kind, failure) = match arguments.get(1) {
          Some(second) => (Kind::Result, self.annotation(second)?),
          None => (Kind::Option, types::EMPTY),
        };
        self.standard_enum(kind, success, failure, name.after)
      }
      TypeKind::Name { arguments } => self.name_annotation(node, arguments),
    }
  }

  fn shape_annotation(&mut self, members: &'t [Member], is_record: bool, span: Span) -> Result<Type> {
    let mut fields = Vec::with_capacity(members.len());
    let mut order = Vec::with_capacity(members.len());
    for member in members {
      insert_field(&mut fields, &mut order, &member.name)?;
      let ty = self.value_annotation(field_type(member)?)?;
      if let Some(&place) = order.last() {
        fields[place as usize].payload = ty;
      }
    }
    match is_record {
      true => self.record_shape(&fields, span),
      false => Ok(self.intern_shape(&fields, false)),
    }
  }

  /// `int`, `User` or `Box<int>`, maybe with readonly fields.
  fn name_annotation(&mut self, node: &'t TypeNode, arguments: &'t [TypeNode]) -> Result<Type> {
    let name = &node.name;
    let text: &str = &name.text;
    let basic = match text {
      "string" => types::TEXT,
      "bool" => types::BOOLEAN,
      "void" => types::VOID,
      _ => number::from_name(text),
    };
    let no_parameters = || error(name.span, "C315", format!("'{text}' has no type parameters"));
    if basic != types::EMPTY {
      return if arguments.is_empty() { Ok(basic) } else { Err(no_parameters()) };
    }
    let parameter = self.scope.iter().any(|entry| entry.name == name.text);
    let generic = if parameter { None } else { self.find_generic(text) };
    let ty = match generic {
      Some(generic) => self.applied_type(generic, name, arguments)?,
      None => self.named_type(name)?,
    };
    if text == "Task" && ty == types::EMPTY {
      let [result] = arguments else {
        return Err(error(name.span, "C315", "'Task' needs 1 type argument, as in Task<int>"));
      };
      let result = self.annotation(result)?;
      return Ok(self.task_type(result));
    }
    if ty == types::EMPTY && self.find_interface(text).is_some() {
      let message = format!("'{text}' is an interface. Use it to limit a type parameter, as in <T: {text}>");
      return Err(error(name.span, "C325", message));
    }
    if ty == types::EMPTY {
      return Err(self.unknown_type(name));
    }
    if generic.is_none() && !arguments.is_empty() {
      return Err(no_parameters());
    }
    if node.frozen.is_empty() {
      return Ok(ty);
    }
    self.readonly_view(ty, node)
  }

  fn readonly_view(&mut self, ty: Type, node: &'t TypeNode) -> Result<Type> {
    if !self.is_struct(ty) {
      return Err(error(node.name.after, "C270", "Expected a struct before readonly fields"));
    }
    // An alias can already protect some fields.
    let protected = self.definition(ty).frozen.clone();
    let mut frozen = vec![false; self.members(ty).len()];
    for field in &node.frozen {
      let index = self.member_index(ty, field)?;
      if frozen[index] {
        let message = format!("Repeated readonly field '{}'", field.text);
        return Err(error(field.after, "C274", message));
      }
      frozen[index] = true;
    }
    for (now, before) in frozen.iter_mut().zip(protected) {
      *now |= before;
    }
    let base = self.layout(ty);
    Ok(self.intern_view(base, &frozen, false))
  }
}

pub(crate) fn written_arguments(node: &TypeNode) -> &[TypeNode] {
  match &node.kind {
    TypeKind::Name { arguments } => arguments,
    _ => &[],
  }
}
