//! Tells Zed how to start `peak lsp`.

use zed_extension_api::settings::LspSettings;
use zed_extension_api::{Command, Extension, LanguageServerId, Result, Worktree, register_extension};

struct Peak;

impl Extension for Peak {
  fn new() -> Self {
    Self
  }

  /// The program of the settings, or the `peak` of the PATH.
  fn language_server_command(&mut self, id: &LanguageServerId, worktree: &Worktree) -> Result<Command> {
    let binary = LspSettings::for_worktree(id.as_ref(), worktree).ok().and_then(|settings| settings.binary);
    let (path, arguments) = binary.map(|binary| (binary.path, binary.arguments)).unwrap_or_default();
    let command = path.or_else(|| worktree.which("peak")).ok_or(
      "peak is not in the PATH. Write its path in the settings, at lsp.peak.binary.path",
    )?;
    let args = arguments.unwrap_or_else(|| vec!["lsp".to_string()]);
    Ok(Command { command, args, env: Vec::new() })
  }
}

register_extension!(Peak);
