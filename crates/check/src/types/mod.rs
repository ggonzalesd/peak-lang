//! The table of types.

mod annotation;
mod declare;
mod finite;
pub(crate) mod lookup;
mod mismatch;
mod query;
mod readonly;
mod standard;
mod text;

pub(crate) use annotation::written_arguments;
pub(crate) use lookup::{is_reserved, item_generics, item_name};
pub(crate) use standard::*;
