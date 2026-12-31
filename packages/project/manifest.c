#include "manifest.h"
#include "compiler/lexer.h"
#include <ctype.h>
#include <errno.h>
#include <stdarg.h>
#include <stdlib.h>
#include <string.h>

typedef union Block {
  union Block *next;
  max_align_t align;
} Block;

static Block *blocks;

void *keep(size_t size) {
  Block *block = calloc(1, sizeof *block + size);
  if (!block) {
    fprintf(stderr, "Out of memory\n");
    exit(1);
  }
  block->next = blocks;
  blocks = block;
  return block + 1;
}

char *print(const char *format, ...) {
  va_list args, again;
  va_start(args, format);
  va_copy(again, args);
  int size = vsnprintf(NULL, 0, format, args);
  va_end(args);
  char *text = keep((size_t)(size < 0 ? 0 : size) + 1);
  if (size > 0) vsnprintf(text, (size_t)size + 1, format, again);
  va_end(again);
  return text;
}

int reject(Diagnostic *error, const char *path, Span span, const char *code, const char *format, ...) {
  va_list args;
  va_start(args, format);
  *error = (Diagnostic){ .code = code, .span = span };
  snprintf(error->path, sizeof error->path, "%s", path);
  vsnprintf(error->message, sizeof error->message, format, args);
  va_end(args);
  return 0;
}

// The part of TOML that a manifest needs: tables, texts and lists of texts.
typedef struct {
  const char *path, *text;
  size_t length;
  Span at;
  Diagnostic *error;
} Reader;

static int peek(const Reader *reader) {
  return reader->at.offset < reader->length ? (unsigned char)reader->text[reader->at.offset] : EOF;
}

static void next(Reader *reader) {
  if (reader->text[reader->at.offset++] == '\n') {
    reader->at.line++;
    reader->at.column = 1;
  } else {
    reader->at.column++;
  }
}

static int wrong(Reader *reader, Span span, const char *message) {
  if (!span.length) span.length = 1;
  return reject(reader->error, reader->path, span, "C335", "%s", message);
}

static void skip_spaces(Reader *reader) {
  while (peek(reader) == ' ' || peek(reader) == '\t') next(reader);
  if (peek(reader) == '#')
    while (peek(reader) != EOF && (peek(reader) == '\t' || !iscntrl(peek(reader)))) next(reader);
  size_t after = reader->at.offset + 1;
  if (peek(reader) == '\r' && after < reader->length && reader->text[after] == '\n') next(reader);
}

static void skip_lines(Reader *reader) {
  for (skip_spaces(reader); peek(reader) == '\n'; skip_spaces(reader)) next(reader);
}

static int end_line(Reader *reader) {
  skip_spaces(reader);
  return peek(reader) == EOF || peek(reader) == '\n' ? 1 : wrong(reader, reader->at, "Expected the end of the line");
}

static int read_text(Reader *reader, Word *word) {
  int quote = peek(reader);
  word->span = reader->at;
  if (quote != '"' && quote != '\'') return wrong(reader, reader->at, "Expected a text between quotes");
  next(reader);
  char *text = keep(reader->length - reader->at.offset + 1);
  size_t count = 0;
  while (peek(reader) != quote) {
    int c = peek(reader);
    if (c == '\\' && quote == '"') {
      Span escape = reader->at;
      next(reader);
      c = peek(reader);
      if (c != '"' && c != '\\') return wrong(reader, escape, "Only \\\" and \\\\ are valid here");
    } else if (c == EOF || iscntrl(c)) {
      word->span.length = reader->at.offset - word->span.offset;
      return wrong(reader, word->span, "This text has no closing quote");
    }
    text[count++] = c;
    next(reader);
  }
  next(reader);
  word->text = text;
  word->span.length = reader->at.offset - word->span.offset;
  return 1;
}

static int read_name(Reader *reader, Word *word) {
  if (peek(reader) == '"' || peek(reader) == '\'') return read_text(reader, word);
  word->span = reader->at;
  while (peek(reader) != EOF && (isalnum(peek(reader)) || peek(reader) == '-' || peek(reader) == '_')) next(reader);
  size_t length = reader->at.offset - word->span.offset;
  if (!length) return wrong(reader, reader->at, "Expected a name");
  word->span.length = length;
  word->text = print("%.*s", (int)length, reader->text + word->span.offset);
  return 1;
}

static int add_value(Reader *reader, Entry *entry, size_t *capacity) {
  if (entry->count == *capacity) {
    *capacity = *capacity ? *capacity * 2 : 4;
    Word *values = keep(*capacity * sizeof *values);
    if (entry->count) memcpy(values, entry->values, entry->count * sizeof *values);
    entry->values = values;
  }
  return read_text(reader, &entry->values[entry->count++]);
}

static int same(const char *a, const char *b) {
  return !strcmp(a, b);
}

static int starts_with(const char *text, const char *start) {
  return !strncmp(text, start, strlen(start));
}

static int is_word(const char *text, size_t length) {
  if (!length || !islower((unsigned char)*text)) return 0;
  for (size_t i = 0; i < length; i++)
    if (!islower((unsigned char)text[i]) && !isdigit((unsigned char)text[i]) && text[i] != '-' && text[i] != '_') return 0;
  return 1;
}

int is_package_name(const char *text) {
  if (starts_with(text, "extra/")) text += 6;
  return is_word(text, strlen(text)) && !same(text, "std") && !same(text, "extra");
}

// Three numbers, and maybe a suffix as in 1.0.0-beta.1
int is_version(const char *text) {
  for (int part = 0; part < 3; part++) {
    size_t digits = strspn(text, "0123456789");
    if (!digits || (digits > 1 && *text == '0')) return 0;
    text += digits;
    if (part < 2 && *text++ != '.') return 0;
  }
  if (!*text) return 1;
  if (*text++ != '-' || !*text) return 0;
  for (; *text; text++)
    if (!isalnum((unsigned char)*text) && *text != '-' && *text != '.') return 0;
  return 1;
}

int is_github(const char *text, int versioned) {
  for (int part = 0; part < 2; part++) {
    // A name such as .. would leave the folder of the cache.
    if (!isalnum((unsigned char)*text) && *text != '_') return 0;
    while (isalnum((unsigned char)*text) || (*text && strchr("-_.", *text))) text++;
    if (!part && *text++ != '/') return 0;
  }
  return versioned ? *text == '@' && is_version(text + 1) : !*text;
}

static int has_parent(const char *path) {
  for (const char *part = path; part; part = strchr(part, '/')) {
    part += *part == '/';
    size_t length = strcspn(part, "/");
    if (length == 2 && !strncmp(part, "..", 2)) return 1;
  }
  return 0;
}

const char *source_problem(const char *text, int catalog) {
  if (starts_with(text, "github:"))
    return is_github(text + 7, 1) ? NULL : "Expected a version, as in \"github:ana/router@3.4.0\"";
  if (starts_with(text, "path:"))
    return text[5] && text[5] != '/' ? NULL : "Expected a relative folder, as in \"path:../shared\"";
  if (catalog) return "Expected \"github:user/name@version\" or \"path:folder\"";
  if (starts_with(text, "workspace:"))
    return !text[10] || is_package_name(text + 10) ? NULL : "Expected the name of a member, as in \"workspace:users\"";
  if (starts_with(text, "catalog:"))
    return !text[8] || is_word(text + 8, strlen(text + 8)) ? NULL : "Expected the name of a catalog, as in \"catalog:old\"";
  return "Expected \"workspace:\", \"catalog:\", \"github:user/name@version\" or \"path:folder\"";
}

static const char *member_problem(const char *text) {
  if (!*text || *text == '/' || has_parent(text)) return "A member is a folder inside the workspace";
  const char *star = strchr(text, '*');
  return star && (star[1] || (star > text && star[-1] != '/')) ? "The * takes the place of the whole last folder, as in \"packages/*\"" : NULL;
}

// Checks the meaning of an entry, so that a wrong name is never ignored.
static int check_entry(Reader *reader, Manifest *manifest, const Entry *entry, int list) {
  const char *table = entry->table, *key = entry->key.text;
  int catalog = same(table, "catalog") || starts_with(table, "catalogs."), members = 0;
  if (!*table) return wrong(reader, entry->key.span, "Write this below a table such as [package]");
  if (same(table, "package")) {
    const char *known[] = { "name", "version", "description", "license", "repository" };
    int found = 0;
    for (size_t i = 0; i < sizeof known / sizeof *known; i++) found |= same(key, known[i]);
    if (!found) return wrong(reader, entry->key.span, "[package] has name, version, description, license and repository");
  } else if (same(table, "workspace")) {
    members = 1;
    if (!same(key, "members")) return wrong(reader, entry->key.span, "[workspace] only has members");
  } else if (same(table, "aliases")) {
    if (*key != '@' || strpbrk(key, "/\\{}")) return wrong(reader, entry->key.span, "An alias starts with @ and has no /");
  } else if (!is_package_name(key)) {
    return wrong(reader, entry->key.span, "The name of a package has lowercase letters, digits, - and _");
  }
  if (list != members) {
    Span span = entry->count && !list ? entry->values[0].span : entry->key.span;
    return wrong(reader, span, list ? "Expected one text and not a list" : "Expected a list, as in [\"packages/*\"]");
  }
  for (size_t i = 0; i < entry->count; i++) {
    const Word *value = &entry->values[i];
    const char *problem = NULL;
    if (members) problem = member_problem(value->text);
    else if (same(table, "aliases"))
      problem = (starts_with(value->text, "./") && !has_parent(value->text)) ? NULL : "Expected a path of this package, as in \"./src\"";
    else if (catalog || same(table, "dependencies")) problem = source_problem(value->text, catalog);
    else if (same(key, "version") && !is_version(value->text)) problem = "Expected three numbers, as in \"1.0.0\"";
    else if (same(key, "name")) {
      if (is_package_name(value->text)) manifest->name = value->text;
      else problem = "The name of a package has lowercase letters, digits, - and _";
    }
    if (problem) return wrong(reader, value->span, problem);
  }
  return 1;
}

static int read_header(Reader *reader, Manifest *manifest, const char **table) {
  Span start = reader->at;
  next(reader);
  skip_spaces(reader);
  Word name, part;
  if (!read_name(reader, &name)) return 0;
  skip_spaces(reader);
  if (peek(reader) == '.') {
    next(reader);
    skip_spaces(reader);
    if (!read_name(reader, &part)) return 0;
    if (same(name.text, "catalogs") && !is_word(part.text, strlen(part.text)))
      return wrong(reader, part.span, "The name of a catalog has lowercase letters, digits, - and _");
    name.text = print("%s.%s", name.text, part.text);
    skip_spaces(reader);
  }
  if (peek(reader) != ']') return wrong(reader, reader->at, "Expected ']'");
  next(reader);
  start.length = reader->at.offset - start.offset;
  if (!end_line(reader)) return 0;
  const char *known[] = { "package", "workspace", "catalog", "dependencies", "aliases" };
  int found = starts_with(name.text, "catalogs.");
  for (size_t i = 0; i < sizeof known / sizeof *known; i++) found |= same(name.text, known[i]);
  if (!found) return wrong(reader, start, "The tables are package, workspace, catalog, catalogs.<name>, dependencies and aliases");
  // An entry without a key marks the table.
  if (find_entry(manifest, name.text, "")) return wrong(reader, start, "This table is repeated");
  manifest->workspace |= same(name.text, "workspace");
  *table = name.text;
  manifest->entries[manifest->count++] = (Entry){ .table = name.text, .key = { "", start } };
  return 1;
}

static int read_entry(Reader *reader, Manifest *manifest, const char *table) {
  Entry entry = { .table = table };
  size_t capacity = 0;
  if (!read_name(reader, &entry.key)) return 0;
  skip_spaces(reader);
  if (peek(reader) != '=') return wrong(reader, reader->at, "Expected '='");
  next(reader);
  skip_spaces(reader);
  int list = peek(reader) == '[';
  if (list) {
    next(reader);
    for (skip_lines(reader); peek(reader) != ']'; skip_lines(reader)) {
      if (!add_value(reader, &entry, &capacity)) return 0;
      skip_lines(reader);
      if (peek(reader) == ',') next(reader);
      else if (peek(reader) != ']') return wrong(reader, reader->at, "Expected ',' or ']'");
    }
    next(reader);
  } else if (!add_value(reader, &entry, &capacity)) {
    return 0;
  }
  if (!end_line(reader)) return 0;
  if (!*entry.key.text || find_entry(manifest, table, entry.key.text))
    return wrong(reader, entry.key.span, *entry.key.text ? "This name is repeated" : "Expected a name");
  if (!check_entry(reader, manifest, &entry, list)) return 0;
  manifest->entries[manifest->count++] = entry;
  return 1;
}

const Entry *find_entry(const Manifest *manifest, const char *table, const char *key) {
  for (size_t i = 0; i < manifest->count; i++)
    if (same(manifest->entries[i].table, table) && same(manifest->entries[i].key.text, key)) return &manifest->entries[i];
  return NULL;
}

static Manifest *read_all(Reader *reader, const char *folder) {
  Manifest *manifest = keep(sizeof *manifest);
  size_t lines = 2;
  for (size_t i = 0; i < reader->length; i++) lines += reader->text[i] == '\n';
  *manifest = (Manifest){ .path = print("%s", reader->path), .folder = print("%s", folder) };
  manifest->entries = keep(lines * sizeof *manifest->entries);
  const char *table = "";
  for (skip_lines(reader); peek(reader) != EOF; skip_lines(reader))
    if (!(peek(reader) == '[' ? read_header(reader, manifest, &table) : read_entry(reader, manifest, table))) return NULL;
  const Entry *package = find_entry(manifest, "package", "");
  if (package && !manifest->name) {
    wrong(reader, package->key.span, "[package] needs a name");
    return NULL;
  }
  const Entry *workspace = find_entry(manifest, "workspace", "");
  if (workspace && !find_entry(manifest, "workspace", "members")) {
    wrong(reader, workspace->key.span, "[workspace] needs members, as in members = [\"packages/*\"]");
    return NULL;
  }
  return manifest;
}

Manifest *read_manifest(const char *folder, const char *path, Diagnostic *error) {
  FILE *file = fopen(path, "rb");
  size_t length = 0;
  char *text = file ? read_source(file, &length) : NULL;
  if (file) fclose(file);
  if (!text) {
    reject(error, path, (Span){0}, "C335", "Cannot read this file");
    return NULL;
  }
  Reader reader = { .path = path, .text = text, .length = length, .at = { .line = 1, .column = 1 }, .error = error };
  Manifest *manifest = read_all(&reader, folder);
  free(text);
  return manifest;
}

static int is_hash(const char *text, size_t length) {
  return strlen(text) == length && strspn(text, "0123456789abcdef") == length;
}

static int read_locked(Reader *reader, Lock *lock, size_t capacity) {
  Word source, key, value;
  Span start = reader->at;
  if (peek(reader) != '[') return wrong(reader, reader->at, "Expected a package between brackets");
  next(reader);
  if (!read_text(reader, &source)) return 0;
  if (peek(reader) != ']') return wrong(reader, reader->at, "Expected ']'");
  next(reader);
  if (!end_line(reader)) return 0;
  if (!starts_with(source.text, "github:") || source_problem(source.text, 1))
    return wrong(reader, source.span, "Expected \"github:user/name@version\"");
  Locked locked = { .source = source.text };
  for (skip_lines(reader); peek(reader) != EOF && peek(reader) != '['; skip_lines(reader)) {
    if (!read_name(reader, &key)) return 0;
    skip_spaces(reader);
    if (peek(reader) != '=') return wrong(reader, reader->at, "Expected '='");
    next(reader);
    skip_spaces(reader);
    if (!read_text(reader, &value) || !end_line(reader)) return 0;
    const char **field = same(key.text, "commit") ? &locked.commit : same(key.text, "sha256") ? &locked.sha : NULL;
    if (!field || *field) return wrong(reader, key.span, "A package has one commit and one sha256");
    if (!is_hash(value.text, 64) && (field == &locked.sha || !is_hash(value.text, 40)))
      return wrong(reader, value.span, "This is not a hash");
    *field = value.text;
  }
  if (!locked.commit || !locked.sha) return wrong(reader, start, "A package has one commit and one sha256");
  for (size_t i = 0; i < lock->count; i++)
    if (same(lock->items[i].source, locked.source)) return wrong(reader, source.span, "This package is repeated");
  if (lock->count < capacity) lock->items[lock->count++] = locked;
  return 1;
}

int read_lock(const char *path, Lock *lock, Diagnostic *error) {
  *lock = (Lock){0};
  FILE *file = fopen(path, "rb");
  if (!file && errno == ENOENT) return 1;
  size_t length = 0;
  char *text = file ? read_source(file, &length) : NULL;
  if (file) fclose(file);
  if (!text) return reject(error, path, (Span){0}, "C335", "Cannot read this file");
  Reader reader = { .path = path, .text = text, .length = length, .at = { .line = 1, .column = 1 }, .error = error };
  size_t capacity = 1;
  for (size_t i = 0; i < length; i++) capacity += text[i] == '[';
  lock->items = keep(capacity * sizeof *lock->items);
  int ok = 1;
  for (skip_lines(&reader); ok && peek(&reader) != EOF; skip_lines(&reader)) ok = read_locked(&reader, lock, capacity);
  free(text);
  return ok;
}

const Locked *find_locked(const Lock *lock, const char *source) {
  for (size_t i = 0; i < lock->count; i++)
    if (same(lock->items[i].source, source)) return &lock->items[i];
  return NULL;
}
