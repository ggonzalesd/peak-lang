//! Everything that a program can use from the language has documentation.

use std::collections::HashSet;

use peak_bytecode::list::LIST_METHODS;
use peak_bytecode::text::TEXT_METHODS;
use peak_compiler::examine;
use peak_source::{NoFiles, Source};
use peak_syntax::ast::{ItemKind, Tree};
use peak_syntax::docs::documented;
use peak_syntax::load_modules;

/// The names with a comment, as `owner.name`.
fn names(text: &str) -> HashSet<String> {
  let named = documented(text).into_iter().filter_map(|found| {
    let start = found.name.offset as usize;
    let name = text.get(start..start + found.name.length as usize)?;
    let owner = if found.owner.is_empty() { String::new() } else { format!("{}.", found.owner) };
    Some(owner + name)
  });
  named.collect()
}

fn module(name: &str) -> Source {
  let text = peak_std::source(name).unwrap_or_default().as_bytes().to_vec();
  Source { path: format!("{name}.peak"), text, ..Source::default() }
}

/// What the first file declares for others, without a comment. Its module passes on
/// the names of `passed`.
fn silent(tree: &Tree, passed: &[String]) -> Vec<String> {
  let known = names(&tree.texts[0]);
  let own = tree.scripts.iter().find(|script| script.items.first().is_some_and(|item| item.start.file == 0));
  let items = own.map(|script| &script.items[..]).unwrap_or_default();
  let exported = |name: &str| {
    // The methods of a type can be in another file of its module.
    passed.iter().any(|passed| passed == name)
      || items.iter().any(|item| item.exported && peak_syntax::declares(item, name))
  };
  let mut missing = Vec::new();
  for item in items {
    match &item.kind {
      ItemKind::Function(function) if !function.is_private => {
        let owner = function.owner.as_ref().map(|owner| &*owner.text).unwrap_or_default();
        let name = format!("{owner}.{}", function.name.text);
        if exported(owner) && function.name.span.length > 0 {
          missing.push(name);
        } else if item.exported {
          // A function of a macro or of a recipe, such as `#json.list`.
          missing.push(function.name.text.trim_start_matches(['#', '@']).to_string());
        }
      }
      ItemKind::Macro { name, .. } | ItemKind::Decorator { name, .. } if item.exported => {
        missing.push(name.text.to_string())
      }
      ItemKind::Type(source) if item.exported => missing.push(source.name.text.to_string()),
      ItemKind::Interface { name, methods, .. } if item.exported => {
        missing.push(name.text.to_string());
        missing.extend(methods.iter().map(|method| format!("{}.{}", name.text, method.name.text)));
      }
      _ => {}
    }
  }
  missing.retain(|name| !known.contains(name));
  missing
}

/// What a module passes on from its other files.
fn passed_on(module_name: &str) -> Vec<String> {
  let tree = load_modules(module(module_name), &mut NoFiles, peak_std::source).tree;
  let own = tree.scripts.iter().find(|script| script.items.first().is_some_and(|item| item.start.file == 0));
  let items = own.map(|script| &script.items[..]).unwrap_or_default();
  let names = items.iter().filter(|item| item.exported).filter_map(|item| match &item.kind {
    ItemKind::Import(import) => Some(import.names.iter().map(|name| name.name.text.to_string())),
    _ => None,
  });
  names.flatten().collect()
}

#[test]
fn standard_modules() {
  // These methods have the comment of their interface.
  let inherited =
    [".to_string", ".equal", ".iterate", ".encode", ".decode", ".to_key", ".from_key", ".to_response"];
  for name in peak_std::FILES {
    let source = Source { path: format!("<{name}>"), ..module(name) };
    let loaded = load_modules(source, &mut NoFiles, peak_std::source);
    assert!(loaded.problems.is_empty(), "{name}: {:?}", loaded.problems);
    let folder = name.strip_suffix(".peak").and_then(|file| file.rsplit_once('/'));
    let passed = folder.map(|(folder, _)| passed_on(folder)).unwrap_or_default();
    let mut missing = silent(&loaded.tree, &passed);
    missing.retain(|name| !inherited.iter().any(|end| name.ends_with(end)));
    if folder.is_some() {
      // The rest is only for its module.
      missing.retain(|name| {
        let owner = name.split('.').next().unwrap_or_default();
        passed.iter().any(|passed| passed.trim_start_matches(['#', '@']) == owner)
      });
    } else {
      // A `@param` with a wrong name.
      let warnings = examine(module(name), &mut NoFiles).warnings;
      assert!(warnings.is_empty(), "{warnings:?}");
    }
    assert!(missing.is_empty(), "{name} has no documentation for {missing:?}");
  }
}

#[test]
fn given_names() {
  let known = names(peak_std::GIVEN);
  let lists = LIST_METHODS.iter().map(|method| format!("list.{}", method.name));
  let texts = TEXT_METHODS.iter().map(|method| format!("string.{}", method.name));
  let others =
    ["number.parse", "number.wrap", "number.min", "number.max", "failure.or_else", "failure.ok_or"];
  let console = [
    "console.log",
    "console.info",
    "console.warn",
    "console.error",
    "console.debug",
    "console.table",
    "console.timer",
    "stdin.read_line",
    "stdout.write_line",
    "io.console",
    "io.stdin",
    "Task.cancel",
    "Task.detach",
  ];
  let wanted = lists.chain(texts).chain(others.into_iter().chain(console).map(str::to_owned));
  let missing: Vec<_> = wanted.filter(|name| !known.contains(name)).collect();
  assert!(missing.is_empty(), "{missing:?}");
}
