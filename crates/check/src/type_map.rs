//! What `TypeMap` needs from the compiler. Each type that the program keeps in
//! one is a field of the same struct, so finding a value is reading a field.

use peak_bytecode::program::{FAILURE_TAG, Type, types};
use peak_ir::{FunctionId, ModuleType, Op};
use peak_source::Span;

use crate::state::{Checker, Scope};

const EMPTY: &str = "std/collections.empty_fields";
const READ: &str = "std/collections.read_field";
const WRITE: &str = "std/collections.write_field";

#[derive(Debug, Default)]
pub(crate) struct TypeMapFields {
  /// The function that makes an empty struct, and the type of the struct.
  maker: Option<(FunctionId, Type)>,
  /// An Option of each type.
  fields: Vec<Type>,
}

impl<'t> Checker<'t> {
  pub(crate) fn is_type_map_native(name: &str) -> bool {
    matches!(name, EMPTY | READ | WRITE)
  }

  /// The parameters are on the stack. Whether it is one of its functions.
  pub(crate) fn type_map_native(&mut self, id: FunctionId, name: &str, span: Span) -> bool {
    let function = self.function(id);
    let (result, value) = (function.result, function.parameters.get(1).copied());
    match (name, value) {
      // All the fields are known only after the whole program.
      (EMPTY, _) => self.type_map.maker = Some((id, result)),
      (READ, _) => {
        let field = self.type_map_field(result);
        self.emit(Op::Field(field), result, span);
      }
      (WRITE, Some(value)) => {
        let field = self.type_map_field(value);
        self.emit(Op::SetField(field), types::EMPTY, span);
        self.read_slot(result, 0, span);
      }
      _ => return false,
    }
    true
  }

  fn type_map_field(&mut self, option: Type) -> u32 {
    // The generic function is not in the program.
    if self.is_abstract(option) {
      return 0;
    }
    let fields = &mut self.type_map.fields;
    let found = fields.iter().position(|&field| field == option);
    found.unwrap_or_else(|| {
      fields.push(option);
      fields.len() - 1
    }) as u32
  }

  pub(crate) fn finish_type_map(&mut self) {
    let Some((maker, ty)) = self.type_map.maker else { return };
    let span = self.function(maker).span;
    let fields = self.type_map.fields.clone();
    self.start_body(maker, Scope::default());
    for &field in &fields {
      self.construct(field, FAILURE_TAG, span);
    }
    self.emit(Op::Struct { order: (0..fields.len() as u32).collect() }, ty, span);
    self.emit(Op::Return, types::EMPTY, span);
    self.finish_body(maker);
  }

  /// The checker sees a struct without fields, and the program has all of them.
  pub(crate) fn export_type_map(&self, types: &mut [ModuleType]) {
    let Some((_, ty)) = self.type_map.maker else { return };
    let fields = self.type_map.fields.iter().map(|&field| self.layout(field)).collect();
    if let Some(found) = types.get_mut((ty - types::FIRST_ENUM) as usize) {
      *found = ModuleType::Struct(fields);
    }
  }

  /// It can have values of any type, also the ones that cannot leave a thread.
  pub(crate) fn is_type_map(&self, ty: Type) -> bool {
    self.is_library_type(ty, "std/collections", "TypeMap")
  }
}
