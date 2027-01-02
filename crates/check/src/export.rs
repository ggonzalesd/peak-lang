//! Copies the tables to the typed module.

use std::collections::HashMap;

use peak_bytecode::program::{SUCCESS_TAG, Type, types};
use peak_ir::{Function as IrFunction, ModuleType};

use crate::state::{Checker, Definition, Kind};

fn members_of(ty: &ModuleType) -> &[Type] {
  match ty {
    ModuleType::Struct(members)
    | ModuleType::Frozen(members)
    | ModuleType::Enum(members)
    | ModuleType::Option(members)
    | ModuleType::Result(members)
    | ModuleType::Function(members) => members,
    ModuleType::List(member)
    | ModuleType::Array { element: member, .. }
    | ModuleType::Task(member)
    | ModuleType::Same(member) => std::slice::from_ref(member),
    ModuleType::Hidden | ModuleType::Method { .. } => &[],
  }
}

impl<'t> Checker<'t> {
  fn export_type(&self, source: &Definition) -> ModuleType {
    if source.is_abstract {
      return ModuleType::Hidden;
    }
    if let Some(base) = source.base {
      return ModuleType::Same(base);
    }
    let first = source.members.first().map_or(types::EMPTY, |member| member.payload);
    let open = match source.kind {
      Kind::Task => self.is_open(first),
      Kind::Result => {
        source.members.get(SUCCESS_TAG as usize).is_some_and(|good| good.payload == types::EMPTY)
      }
      _ => false,
    };
    if open {
      return ModuleType::Hidden;
    }
    let members: Vec<Type> = source.members.iter().map(|member| self.layout(member.payload)).collect();
    let element = members.first().copied();
    match (source.kind, element) {
      (Kind::Record, _) if source.is_record || (source.is_parallel && !source.is_extern) => {
        ModuleType::Frozen(members)
      }
      (Kind::Record, _) => ModuleType::Struct(members),
      (Kind::Enum, _) => ModuleType::Enum(members),
      (Kind::Option, _) => ModuleType::Option(members),
      (Kind::Result, _) => ModuleType::Result(members),
      (Kind::Method { function, bound }, _) => ModuleType::Method { function, bound },
      (Kind::List, Some(element)) => ModuleType::List(element),
      (Kind::Array { length }, Some(element)) => ModuleType::Array { element, length },
      (Kind::Task, Some(result)) => ModuleType::Task(result),
      (Kind::Function, _) => ModuleType::Function(members),
      // A parameter is abstract, and a list has one element.
      (Kind::Parameter | Kind::Spread | Kind::Task | Kind::List | Kind::Array { .. }, _) => {
        ModuleType::Hidden
      }
    }
  }

  pub(crate) fn export_types(&self) -> Vec<ModuleType> {
    let mut result: Vec<ModuleType> = self.types.iter().map(|source| self.export_type(source)).collect();
    self.join_versions(&mut result);
    self.export_type_map(&mut result);
    result
  }

  /// `User[]` and a list of `readonly User` are the same for the VM, and so are
  /// the versions of a generic type that only differ in that. Two types are
  /// taken as the same until something inside them is not.
  fn join_versions(&self, result: &mut [ModuleType]) {
    let place = |ty: Type| ty.checked_sub(types::FIRST_ENUM).map(|place| place as usize);
    let mut classes: Vec<usize> = (0..result.len()).map(|index| self.version_key(index)).collect();
    let mut count = 0;
    loop {
      let class_of = |ty: Type| place(ty).map_or((false, ty as usize), |place| (true, classes[place]));
      let mut known = HashMap::new();
      let next: Vec<usize> = (result.iter().enumerate())
        .map(|(index, ty)| {
          let inside: Vec<_> = members_of(ty).iter().map(|&ty| class_of(ty)).collect();
          *known.entry((classes[index], std::mem::discriminant(ty), inside)).or_insert(index)
        })
        .collect();
      let found = known.len();
      classes = next;
      if found == count {
        break;
      }
      count = found;
    }
    for (index, &first) in classes.iter().enumerate() {
      if first != index && !matches!(result[index], ModuleType::Hidden | ModuleType::Same(_)) {
        result[index] = ModuleType::Same(types::FIRST_ENUM + first as Type);
      }
    }
  }

  /// Types with other keys are never the same: two structs of a program, or two
  /// arrays with other lengths.
  fn version_key(&self, index: usize) -> usize {
    let source = &self.types[index];
    let first = |same: &dyn Fn(&Definition) -> bool| self.types.iter().position(same).unwrap_or(index);
    match (source.kind, source.generic) {
      _ if source.base.is_some() || source.is_abstract => index,
      (Kind::Record | Kind::Enum, Some(generic)) => first(&|other| other.generic == Some(generic)),
      (Kind::Record, None) if source.name.is_none() => {
        first(&|other| other.kind == Kind::Record && other.name.is_none() && other.base.is_none())
      }
      (Kind::List | Kind::Array { .. } | Kind::Option | Kind::Result | Kind::Task | Kind::Function, _) => {
        first(&|other| other.kind == source.kind && other.base.is_none())
      }
      _ => index,
    }
  }

  pub(crate) fn export_functions(&mut self) -> Vec<IrFunction> {
    let mut result = Vec::with_capacity(self.functions.len());
    for id in 0..self.next_function() {
      let body = std::mem::take(&mut self.function_mut(id).body);
      let source = self.function(id);
      result.push(IrFunction {
        parameters: source.parameters.iter().map(|&ty| self.layout(ty)).collect(),
        result: self.layout(source.result),
        body,
        skipped: source.is_abstract,
        first_slot: source.first_slot,
      });
    }
    result
  }
}
