//! The table of types.

mod annotation;
mod declare;
mod finite;
mod lookup;
mod query;
mod standard;
mod text;

pub(crate) use annotation::written_arguments;
pub(crate) use lookup::is_reserved;
pub(crate) use standard::*;
