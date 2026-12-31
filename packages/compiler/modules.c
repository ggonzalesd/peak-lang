#include "internal.h"
#include "lexer.h"
#include "std/std.h"
#include <stdlib.h>
#include <string.h>

// One entry per file, in the order they were found.
typedef struct {
  const char *path, *identity;
  unsigned module;  // Position in the tree, or BUILTIN while loading.
} File;

static File *files;
static size_t file_count, file_capacity;
static Tree tree;
static size_t tree_capacity;
static OpenSource open_source;

size_t count_files(void) {
  return file_count;
}

const char *file_path(size_t file) {
  return files[file].path;
}

static int same(const char *a, const char *b) {
  return !strcmp(a, b);
}

static const char *copy(const char *text) {
  size_t size = strlen(text) + 1;
  return memcpy(allocate(size), text, size);
}

int declares(const Item *item, const char *name) {
  switch (item->kind) {
    case ITEM_TYPE: case ITEM_ALIAS: case ITEM_INTERFACE: return same(item->name.text, name);
    case ITEM_FUNCTION: return !item->function->owner.text && same(item->function->name.text, name);
    case ITEM_STATEMENT: {
      const Statement *node = item->statement;
      if (node->kind != STATEMENT_LET) return 0;
      for (size_t i = 0; i < node->name_count; i++)
        if (same(node->names[i].text, name)) return 1;
      return !node->name_count && same(node->name.text, name);
    }
    default: return 0;
  }
}

const Item *find_export(const Tree *source, unsigned *module, const char **name, int *hidden) {
  *hidden = 0;
  for (;;) {
    const Script *script = source->scripts[*module];
    const Item *next = NULL;
    size_t position = 0;
    for (size_t i = 0; i < script->count && !next; i++) {
      const Item *item = &script->items[i];
      if (item->kind == ITEM_IMPORT) {
        for (size_t j = 0; item->exported && j < item->name_count && !next; j++) {
          if (!same(item->locals[j].text, *name)) continue;
          next = item;
          position = j;
        }
      } else if (declares(item, *name)) {
        if (item->exported) return item;
        *hidden = 1;
      }
    }
    if (!next) return NULL;
    // Imports have no cycles, so a chain of exports always ends.
    *module = next->module;
    *name = next->names[position].text;
    if (*module == BUILTIN) return next;
  }
}

static int ends_with(const char *text, const char *end) {
  size_t length = strlen(text), size = strlen(end);
  return length >= size && same(text + length - size, end);
}

static unsigned load(const char *path, const char *identity, const char *text, size_t length);

// Returns NULL after a read error.
static const char *read_text(FILE *file, size_t *length) {
  char *input = read_source(file, length);
  if (!input) return NULL;
  char *text = memcpy(allocate(*length + 1), input, *length);
  free(input);
  return text;
}

// Stops at a cycle. Returns BUILTIN for a file that is not loaded yet.
static unsigned loaded(const char *identity, Name path) {
  for (size_t i = 0; i < file_count; i++) {
    if (!same(files[i].identity, identity)) continue;
    if (files[i].module == BUILTIN)
      fail_at(path.span, "C309", "Import cycle: '%.150s' already imports this file", path.text);
    return files[i].module;
  }
  return BUILTIN;
}

// Its path has brackets so that it never names a file of the user.
static unsigned load_std(Name path) {
  const char *text = std_source(path.text);
  if (!text) fail_at(path.span, "C310", "Unknown module '%.150s'", path.text);
  char *name = allocate(strlen(path.text) + 3);
  sprintf(name, "<%s>", path.text);
  unsigned module = loaded(name, path);
  if (module != BUILTIN) return module;
  module = load(name, name, text, strlen(text));
  tree.scripts[module]->library = path.text;
  return module;
}

static int open_import(const char *importer, const char *target, Source *source, Name path) {
  Diagnostic *problem = allocate(sizeof *problem);
  if (!open_source) return 0;
  if (open_source(importer, target, source, problem)) return 1;
  if (problem->code && *problem->path) fail_with(problem);
  if (problem->code) fail_at(path.span, problem->code, "%s", problem->message);
  return 0;
}

static unsigned load_import(const char *importer, Name path) {
  const char *text = path.text;
  if (!*text || path.span.length > 1024 || strpbrk(text, "\\{}")) fail_at(path.span, "C103", "Invalid module path");
  if (same(text, "std/console") || same(text, "std/io")) return BUILTIN;
  if (!strncmp(text, "std/", 4)) return load_std(path);
  int package = strncmp(text, "./", 2) && strncmp(text, "../", 3) && (*text != '@' || !strchr(text, '/'));
  // Without an extension the path is a folder.
  int folder = !package && !ends_with(text, ".peak");
  char *target = allocate(strlen(text) + sizeof "/index.peak");
  strcpy(target, text);
  if (folder) strcat(target, ends_with(text, "/") ? "index.peak" : "/index.peak");
  Source *source = allocate(sizeof *source);
  if (!open_import(importer, target, source, path)) {
    if (package) fail_at(path.span, "C310", "Unknown module '%.150s'. The path of a file starts with ./ or ../", text);
    if (folder && !ends_with(text, "/")) {
      sprintf(target, "%s.peak", text);
      if (open_import(importer, target, source, path)) {
        fclose(source->file);
        fail_at(path.span, "C307", "Write the extension of the file: \"%.150s.peak\"", text);
      }
      sprintf(target, "%s/index.peak", text);
    }
    fail_at(path.span, "C307", "Cannot open '%.150s'", target);
  }
  size_t length;
  const char *input = read_text(source->file, &length);
  fclose(source->file);
  if (!input) fail_at(path.span, "C307", "Cannot read '%.150s'", target);
  unsigned module = loaded(source->identity, path);
  return module != BUILTIN ? module : load(source->path, source->identity, input, length);
}

// Dependencies come first because their code runs first, and because the
// parser needs the names of imported structs.
static unsigned load(const char *path, const char *identity, const char *text, size_t length) {
  size_t index = file_count;
  File file = { copy(path), copy(identity), BUILTIN };
  APPEND(files, file_count, file_capacity, file);
  size_t count, struct_count = 0, struct_capacity = 0;
  Item *imports = scan_imports(text, length, index, &count);
  const char **structs = NULL;
  for (size_t i = 0; i < count; i++) {
    Item *item = &imports[i];
    item->module = load_import(path, item->name);
    for (size_t j = 0; j < item->name_count && item->module != BUILTIN; j++) {
      unsigned module = item->module;
      const char *name = item->names[j].text;
      int hidden;
      const Item *found = find_export(&tree, &module, &name, &hidden);
      if (found && ((found->kind == ITEM_TYPE && found->record) || found->kind == ITEM_ALIAS))
        APPEND(structs, struct_count, struct_capacity, item->locals[j].text);
    }
  }
  Script *script = parse(text, length, index, structs, struct_count);
  for (size_t i = 0; i < script->count; i++) {
    Item *item = &script->items[i];
    for (size_t j = 0; item->kind == ITEM_IMPORT && j < count; j++)
      if (same(imports[j].name.text, item->name.text)) item->module = imports[j].module;
  }
  APPEND(tree.scripts, tree.count, tree_capacity, script);
  return files[index].module = tree.count - 1;
}

static void drop_tests(Script *script) {
  size_t count = 0;
  for (size_t i = 0; i < script->count; i++) {
    const Item *item = &script->items[i];
    if (item->kind != ITEM_STATEMENT || item->statement->kind != STATEMENT_TEST) script->items[count++] = *item;
  }
  script->count = count;
}

const Tree *load_modules(const Source *root, OpenSource open) {
  files = NULL;
  file_count = file_capacity = tree_capacity = 0;
  tree = (Tree){0};
  open_source = open;
  size_t length;
  const char *text = read_text(root->file, &length);
  if (!text) fail("C900", "Read error");
  unsigned main = load(root->path, root->identity, text, length);
  tree.prelude = load_std((Name){ .text = "std/prelude" });
  // Only the root file can keep its tests.
  for (size_t i = 0; i < tree.count; i++)
    if (i != main || !root->tests) drop_tests(tree.scripts[i]);
  return &tree;
}
