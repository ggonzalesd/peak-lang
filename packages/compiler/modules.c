#include "internal.h"
#include "lexer.h"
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
    case ITEM_TYPE: case ITEM_ALIAS: return same(item->name.text, name);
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

static unsigned load(const Source *source);

static unsigned load_import(const char *importer, Name path) {
  const char *text = path.text;
  if (!*text || path.span.length > 1024 || strpbrk(text, "\\{}")) fail_at(path.span, "C103", "Invalid module path");
  if (same(text, "std/console") || same(text, "std/io")) return BUILTIN;
  if (!strncmp(text, "std/", 4)) fail_at(path.span, "C310", "Unknown module '%.150s'", text);
  if (strncmp(text, "./", 2) && strncmp(text, "../", 3))
    fail_at(path.span, "C310", "Unknown module '%.150s'. The path of a file starts with ./ or ../", text);
  // Without an extension the path is a folder.
  int folder = !ends_with(text, ".cau");
  char *target = allocate(strlen(text) + sizeof "/index.cau");
  strcpy(target, text);
  if (folder) strcat(target, ends_with(text, "/") ? "index.cau" : "/index.cau");
  Source *source = allocate(sizeof *source);
  if (!open_source || !open_source(importer, target, source)) {
    if (folder && open_source && !ends_with(text, "/")) {
      sprintf(target, "%s.cau", text);
      if (open_source(importer, target, source)) {
        fclose(source->file);
        fail_at(path.span, "C307", "Write the extension of the file: \"%.150s.cau\"", text);
      }
      sprintf(target, "%s/index.cau", text);
    }
    fail_at(path.span, "C307", "Cannot open '%.150s'", target);
  }
  for (size_t i = 0; i < file_count; i++) {
    if (!same(files[i].identity, source->identity)) continue;
    fclose(source->file);
    if (files[i].module == BUILTIN)
      fail_at(path.span, "C309", "Import cycle: '%.150s' already imports this file", text);
    return files[i].module;
  }
  unsigned module = load(source);
  fclose(source->file);
  return module;
}

// Dependencies come first because their code runs first, and because the
// parser needs the names of imported structs.
static unsigned load(const Source *source) {
  size_t index = file_count;
  File file = { copy(source->path), copy(source->identity), BUILTIN };
  APPEND(files, file_count, file_capacity, file);
  size_t length;
  char *input = read_source(source->file, &length);
  if (!input) {
    Span start = { .file = index };
    fail_at(start, "C900", "Read error");
  }
  char *text = memcpy(allocate(length + 1), input, length);
  free(input);

  size_t count, struct_count = 0, struct_capacity = 0;
  Item *imports = scan_imports(text, length, index, &count);
  const char **structs = NULL;
  for (size_t i = 0; i < count; i++) {
    Item *item = &imports[i];
    item->module = load_import(source->path, item->name);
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

const Tree *load_modules(const Source *root, OpenSource open) {
  files = NULL;
  file_count = file_capacity = tree_capacity = 0;
  tree = (Tree){0};
  open_source = open;
  load(root);
  return &tree;
}
