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
fn prefixes_lists_and_attributes() {
  formats("let a=-b - !c;", "let a = -b - !c;\n");
  formats("let a=[\n1,2];", "let a = [\n  1,\n  2\n];\n");
  formats("@derive(Encode)struct A{x:int}", "@derive(Encode)\nstruct A {\n  x: int\n}\n");
}

#[test]
fn comments_keep_one_empty_line() {
  formats("// a\n\n\n\nfn f()->void{} // b", "// a\n\nfn f() -> void {} // b\n");
}

#[test]
fn errors_of_the_lexer() {
  assert_eq!(format_script("\"a"), Err("Unterminated string"));
}
