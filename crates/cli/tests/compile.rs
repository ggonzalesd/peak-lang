//! What an editor and the machine receive from a compiled text.

use peak_bytecode::program::Program;
use peak_bytecode::verify::Verified;
use peak_cli::compile::{Failure, accept, compile};
use peak_source::{NoFiles, Source};

fn compile_text(text: &str) -> Result<Verified, Failure> {
  let source = Source {
    path: "editor.peak".into(),
    identity: "editor.peak".into(),
    text: text.into(),
    tests: false,
    open_end: false,
  };
  compile(source, &mut NoFiles)
}

#[test]
fn errors_have_their_exact_span() {
  // Code, line, column, offset and length.
  let cases = [
    ("let x = 1;\r\nlet total = price * 3;", ("C001", 2, 13, 24, 5)),
    ("let x = 1", ("C100", 1, 10, 9, 0)),
    ("let x = 9223372036854775808;", ("C003", 1, 9, 8, 19)),
    ("let x = \"a\" + 2;", ("C204", 1, 13, 12, 1)),
  ];
  for (text, expected) in cases {
    let Err(Failure::Source(errors)) = compile_text(text) else { panic!("no error: {text}") };
    let [error] = errors.as_slice() else { panic!("several errors: {errors:?}") };
    let span = error.span;
    assert_eq!((error.code, span.line, span.column, span.offset, span.length), expected, "{text}");
    assert_eq!(error.path, "editor.peak");
  }
}

fn local_records(program: &Verified) -> usize {
  (0..program.program().code.len()).filter(|&offset| program.is_local_site(offset)).count()
}

/// A struct that does not leave its block needs no memory in the heap. The
/// plan is the same after saving and loading.
#[test]
fn structs_that_stay_are_local() {
  let cases = [
    ("let a = P { x: 1 }; let x = a.x;", 1),
    ("let a = P { x: 1 }; let b = move a; let x = b.x;", 1),
    ("let a = P { x: 1 }; if false { let b = a; } let x = a.x;", 0),
    ("let a = P { x: 1 }; let b = move a; let c = Some(b);", 0),
    ("fn make() -> P { let a = P { x: 3 }; return move a; } let p = make(); let n = p.x;", 0),
    (
      "impl P { fn get(this) -> int { return this.x; } } let p = P { x: 1 }; let get = p.get; let x = get();",
      0,
    ),
    ("let a = P { x: 1 }; let box = struct { value: a }; let n = box.value.x;", 0),
    ("let a = P { x: 1 }; a.x = 3; let n = a.x;", 0),
    ("for i in 0..5000 { let p = P { x: i }; let n = p.x; continue; }", 1),
  ];
  for (text, expected) in cases {
    let program = compile_text(&format!("struct P {{ x: int }} {text}")).expect(text);
    let loaded = accept(Program::load(&program.program().save()).expect(text)).expect(text);
    assert_eq!((local_records(&program), local_records(&loaded)), (expected, expected), "{text}");
  }
}
