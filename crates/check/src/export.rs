//! Copies the tables to the typed module.

use peak_bytecode::program::{SUCCESS_TAG, Type, types};
use peak_ir::{Function as IrFunction, ModuleType};

use crate::state::{Checker, Definition, Kind};

impl<'t> Checker<'t> {
  fn export_type(&self, source: &Definition) -> ModuleType {
    if source.base.is_some() || source.is_abstract {
      return ModuleType::Hidden;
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
      (Kind::Record, _) if source.is_record => ModuleType::Frozen(members),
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
      (Kind::Parameter | Kind::Task | Kind::List | Kind::Array { .. }, _) => ModuleType::Hidden,
    }
  }

  pub(crate) fn export_types(&self) -> Vec<ModuleType> {
    let mut result: Vec<ModuleType> = self.types.iter().map(|source| self.export_type(source)).collect();
    self.export_type_map(&mut result);
    result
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
