//! The language server. It speaks the Language Server Protocol over two
//! streams. One thread reads the messages and answers, and another one checks
//! the programs.

mod changes;
mod checking;
mod completion;
mod cursor;
mod docs;
mod documents;
mod hover;
mod index;
mod names;
mod paths;
mod position;
mod problems;
mod protocol;
mod server;
mod signature;
mod symbols;
mod tokens;
mod transport;
mod uri;
mod usages;
mod words;

use std::io::{BufRead, Write};

/// Works until the editor says so or closes the input. The result is true if
/// the editor said goodbye as the protocol asks. The thread needs
/// `peak_syntax::STACK_SIZE`.
pub fn serve(input: &mut dyn BufRead, output: impl Write + Send + 'static) -> bool {
  server::run(input, transport::Client::new(output))
}
