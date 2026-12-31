//! `peak fmt`: gives a script its canonical layout.

mod layout;
#[cfg(test)]
mod tests;
mod track;

pub use layout::format_script;
