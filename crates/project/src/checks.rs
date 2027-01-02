//! Checks the meaning of an entry, so that a wrong name is never ignored.

use peak_source::{Result, is_library_file};

use crate::manifest::{Entry, Value};
use crate::names::{has_parent, is_package_name, is_version, source_problem};
use crate::reader::{Reader, Word};

fn member_problem(text: &[u8]) -> Option<&'static str> {
  if text.first().is_none_or(|&c| c == b'/') || has_parent(text) {
    return Some("A member is a folder inside the workspace");
  }
  let star = text.iter().position(|&c| c == b'*')?;
  let whole = star + 1 == text.len() && (star == 0 || text.get(star - 1) == Some(&b'/'));
  (!whole).then_some("The * takes the place of the whole last folder, as in \"packages/*\"")
}

/// Where a library of C is.
const LIBRARIES: [&[u8]; 3] = [b"system", b"linux-x64", b"linux-arm64"];

/// A table such as `native.sqlite3`.
fn is_library(table: &[u8]) -> bool {
  table.starts_with(b"native.")
}

fn check_key(reader: &Reader, table: &[u8], key: &Word) -> Result<()> {
  let name = key.text.as_slice();
  let problem = match table {
    b"" => Some("Write this below a table such as [package]"),
    b"package" => {
      let known: [&[u8]; 5] = [b"name", b"version", b"description", b"license", b"repository"];
      (!known.contains(&name)).then_some("[package] has name, version, description, license and repository")
    }
    b"build" => (name != b"output").then_some("[build] only has output"),
    b"workspace" => (name != b"members").then_some("[workspace] only has members"),
    b"native" => (name != b"allow").then_some("[native] only has allow"),
    _ if is_library(table) => {
      (!LIBRARIES.contains(&name)).then_some("[native.<name>] has system, or linux-x64 and linux-arm64")
    }
    b"aliases" => (name.first() != Some(&b'@') || name.iter().any(|c| b"/\\{}".contains(c)))
      .then_some("An alias starts with @ and has no /"),
    _ => (!is_package_name(name)).then_some("The name of a package has lowercase letters, digits, - and _"),
  };
  match problem {
    Some(message) => reader.wrong(key.span, message),
    None => Ok(()),
  }
}

fn value_problem(table: &[u8], key: &[u8], value: &[u8]) -> Option<&'static str> {
  match table {
    b"aliases" => (!value.starts_with(b"./") || has_parent(value))
      .then_some("Expected a path of this package, as in \"./src\""),
    b"build" => (value.is_empty() || value.ends_with(b"/") || value.starts_with(b"/") || has_parent(value))
      .then_some("Expected a file of this package, as in \"build/app\""),
    b"package" => match key {
      b"version" => (!is_version(value)).then_some("Expected three numbers, as in \"1.0.0\""),
      b"name" => {
        (!is_package_name(value)).then_some("The name of a package has lowercase letters, digits, - and _")
      }
      _ => None,
    },
    _ if is_library(table) && key != b"system" => {
      let inside = !value.is_empty() && !value.starts_with(b"/") && !has_parent(value);
      (!inside).then_some("Expected a file of this package, as in \"native/libtax.so\"")
    }
    _ if is_library(table) => (!is_library_file(&String::from_utf8_lossy(value)))
      .then_some("Expected the file of a library of the system, as in \"libsqlite3.so.0\""),
    b"dependencies" => source_problem(value, false),
    _ => source_problem(value, true),
  }
}

/// Returns the name of the package if the entry is the one that says it.
pub(crate) fn check(reader: &Reader, entry: &Entry) -> Result<Option<String>> {
  let (table, key) = (entry.table.as_slice(), &entry.key);
  check_key(reader, table, key)?;
  match &entry.value {
    Value::List(values) if table == b"workspace" => {
      for value in values {
        if let Some(problem) = member_problem(&value.text) {
          return reader.wrong(value.span, problem);
        }
      }
      Ok(None)
    }
    Value::List(values) if table == b"native" => {
      match values.iter().find(|value| !is_package_name(&value.text)) {
        Some(value) => reader.wrong(value.span, "Expected the name of a package"),
        None => Ok(None),
      }
    }
    Value::List(_) => reader.wrong(key.span, "Expected one text and not a list"),
    Value::Text(value) if table == b"workspace" => {
      reader.wrong(value.span, "Expected a list, as in [\"packages/*\"]")
    }
    Value::Text(value) if table == b"native" => {
      reader.wrong(value.span, "Expected a list, as in [\"sqlite\"]")
    }
    Value::Text(value) => match value_problem(table, &key.text, &value.text) {
      Some(problem) => reader.wrong(value.span, problem),
      None => {
        let named = table == b"package" && key.text == b"name";
        Ok(named.then(|| String::from_utf8_lossy(&value.text).into_owned()))
      }
    },
  }
}
