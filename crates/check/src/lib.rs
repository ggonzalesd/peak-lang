//! Resolves names, types, permissions and moves, and writes the typed code.

#![allow(
  dead_code,
  unused_variables,
  unused_imports,
  reason = "stubs while check.c is being ported, see PORTING.md"
)]

mod base;
mod built;
mod calls;
mod check;
mod effects;
mod errors;
mod export;
mod expressions;
mod functions;
mod generics;
mod imports;
mod interfaces;
mod lambdas;
mod lists;
mod matching;
mod mocks;
mod ownership;
mod state;
mod statements;
mod testing;
mod types;
mod variables;

pub use check::check;
