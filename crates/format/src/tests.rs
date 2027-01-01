//! Layouts that depend on more than the two tokens around a gap.

use super::format_script;

fn formats(source: &str, expected: &str) {
  assert_eq!(format_script(source).as_deref(), Ok(expected));
}

#[test]
fn generics_and_shifts() {
  formats("let a:Map<string,Option<int>> =b>>c;", "let a: Map<string, Option<int>> = b >> c;\n");
  formats("x>>=1;let y=a<b;", "x >>= 1;\nlet y = a < b;\n");
}

#[test]
fn records_and_copied_fields() {
  formats(
    "record A<T>{a:readonly T[],b:Option<readonly (readonly int[])[]>}",
    "record A<T> {\n  a: readonly T[],\n  b: Option<readonly (readonly int[])[]>\n}\n",
  );
  formats("let a=A{... b,c:1};", "let a = A {\n  ...b,\n  c: 1\n};\n");
}

#[test]
fn prefixes_lists_and_attributes() {
  formats("let a=-b - !c;", "let a = -b - !c;\n");
  formats("let a=[\n1,2];", "let a = [\n  1,\n  2\n];\n");
  formats("@derive(Encode)struct A{x:int}", "@derive(Encode)\nstruct A {\n  x: int\n}\n");
}

#[test]
fn the_dot_of_if_let() {
  let expected = "if let .Some(x) = a {} else if let .None = b {} else if let Color.Red = c {}\n";
  formats("if let Some(x)=a{}else if let None=b{}else if let Color.Red=c{}", expected);
  formats(expected, expected);
  formats("if let /* a */ Some(x) = a {}\nlet Some = 1;", "if let /* a */ .Some(x) = a {}\nlet Some = 1;\n");
}

#[test]
fn the_dot_after_a_comma() {
  let expected = "let a = match b {\n  (.Some(x), .None) | (_, .Some(x)) => x,\n  (_, .None) => 0\n};\n";
  formats("let a=match b{(.Some(x),.None)|(_,.Some(x))=>x,(_,.None)=>0};", expected);
  formats(expected, expected);
}

#[test]
fn comments_keep_one_empty_line() {
  formats("// a\n\n\n\nfn f()->void{} // b", "// a\n\nfn f() -> void {} // b\n");
}

#[test]
fn an_import_without_names() {
  formats("from \"./a.peak\" import { };let a=1;", "from \"./a.peak\" import {};\nlet a = 1;\n");
}

#[test]
fn block_comments() {
  formats("f(/* a */x/* b */,-1 /* c */ -2);", "f(/* a */ x /* b */, -1 /* c */ - 2);\n");
  formats(
    "struct A{/** One. */x:int,\n/**\n* Two.  \n   *\n*/\ny:int}",
    "struct A {\n  /** One. */\n  x: int,\n  /**\n   * Two.\n   *\n   */\n  y: int\n}\n",
  );
  formats(
    "fn f()->void{\n/* a\n    b */\n\n\nlet a=1;}",
    "fn f() -> void {\n  /* a\n    b */\n\n  let a = 1;\n}\n",
  );
  assert_eq!(format_script("/* a"), Err("This comment has no closing */"));
}

#[test]
fn errors_of_the_lexer() {
  assert_eq!(format_script("\"a"), Err("Unterminated string"));
}
