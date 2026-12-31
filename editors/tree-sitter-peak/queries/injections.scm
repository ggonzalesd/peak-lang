; The tags of the documentation, such as `@param`, if the editor has the grammar of JSDoc.
((comment) @injection.content
  (#match? @injection.content "^/[*][*][^*/]")
  (#set! injection.language "jsdoc"))
