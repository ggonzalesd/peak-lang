//! How a program writes a type, for messages.

use peak_bytecode::number;
use peak_bytecode::program::{Type, types};
use peak_source::clip;

use crate::state::{Checker, InterfaceId, Kind};

const TEXT_BYTES: usize = 159;
const LIST_BYTES: usize = 150;
/// Leaves space for the end, so that the braces are always closed.
const SHAPE_BYTES: usize = 150;

fn cut(mut text: String) -> String {
  let length = clip(&text, TEXT_BYTES).len();
  text.truncate(length);
  text
}

impl<'t> Checker<'t> {
  pub(crate) fn join_types(&self, name: &str, arguments: &[Type], open: &str, close: &str) -> String {
    let mut text = String::from(name);
    if !arguments.is_empty() {
      text.push_str(open);
    }
    for (index, &argument) in arguments.iter().enumerate() {
      if text.len() >= LIST_BYTES {
        break;
      }
      if index > 0 {
        text.push_str(", ");
      }
      text.push_str(&self.type_text(argument));
    }
    if !arguments.is_empty() && text.len() < LIST_BYTES {
      text.push_str(close);
    }
    cut(text)
  }

  pub(crate) fn type_text(&self, ty: Type) -> String {
    match ty {
      types::EMPTY => return "?".into(),
      types::VOID => return "void".into(),
      types::TEXT => return "string".into(),
      types::BOOLEAN => return "bool".into(),
      _ if ty < types::FIRST_ENUM => return number::name(ty).unwrap_or("?").into(),
      _ => {}
    }
    if self.is_readonly(ty) {
      return cut(format!("readonly {}", self.inner_text(self.layout(ty))));
    }
    if self.is_readonly_function(ty) {
      return cut(format!("readonly {}", self.type_text(self.layout(ty))));
    }
    let base = self.layout(ty);
    let source = self.definition(base);
    let part =
      |index: usize| self.type_text(source.members.get(index).map_or(types::EMPTY, |member| member.payload));
    let parts: Vec<Type> = source.members.iter().map(|member| member.payload).collect();
    match source.kind {
      Kind::Option => return cut(format!("Option<{}>", part(0))),
      Kind::Result => return cut(format!("{} ! {}", part(0), part(1))),
      Kind::List | Kind::Array { .. } => {
        let apart = |element| self.is_readonly_list(element) || self.kind(element) == Some(Kind::Function);
        let element = if parts.first().is_some_and(|&element| apart(element)) {
          format!("({})", part(0))
        } else {
          part(0)
        };
        let length =
          if let Kind::Array { length } = source.kind { length.to_string() } else { String::new() };
        return cut(format!("{element}[{length}]"));
      }
      Kind::Method { .. } => return "a method".into(),
      Kind::Spread => return cut(format!("...{}", part(0))),
      Kind::Task => return cut(format!("Task<{}>", part(0))),
      Kind::Function => {
        let takes = parts.split_last().map_or(&[][..], |(_, takes)| takes);
        let list = match takes {
          [] => "()".into(),
          _ => self.join_types("", takes, "(", ")"),
        };
        return cut(format!("fn{list} -> {}", part(parts.len().saturating_sub(1))));
      }
      _ => {}
    }
    if source.generic.is_some() {
      let name = source.name.as_deref().unwrap_or("");
      let name =
        name.strip_suffix("GeneratorOutput").map_or(name.into(), |start| format!("{start}Generator"));
      return self.join_types(&name, &source.arguments, "<", ">");
    }
    if let Some(name) = &source.name {
      return name.to_string();
    }
    match self.is_tuple(base) {
      true if parts.is_empty() => "()".into(),
      true => self.join_types("", &parts, "(", ")"),
      false => self.shape_text(base),
    }
  }

  /// `record { id: int, name: string }`, with the fields that fit.
  fn shape_text(&self, ty: Type) -> String {
    let source = self.definition(ty);
    let mut text = String::from(if source.is_record { "record {" } else { "struct {" });
    for (index, member) in source.members.iter().enumerate() {
      let comma = if index > 0 { "," } else { "" };
      let name = member.name.as_deref().unwrap_or("");
      let field = format!("{comma} {name}: {}", self.type_text(member.payload));
      if text.len() + field.len() > SHAPE_BYTES {
        text.push_str(comma);
        text.push_str(" ...");
        break;
      }
      text.push_str(&field);
    }
    text.push_str(" }");
    text
  }

  /// The base of a readonly type, without the `readonly` of what is inside.
  fn inner_text(&self, ty: Type) -> String {
    let base = if self.is_readonly(ty) { self.layout(ty) } else { ty };
    if ty < types::FIRST_ENUM {
      return self.type_text(ty);
    }
    let source = self.definition(base);
    match source.kind {
      Kind::List | Kind::Array { .. } => {
        let element = self.inner_text(source.members.first().map_or(types::EMPTY, |member| member.payload));
        match source.kind {
          Kind::Array { length } => format!("{element}[{length}]"),
          _ if element.starts_with("readonly ") => format!("({element})[]"),
          _ => format!("{element}[]"),
        }
      }
      Kind::Record | Kind::Enum if source.generic.is_some() => {
        let name = source.name.as_deref().unwrap_or("");
        let arguments: Vec<String> = source.arguments.iter().map(|&ty| self.inner_text(ty)).collect();
        cut(format!("{name}<{}>", arguments.join(", ")))
      }
      _ => self.type_text(base),
    }
  }

  pub(crate) fn bound_text(&self, interface: InterfaceId, arguments: &[Type]) -> String {
    let count = self.interfaces[interface].scope.len() - 1 - usize::from(self.has_output(interface));
    let shown = arguments.get(..count).unwrap_or(arguments);
    self.join_types(self.interface_name(interface), shown, "<", ">")
  }
}
