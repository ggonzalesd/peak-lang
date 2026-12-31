//! The order in which a program is checked.

use peak_bytecode::program::{FindNative, types};
use peak_ir::{BoxInfo, Module as IrModule, Region, Variable as IrVariable};
use peak_source::Result;
use peak_syntax::ast::{ItemKind, Module, Tree};

use crate::base::error;
use crate::state::{Checker, Literal};

impl<'t> Checker<'t> {
  pub(crate) fn new(tree: &'t Tree, find_native: FindNative) -> Self {
    Self {
      tree,
      find_native,
      module: Module::Builtin,
      imports: vec![Vec::new(); tree.scripts.len()],
      types: Vec::new(),
      types_ready: false,
      aliases: Vec::new(),
      generics: Vec::new(),
      scope: Default::default(),
      bound_lists: Vec::new(),
      instantiating: 0,
      families: Default::default(),
      interfaces: Vec::new(),
      implementations: Vec::new(),
      bound_checks: Vec::new(),
      impls_ready: false,
      declaring: None,
      mocks: Vec::new(),
      functions: Vec::new(),
      pending: Vec::new(),
      active: None,
      region: Vec::new(),
      locals: Vec::new(),
      variables: Vec::new(),
      globals: Vec::new(),
      boxes: Vec::new(),
      frames: Vec::new(),
      environments: Vec::new(),
      block_level: 0,
      item_position: 0,
      loops: Vec::new(),
      loop_floor: 0,
      tests: Vec::new(),
      test_depth: 0,
      testing: false,
      // Group zero is the one of unknown records.
      groups: vec![Default::default()],
      origin: 0,
      move_floor: 0,
      deferred: Vec::new(),
      expected: types::EMPTY,
      literal: Literal::default(),
      compared: None,
      custom_equal: false,
      large_literals: Vec::new(),
    }
  }
}

/// Checks a program and writes its typed code.
pub fn check(tree: &Tree, find_native: FindNative) -> Result<IrModule> {
  Checker::new(tree, find_native).check_program().map_err(|failure| {
    let path = tree.files.get(failure.span.file as usize).cloned();
    match path {
      Some(path) => failure.in_file(path),
      None => failure,
    }
  })
}

impl<'t> Checker<'t> {
  fn check_program(mut self) -> Result<IrModule> {
    self.module = Module::Builtin;
    self.standard_types()?;
    self.import_all()?;
    self.define_types()?;
    // Declare every name first. Main code runs next because it decides the
    // types of the global variables that functions use.
    self.declare_impls()?;
    let tree = self.tree;
    for (module, script) in tree.scripts.iter().enumerate() {
      self.module = Module::File(module as u32);
      self.declare_functions(script)?;
    }
    self.module = Module::File(tree.scripts.len() as u32);
    for id in 0..self.implementations.len() {
      if self.implementations[id].interface.is_some() {
        self.check_impl(id)?;
      }
    }
    self.check_main()?;
    let main = std::mem::take(&mut self.region);
    // Checking a body can add functions, so the count is not fixed.
    let mut id = 0;
    while id < self.next_function() {
      self.check_function(id)?;
      id += 1;
    }
    self.check_deferred()?;
    self.finish_environments();
    Ok(self.export(main))
  }

  fn import_all(&mut self) -> Result<()> {
    let tree = self.tree;
    for (module, script) in tree.scripts.iter().enumerate() {
      self.module = Module::File(module as u32);
      for (item, found) in script.items.iter().enumerate() {
        if matches!(found.kind, ItemKind::Import(_)) {
          self.import_names(script, item)?;
        }
      }
    }
    Ok(())
  }

  fn check_main(&mut self) -> Result<()> {
    self.region = Vec::new();
    let tree = self.tree;
    let mut reachable = true;
    for (module, script) in tree.scripts.iter().enumerate() {
      self.module = Module::File(module as u32);
      for (position, item) in script.items.iter().enumerate() {
        let ItemKind::Statement(statement) = &item.kind else { continue };
        if !reachable {
          return Err(error(item.start, "C214", "Unreachable statement"));
        }
        self.item_position = position;
        reachable = self.statement(statement)?.falls;
      }
    }
    self.module = Module::File(tree.scripts.len() as u32);
    Ok(())
  }

  fn export(mut self, main: Region) -> IrModule {
    let types = self.export_types();
    let functions = self.export_functions();
    let globals =
      self.globals.iter().map(|&variable| self.layout(self.variables[variable as usize].ty)).collect();
    let variables = self.variables.iter().map(|variable| IrVariable { global: variable.global }).collect();
    let boxes = self.boxes.iter().map(|state| BoxInfo { record: state.record }).collect();
    IrModule {
      types,
      functions,
      variables,
      boxes,
      globals,
      tests: std::mem::take(&mut self.tests),
      main,
      files: self.tree.files.clone(),
    }
  }
}
