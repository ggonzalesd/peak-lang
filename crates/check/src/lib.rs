//! Resolves names, types, permissions and moves, and writes the typed code.

mod base;
mod built;
mod calls;
mod check;
mod effects;
mod errors;
mod export;
mod expressions;
mod functions;
mod generators;
mod generics;
mod imports;
mod interfaces;
mod lambdas;
mod lists;
mod matching;
mod mocks;
mod notes;
mod offers;
mod ownership;
mod parallel;
mod records;
mod recovery;
mod state;
mod statements;
mod suggest;
mod tasks;
mod testing;
mod types;
mod using;
mod variables;
mod warnings;

pub use check::check;
pub use notes::{Meaning, Names, Note, explore};
pub use offers::{CURSOR, Offers, Place};
pub use warnings::warnings;
