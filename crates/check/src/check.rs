//! The order in which a program is checked.

use peak_bytecode::program::{FindNative, types};
use peak_ir::Module as IrModule;
use peak_source::Result;
use peak_syntax::ast::{Module, Tree};

use crate::base::missing;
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
  Err(missing("check"))
}
