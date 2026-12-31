use super::{Doc, TagKind, documented};

fn only(text: &str) -> Doc {
  let found = documented(text);
  assert_eq!(found.len(), 1, "{text}");
  found[0].doc()
}

#[test]
fn names_and_owners() {
  let text = "
    /** A */ @derive(Equal, Hash) export struct Point {
      /** B */ private readonly x: int, /** C */ type: int
    }
    impl Display for User { /** D */ static fn to_string(this) -> string { return /* no */ \"\"; } }
    /** E */ fn User.greet() -> void {}
    /* no */ let a = 1;
    /** F */ // Not this one.
    export const b = 2;
    /** G */ /** H */ type Id = int;
    /**/ let c = 1; /*** no */ let d = 1; /** I */ 5;";
  let found: Vec<_> = documented(text)
    .iter()
    .map(|found| {
      let start = found.name.offset as usize;
      (found.doc().text, &text[start..start + found.name.length as usize], found.owner)
    })
    .collect();
  let expected = [
    ("A", "Point", ""),
    ("B", "x", "Point"),
    ("C", "type", "Point"),
    ("D", "to_string", "User"),
    ("E", "greet", "User"),
    ("F", "b", ""),
    ("H", "Id", ""),
  ];
  assert_eq!(found, expected.map(|(doc, name, owner)| (doc.to_owned(), name, owner)));
}

#[test]
fn tags() {
  let text = "let a = 1;
  /**
   * Finds a user, as {@link other} and {@link https://a.b its page}.
   *
   *   - One
   *
   * @param id - The number.
   *   It is positive.
   * @param {string} name The name
   * @typeParam T - A type.
   * @returns The user, or None.
   * @deprecated Use `find`.
   * @example
   * @derive(Equal)
   * let a = f();
   * @author Ana
   */
  fn f() -> void {}";
  let doc = only(text);
  assert_eq!(doc.text, "Finds a user, as `other` and [its page](https://a.b).\n\n  - One");
  let tags: Vec<_> = doc.tags.iter().map(|tag| (tag.kind, &*tag.name, &*tag.text)).collect();
  let expected = [
    (TagKind::Parameter, "id", "The number.\n  It is positive."),
    (TagKind::Parameter, "name", "The name"),
    (TagKind::TypeParameter, "T", "A type."),
    (TagKind::Returns, "", "The user, or None."),
    (TagKind::Deprecated, "", "Use `find`."),
    (TagKind::Example, "", "@derive(Equal)\nlet a = f();"),
    (TagKind::Other, "author", "Ana"),
  ];
  assert_eq!(tags, expected);
  let span = doc.tags[1].span;
  assert_eq!((span.line, span.column, span.length), (9, 22, 4));
  assert_eq!(&text[span.offset as usize..][..4], "name");
  assert_eq!(doc.parameter("id"), Some("The number.\n  It is positive."));
}

#[test]
fn short_and_strange() {
  let doc = only("  /** @deprecated */ fn f() {}");
  assert_eq!((doc.text.as_str(), doc.tags[0].span.column), ("", 7));
  assert_eq!(only("/** a@b.c\r\n * é\r\n */ fn f() {}").text, "a@b.c\né");
  assert_eq!(only("/** @param */ fn f() {}").tags[0].name, "");
  assert_eq!(only("/** {@link x */ fn f() {}").text, "{@link x");
  assert_eq!(only("/**\n * ```\n * @param x\n * ```\n */ fn f() {}").tags.len(), 0);
  assert!(documented("/** a").is_empty());
}
