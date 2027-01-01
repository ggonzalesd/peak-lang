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
  formats("type A=readonly fn(int)->(readonly fn())[];", "type A = readonly fn(int) -> (readonly fn())[];\n");
  formats("let a=A{... b,c:1};", "let a = A {\n  ...b,\n  c: 1\n};\n");
}

#[test]
fn an_operator_after_a_value_with_braces() {
  formats("record A{}let a=A{}==A{}&&b;", "record A {}\nlet a = A {} == A {} && b;\n");
  formats("let a=A{b:1}!=c;", "let a = A {\n  b: 1\n} != c;\n");
}

#[test]
fn prefixes_lists_and_attributes() {
  formats("let a=-b - !c;", "let a = -b - !c;\n");
  formats("let a=[\n1,2];", "let a = [\n  1,\n  2\n];\n");
  formats("@derive(Encode)struct A{x:int}", "@derive(Encode)\nstruct A {\n  x: int\n}\n");
  let expected = "@db.table(f(1), b: 2)\n@old\n@derive(Encode)\nexport struct A {\n  @id @col(1) readonly x: int,\n  @x y: int\n}\n";
  formats(
    "@db.table(f(1),b:2)@old @derive(Encode)export struct A{@id @col(1)readonly x:int,@x y:int}",
    expected,
  );
  formats(expected, expected);
  formats("default impl From<A> for B{}", "default impl From<A> for B {}\n");
  let expected = "derive for A {\n  fn field(@id: int, x: int) -> int {\n    return id;\n  }\n}\n";
  formats("derive for A{fn field(@id:int,x:int)->int{return id;}}", expected);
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
  formats(
    "import   \"./a.peak\";export import\"./b.peak\" ;",
    "import \"./a.peak\";\nexport import \"./b.peak\";\n",
  );
  formats(
    "import \"./a.peak\"as a;let b=c<a.B<int>>(1);let d=a.B{x:1};",
    "import \"./a.peak\" as a;\nlet b = c<a.B<int>>(1);\nlet d = a.B {\n  x: 1\n};\n",
  );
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

#[test]
fn chains_of_calls() {
  let expected = "let a = b.c()\n  .d(1).e()\n  .f(x => {\n    return x\n      .g();\n  })\n  .h([\n    1\n  ]);\nlet i = 1;\n";
  formats("let a=b.c()\n.d(1).\ne()\n\n.f(x=>{return x\n.g();})\n.h([\n1]);let i=1;", expected);
  formats(expected, expected);
  // The block of a statement is not part of the chain of its header.
  let blocks = "for a in b\n  .c() {\n  d;\n}\ne\n  // Why.\n  .f()? catch {\n  g;\n};\n";
  formats(blocks, blocks);
  let places = "f(a\n  .b(), c, [d\n  .e()], A {\n  x: y\n    .z(),\n  w: 1\n});\n";
  formats(places, places);
  let arms = "match a {\n  .B => c\n    .d(),\n  .E => 1\n}\n";
  formats(arms, arms);
}

#[test]
fn functions_as_type_arguments() {
  formats("let a=m.get<fn(int)->int>()!;let b=!a(1);", "let a = m.get<fn(int) -> int>()!;\nlet b = !a(1);\n");
  formats("fn f(a:Box<fn()->int!E>)->int!E {}", "fn f(a: Box<fn() -> int ! E>) -> int ! E {}\n");
}

#[test]
fn macros() {
  let expected = "let a = #json { b: -1, c: [1, { d }, []], [e]: {}, \"f\": g(h { x: 1 }) };\n";
  let expected = expected.replace("h { x: 1 }", "h {\n  x: 1\n}");
  let broken = "let a = #json {\n  b: { c: 1 },\n  d: [\n    { e },\n    null\n  ]\n};\n";
  formats(broken, broken);
  formats("let a=#json{\nb:{c:1},d:[\n{e},null]};", broken);
  formats(
    "let a=#json[1]==#j (1+2)||#j -1!=#a.b null;",
    "let a = #json [1] == #j (1 + 2) || #j -1 != #a.b null;\n",
  );
  formats("f(#json{a:1},2);#json{a}.b();", "f(#json { a: 1 }, 2);\n#json { a }.b();\n");
  formats(
    "macro a:data{fn b()->int{return 1;}}",
    "macro a: data {\n  fn b() -> int {\n    return 1;\n  }\n}\n",
  );
  formats(
    "let a=#json{b:-1,c:[1,{d},[]],[e]:{},\"f\":g(h{x:1})};",
    &expected.replace("\n  x: 1\n}", "\n    x: 1\n  }"),
  );
}

#[test]
fn fields_of_a_value() {
  formats("let{a,b:{c}}=d;let e=1;", "let { a, b: { c } } = d;\nlet e = 1;\n");
  formats("let{\na,\nb}:T=d;", "let { a, b }: T = d;\n");
  formats("for(i,{a}).await? in b{c();}", "for (i, { a }).await? in b {\n  c();\n}\n");
  formats("for{a}in b{c();}", "for { a } in b {\n  c();\n}\n");
  formats("fn f({a}:P,b:int)->int{a}", "fn f({ a }: P, b: int) -> int {\n  a\n}\n");
  formats("let g=({a},(b,c))=>{a};", "let g = ({ a }, (b, c)) => {\n  a\n};\n");
  formats("f({a();b},c);", "f({\n  a();\n  b\n}, c);\n");
}
