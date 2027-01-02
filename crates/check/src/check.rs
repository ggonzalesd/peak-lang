//! The order in which a program is checked.

use std::collections::HashMap;

use peak_bytecode::program::{FindNative, types};
use peak_ir::{BoxInfo, Module as IrModule, Region, Variable as IrVariable};
use peak_source::{Diagnostic, Result, Span};
use peak_syntax::ast::{ItemKind, Module, Tree};

use crate::base::{error, internal};
use crate::interfaces::extensions::{given_modules, reachable_modules};
use crate::state::{Checker, Literal};
use crate::using::Exit;

impl<'t> Checker<'t> {
  pub(crate) fn new(tree: &'t Tree, find_native: FindNative) -> Self {
    Self {
      tree,
      find_native,
      module: Module::Builtin,
      imports: vec![Vec::new(); tree.scripts.len()],
      reachable: reachable_modules(tree),
      given: given_modules(tree),
      types: Vec::new(),
      types_ready: false,
      aliases: Vec::new(),
      generics: Vec::new(),
      scope: Default::default(),
      bound_lists: Vec::new(),
      instantiating: 0,
      families: Default::default(),
      target: None,
      unproved: Vec::new(),
      unfrozen: Vec::new(),
      scouting: false,
      incomplete: Vec::new(),
      interfaces: Vec::new(),
      implementations: Vec::new(),
      bound_checks: Vec::new(),
      impls_ready: false,
      declaring: None,
      mocks: Vec::new(),
      functions: Vec::new(),
      named_functions: HashMap::new(),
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
      closers: Vec::new(),
      closer_floor: 0,
      opening: None,
      tests: Vec::new(),
      test_depth: 0,
      testing: false,
      // Group zero is the one of unknown records.
      groups: vec![Default::default()],
      origin: 0,
      move_floor: 0,
      deferred: Vec::new(),
      bodies: Vec::new(),
      readonly_functions: Vec::new(),
      type_map: Default::default(),
      parallel: tree
        .scripts
        .iter()
        .flat_map(|script| &script.items)
        .any(|item| matches!(&item.kind, ItemKind::Function(function) if function.is_parallel)),
      expected: types::EMPTY,
      literal: Literal::default(),
      compared: None,
      custom_equal: false,
      large_literals: Vec::new(),
      problems: Default::default(),
      notes: None,
      fallible_tasks: Vec::new(),
      declared: Vec::new(),
      lost_outputs: Vec::new(),
      empty_lists: Vec::new(),
      owned_parts: Vec::new(),
      offers: Default::default(),
    }
  }
}

/// Checks a program and writes its typed code, or gives all its errors.
pub fn check(tree: &Tree, find_native: FindNative) -> std::result::Result<IrModule, Vec<Diagnostic>> {
  let mut checker = Checker::new(tree, find_native);
  let main = match checker.check_program() {
    Ok(main) if checker.problems.count == 0 => main,
    Ok(_) => return Err(checker.sorted_problems()),
    Err(problem) => {
      checker.report(*problem);
      return Err(checker.sorted_problems());
    }
  };
  Ok(checker.export(main))
}

impl<'t> Checker<'t> {
  /// In the order of their files and positions.
  fn sorted_problems(&mut self) -> Vec<Diagnostic> {
    let mut problems = std::mem::take(&mut self.problems.found);
    if problems.is_empty() {
      problems.push(*internal("a failure without its error"));
    }
    problems.sort_by_key(|problem| (problem.span.file, problem.span.offset));
    for problem in &mut problems {
      if let Some(path) = self.tree.files.get(problem.span.file as usize) {
        problem.path.clone_from(path);
      }
    }
    problems
  }

  /// Gives the main code. The errors of statements and functions are in
  /// `problems`.
  pub(crate) fn check_program(&mut self) -> Result<Region> {
    self.module = Module::Builtin;
    self.standard_types()?;
    self.import_all();
    self.define_types()?;
    // Declare every name first. Main code runs next because it decides the
    // types of the global variables that functions use.
    let count = self.problems.count;
    self.declare_impls()?;
    self.stop_after(count)?;
    let tree = self.tree;
    for (module, script) in tree.scripts.iter().enumerate() {
      self.module = Module::File(module as u32);
      self.attempt(|checker| checker.declare_functions(script));
    }
    self.module = Module::File(tree.scripts.len() as u32);
    for id in 0..self.implementations.len() {
      if self.implementations[id].interface.is_some() {
        self.attempt(|checker| checker.check_impl(id));
      } else if self.implementations[id].extension {
        self.check_extension(id);
      }
    }
    self.check_parallel_structs();
    self.problems.before = self.problems.count;
    self.check_main();
    let main = std::mem::take(&mut self.region);
    // Checking a body can add functions, so the count is not fixed.
    let mut id = 0;
    while id < self.next_function() {
      self.problems.before = self.problems.count;
      self.attempt(|checker| checker.check_function(id));
      let damaged = self.is_damaged();
      self.function_mut(id).is_damaged |= damaged;
      id += 1;
    }
    // These need to know everything that each function does.
    self.stop_after(0)?;
    self.check_deferred();
    self.check_parallel();
    self.check_readonly_functions();
    self.check_divisions(&main);
    self.stop_after(0)?;
    self.finish_environments();
    self.finish_type_map();
    Ok(main)
  }

  fn import_all(&mut self) {
    let tree = self.tree;
    for (module, script) in tree.scripts.iter().enumerate() {
      self.module = Module::File(module as u32);
      for (item, found) in script.items.iter().enumerate() {
        if matches!(found.kind, ItemKind::Import(_)) {
          self.import_names(script, item);
        }
      }
    }
  }

  fn check_main(&mut self) {
    self.region = Vec::new();
    let tree = self.tree;
    let mut reachable = true;
    for (module, script) in tree.scripts.iter().enumerate() {
      self.module = Module::File(module as u32);
      for (position, item) in script.items.iter().enumerate() {
        let ItemKind::Statement(statement) = &item.kind else { continue };
        if !reachable {
          let problem = error(item.start, "C214", "Unreachable statement");
          self.report(*self.unless_damaged(problem));
        }
        self.item_position = position;
        reachable = self.guarded_statement(statement).falls;
      }
    }
    if reachable && !self.closers.is_empty() {
      self.attempt(|checker| checker.close_from(0, Exit::Done, Span::default()));
    }
    self.closers.clear();
    self.module = Module::File(tree.scripts.len() as u32);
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
