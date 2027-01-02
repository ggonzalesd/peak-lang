//! What other languages write, and how Peak says it. A person or an agent that
//! knows them tries their words first, so an error answers with the right one.
//! Every list is here.

type Words = &'static [(&'static [&'static str], &'static str)];

/// Words that start something, seen when the next token does not fit.
const STARTS: Words = &[
  (&["var"], "Use 'let', or 'const' if it does not change"),
  (&["mut"], "A 'let' can always change"),
  (&["function", "func", "fun", "def", "proc"], "Write 'fn name(a: int) -> int { ... }'"),
  (&["while"], "Write 'for condition { ... }'"),
  (&["do"], "Write 'loop { ... }' and leave it with 'break'"),
  (&["switch", "when"], "Write 'match value { 1 => ..., _ => ... }'"),
  (&["class"], "Use 'struct' for the fields and 'impl' for the methods"),
  (&["trait", "protocol"], "Use 'interface'"),
  (&["throw", "raise"], "Use 'fail', in a function that returns 'T ! E'"),
  (&["try"], "Handle an error with '?', '!' or 'f() catch error { ... }'"),
  (&["new"], "Write 'P { age: 1 }', or a static function such as 'P.create()'"),
  (&["elif", "elseif", "elsif"], "Write 'else if'"),
  (&["not"], "Write '!'"),
  (&["pub", "public"], "Use 'export'"),
  (&["import", "use", "include"], "Write 'from \"module\" import { name };'"),
  (&["default"], "Export a name, as in 'export fn f() -> void { ... }'"),
  (&["await"], "Write it after the value, as in 'f().await'"),
  (&["lambda"], "Write a function as '(x) => x + 1'"),
  (&["self"], "Use 'this', which has no type"),
  (&["print", "println", "echo", "puts"], "Use console.log(...)"),
  (&["if"], "An 'if' gives no value. Write 'match big { true => 1, _ => 2 }'"),
];

/// Words in the middle of something, seen where another token goes.
const MIDDLES: Words = &[
  (&["and"], "Write '&&'"),
  (&["or"], "Write '||'"),
  (&["of"], "Write 'for x in list { ... }'"),
  (&["as"], "Convert with a function, as in 'float(x)'"),
  (&["extends", "implements"], "Write 'impl Interface for Type { ... }'. A type has no parent"),
  (&["instanceof"], "Use 'match' to know the variant of an enum"),
  (&["function"], "Write 'fn name(a: int) -> int { ... }'"),
  (&["while"], "Write 'for condition { ... }'"),
];

const VALUES: Words = &[
  (&["null", "nil", "undefined", "nullptr"], "Use None, in an Option"),
  (&["True", "TRUE"], "Use true"),
  (&["False", "FALSE"], "Use false"),
  (&["self"], "Use this"),
  (&["print", "println", "printf", "echo", "puts", "fmt"], "Use console.log(...)"),
  (&["panic", "abort"], "Use 'fail', or assert(false, \"why\") to stop the program"),
  (&["assert_eq"], "Write assert(a == b)"),
  (&["JSON"], "Use Json, as in Json.parse(text), from \"std/json\""),
  (&["Math"], "Import the functions of \"std/math\""),
  (&["require"], "Write 'from \"module\" import { name };'"),
  (&["str", "String", "toString"], "Write the value in a text, as in \"{value}\""),
  (&["parseInt", "Number", "atoi"], "Use int.parse(text)"),
  (&["parseFloat"], "Use float.parse(text)"),
  (&["len"], "Use list.length"),
  (&["range"], "Write 0..10"),
  (&["setTimeout"], "Use sleep(ms).await, from \"std/time\""),
  (&["fetch"], "Use http, from \"std/http\""),
  (&["Promise"], "An async function gives a Task. \"std/task\" has all, race and Promise"),
];

const TYPES: Words = &[
  (&["number", "Number"], "Use int or float"),
  (&["boolean", "Boolean"], "Use bool"),
  (&["str", "String"], "Use string"),
  (&["integer", "Integer", "long", "bigint", "usize", "isize"], "Use int, which has 64 bits"),
  (&["double", "Double"], "Use float, which has 64 bits"),
  (&["byte"], "Use u8"),
  (&["Vec", "Array", "List", "list"], "Write a list as int[]"),
  (&["HashMap", "Dict", "dict", "Record", "Dictionary"], "Use Map, from \"std/collections\""),
  (&["HashSet"], "Use Set, from \"std/collections\""),
  (&["Promise", "Future"], "Use Task"),
  (&["null", "undefined", "nil"], "Use Option<T>"),
  (&["any", "unknown", "object", "Any"], "Use a generic <T>, or Data, from \"std/data\""),
];

/// A method, and the ones that do the same. A type has some of them.
const METHODS: &[(&[&str], &[&str])] = &[
  (&["len", "size", "count"], &["length"]),
  (&["append", "add", "push_back"], &["push"]),
  (&["concat", "addAll", "extend_from_slice"], &["extend"]),
  (&["includes", "has", "contains_key", "containsKey"], &["contains", "has"]),
  (&["toUpperCase", "to_uppercase", "upper", "uppercased"], &["to_upper"]),
  (&["toLowerCase", "to_lowercase", "lower", "lowercased"], &["to_lower"]),
  (&["strip"], &["trim"]),
  (&["substring", "substr"], &["slice"]),
  (&["replaceAll", "replace_all"], &["replace"]),
  (&["charAt", "characters"], &["chars"]),
  (&["some"], &["any"]),
  (&["every"], &["all"]),
  (&["fold"], &["reduce"]),
  (&["sorted"], &["sort"]),
  (&["reversed"], &["reverse"]),
  (&["unshift", "prepend"], &["insert"]),
  (&["shift", "pop_front"], &["remove"]),
  (&["copy", "to_vec"], &["clone"]),
  (&["unwrap_or", "unwrap_or_else", "unwrap_or_default"], &["or_else"]),
];

fn find(words: Words, word: &str) -> Option<&'static str> {
  words.iter().find(|(names, _)| names.contains(&word)).map(|(_, advice)| *advice)
}

fn sentence(words: Words, word: &str) -> Option<String> {
  find(words, word).map(|advice| format!("Peak has no '{word}' here. {advice}"))
}

/// The advice for a name that is not a value, such as `null`.
pub fn value(name: &str) -> Option<&'static str> {
  find(VALUES, name)
}

/// The advice for a name that is not a type, such as `number`.
pub fn type_name(name: &str) -> Option<&'static str> {
  find(TYPES, name)
}

/// The advice for a method that no type has, because Peak has syntax for it.
pub fn method(name: &str) -> Option<&'static str> {
  match name {
    "forEach" | "for_each" | "each" => Some("Write 'for value in list { ... }'"),
    "unwrap" | "expect" => Some("Write '!' after the value"),
    _ => None,
  }
}

/// The methods of Peak that do what this one does in another language.
pub fn methods(name: &str) -> &'static [&'static str] {
  METHODS.iter().find(|(names, _)| names.contains(&name)).map_or(&[], |(_, known)| known)
}

/// A word before the token that does not fit, as in `var a`.
pub(crate) fn start(word: &str) -> Option<String> {
  sentence(STARTS, word)
}

/// A word that is the token that does not fit, as in `a and b`.
pub(crate) fn middle(word: &str) -> Option<String> {
  sentence(MIDDLES, word)
}

/// Symbols of other languages where a value goes. `before` ends just where
/// `rest` starts.
pub(crate) fn operand(before: &str, rest: &str) -> Option<&'static str> {
  Some(match () {
    () if rest.starts_with('=') && before.ends_with("==") => "Write '=='. It never converts types",
    () if rest.starts_with('=') && before.ends_with("!=") => "Write '!='. It never converts types",
    () if rest.starts_with("++") || (rest.starts_with('+') && before.ends_with('+')) => {
      "Peak has no '++'. Write 'i += 1'"
    }
    () if before.ends_with("--") => "Peak has no '--'. Write 'i -= 1'",
    () if rest.starts_with('*') && before.ends_with('*') => "Peak has no '**'. Use pow, from \"std/math\"",
    () if rest.starts_with("...") => "'...' does not go here. Add the values of a list with 'extend'",
    () if rest.starts_with('|') => "Write a function as '(x) => x + 1'",
    () => return None,
  })
}

/// Symbols of other languages after a value, where the statement should end.
pub(crate) fn ending(before: &str, rest: &str) -> Option<&'static str> {
  let line = rest.lines().next().unwrap_or("");
  let value = before.trim_end();
  Some(match () {
    () if value.ends_with("??") => "Peak has no '??'. Use or_else, as in 'name.or_else(\"nobody\")'",
    () if value.ends_with('?') && line.contains(':') => {
      "Peak has no '? :'. Write 'match big { true => 1, _ => 2 }'"
    }
    () if rest.starts_with(":=") => "Peak has no ':='. Write 'let name = value;'",
    () if line.starts_with("if ") && line.contains(" else ") => "Write 'match big { true => 1, _ => 2 }'",
    () => return None,
  })
}

/// Symbols of other languages where a type goes.
pub(crate) fn type_symbol(before: &str, rest: &str) -> Option<&'static str> {
  Some(match () {
    () if rest.starts_with('&') => "Peak has no '&' in a type. Write the type alone",
    () if rest.starts_with('=') && before.ends_with(':') => "Peak has no ':='. Write 'let name = value;'",
    () if rest.starts_with('{') => "Write 'struct { age: int }', or declare a struct with a name",
    () => return None,
  })
}
