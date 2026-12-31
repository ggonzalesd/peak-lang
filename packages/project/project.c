#define _XOPEN_SOURCE 700
#include "project.h"
#include "store.h"
#include "workspace.h"
#include <ctype.h>
#include <dirent.h>
#include <errno.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

typedef struct Loaded {
  struct Loaded *next;
  Manifest *manifest;
} Loaded;

typedef struct Isolated {
  struct Isolated *next;
  const char *folder;
} Isolated;

static Loaded *manifests;
static Isolated *isolated;

// The project of the program, which has the cauce.lock.
static const char *program_folder;
static const char *locked_folder;  // NULL until something needs it.
static Lock lock;

static int same(const char *a, const char *b) {
  return !strcmp(a, b);
}

static int starts_with(const char *text, const char *start) {
  return !strncmp(text, start, strlen(start));
}

// The path from the current folder, which is what the errors show.
const char *shown(const char *path) {
  const char *here = real_path(".");
  size_t common = 0;
  for (size_t i = 0; here; i++) {
    if ((!here[i] || here[i] == '/') && (!path[i] || path[i] == '/')) common = i;
    if (!here[i] || here[i] != path[i]) break;
  }
  if (!common) return path;
  const char *result = path + common + (path[common] == '/');
  // One step up for each folder that is only in the current one.
  for (const char *c = here + common; *c; c++)
    if (*c == '/') result = print("../%s", result);
  return result;
}

// The nearest folder with a cauce.toml.
const char *package_folder(const char *folder) {
  while (folder && !exists(folder, "cauce.toml")) folder = parent(folder);
  return folder;
}

Manifest *load_manifest(const char *folder, Diagnostic *error) {
  for (const Loaded *item = manifests; item; item = item->next)
    if (same(item->manifest->folder, folder)) return item->manifest;
  Manifest *manifest = read_manifest(folder, shown(print("%s/cauce.toml", same(folder, "/") ? "" : folder)), error);
  if (!manifest) return NULL;
  Loaded *item = keep(sizeof *item);
  *item = (Loaded){ manifests, manifest };
  manifests = item;
  return manifest;
}

void forget_manifests(void) {
  manifests = NULL;
  locked_folder = NULL;
}

void isolate(const char *folder) {
  Isolated *item = keep(sizeof *item);
  *item = (Isolated){ isolated, folder };
  isolated = item;
}

static int is_inside(const char *path, const char *folder) {
  size_t length = strlen(folder);
  return !strncmp(path, folder, length) && (!path[length] || path[length] == '/');
}

static const char *isolated_folder(const char *path) {
  for (const Isolated *item = isolated; item; item = item->next)
    if (is_inside(path, item->folder)) return item->folder;
  return NULL;
}

static int add_member(const Manifest *root, const Word *pattern, const char *folder, Members *members, Diagnostic *error) {
  Manifest *member = folder ? load_manifest(folder, error) : NULL;
  if (!member) return 0;
  if (!member->name) return reject(error, root->path, pattern->span, "C334", "%.150s needs a [package]", member->path);
  for (size_t i = 0; i < members->count; i++) {
    if (members->items[i] == member) return 1;
    if (same(members->items[i]->name, member->name))
      return reject(error, member->path, find_entry(member, "package", "name")->values[0].span, "C334",
                    "%.150s has the same name", members->items[i]->path);
  }
  if (members->count == members->capacity) {
    members->capacity = members->capacity ? members->capacity * 2 : 16;
    Manifest **items = keep(members->capacity * sizeof *items);
    if (members->count) memcpy(items, members->items, members->count * sizeof *items);
    members->items = items;
  }
  members->items[members->count++] = member;
  return 1;
}

static int visible(const struct dirent *entry) {
  return entry->d_name[0] != '.' && strcmp(entry->d_name, "vendor");
}

static int find_members(const Manifest *root, Members *members, Diagnostic *error) {
  const Entry *entry = find_entry(root, "workspace", "members");
  if (root->name && !add_member(root, &entry->key, root->folder, members, error)) return 0;
  for (size_t i = 0; i < entry->count; i++) {
    const Word *pattern = &entry->values[i];
    const char *star = strchr(pattern->text, '*');
    const char *folder = print("%s/%.*s", root->folder, (int)(star ? star - pattern->text : (int)strlen(pattern->text)), pattern->text);
    if (!star) {
      if (!exists(folder, "cauce.toml"))
        return reject(error, root->path, pattern->span, "C334", "The folder '%.150s' has no cauce.toml", pattern->text);
      if (!add_member(root, pattern, real_path(folder), members, error)) return 0;
      continue;
    }
    struct dirent **found;
    int count = scandir(folder, &found, visible, alphasort), ok = 1;
    if (count < 0) return reject(error, root->path, pattern->span, "C334", "Cannot read the folder of '%.150s'", pattern->text);
    for (int j = 0; j < count; j++) {
      const char *child = print("%s%s", folder, found[j]->d_name);
      if (ok && exists(child, "cauce.toml")) ok = add_member(root, pattern, real_path(child), members, error);
      free(found[j]);
    }
    free(found);
    if (!ok) return 0;
  }
  return 1;
}

Manifest *find_workspace(const Manifest *manifest, Members *members, Diagnostic *error) {
  const char *limit = isolated_folder(manifest->folder);
  for (const char *folder = manifest->folder; (folder = package_folder(folder)); folder = parent(folder)) {
    if (limit && !is_inside(folder, limit)) return NULL;
    Manifest *root = load_manifest(folder, error);
    if (!root) return NULL;
    if (!root->workspace) continue;
    if (!find_members(root, members, error)) return NULL;
    int found = manifest == root;
    for (size_t i = 0; i < members->count; i++) found |= members->items[i] == manifest;
    return found ? root : NULL;
  }
  return NULL;
}

const char *lock_folder(const Manifest *manifest, Diagnostic *error) {
  Members members = {0};
  const Manifest *root = find_workspace(manifest, &members, error);
  return root ? root->folder : error->code ? NULL : manifest->folder;
}

static const Manifest *find_member(const Members *members, const char *name) {
  for (size_t i = 0; i < members->count; i++)
    if (same(members->items[i]->name, name)) return members->items[i];
  return NULL;
}

const Manifest *find_dependency(const Manifest *manifest, const Entry *entry, FindSource find, Diagnostic *error) {
  const Word *value = &entry->values[0];
  const char *source = value->text, *name = entry->key.text;
  int workspace = starts_with(source, "workspace:"), catalog = starts_with(source, "catalog:");
  if (workspace || catalog) {
    Members members = {0};
    const Manifest *root = find_workspace(manifest, &members, error);
    if (!root && error->code) return NULL;
    if (!root) {
      reject(error, manifest->path, value->span, "C334", "This package is not a member of a workspace");
      return NULL;
    }
    if (workspace) {
      const char *wanted = source[10] ? source + 10 : name;
      const Manifest *member = find_member(&members, wanted);
      if (!member) reject(error, manifest->path, value->span, "C334", "The workspace has no member '%.150s'", wanted);
      return member;
    }
    const char *table = source[8] ? print("catalogs.%s", source + 8) : "catalog";
    entry = find_entry(root, table, name);
    if (!entry) {
      reject(error, manifest->path, value->span, "C334", "'%.60s' is not in [%.60s] of %.100s", name, table, root->path);
      return NULL;
    }
    manifest = root;
    value = &entry->values[0];
    source = value->text;
  }
  const char *folder;
  if (starts_with(source, "github:")) {
    if (!(folder = find(manifest, value, source, error))) return NULL;
    isolate(folder);
  } else {
    const char *limit = isolated_folder(manifest->folder);
    folder = real_path(print("%s/%s", manifest->folder, source + 5));
    if (folder && limit && !is_inside(folder, limit)) {
      reject(error, manifest->path, value->span, "C334", "The folder '%.150s' is outside the package", source + 5);
      return NULL;
    }
    if (!folder || !exists(folder, "cauce.toml")) {
      reject(error, manifest->path, value->span, "C334", "The folder '%.150s' has no cauce.toml", source + 5);
      return NULL;
    }
  }
  const Manifest *target = load_manifest(folder, error);
  if (target && !target->name) {
    reject(error, manifest->path, value->span, "C334", "%.150s needs a [package]", target->path);
    return NULL;
  }
  return target;
}

static int write_path(const char *path, char *result, size_t size, Diagnostic *error) {
  int length = snprintf(result, size, "%s", shown(path));
  return (length >= 0 && (size_t)length < size) || reject(error, "", (Span){0}, "C333", "The path is too long");
}

static const char *folder_of(const char *file) {
  const char *real = real_path(file);
  return real ? parent(real) : NULL;
}

int same_package(const char *importer, const char *target) {
  const char *from = package_folder(folder_of(importer));
  const char *to = from ? package_folder(folder_of(target)) : NULL;
  return !from || (to && same(from, to));
}

void start_project(const char *path) {
  program_folder = folder_of(path);
  locked_folder = NULL;
}

// Looks for a package without downloading it.
static const char *find_installed(const Manifest *manifest, const Word *value, const char *source, Diagnostic *error) {
  if (!locked_folder) {
    const char *folder = package_folder(program_folder);
    const Manifest *project = folder ? load_manifest(folder, error) : manifest;
    if (!project || !(folder = lock_folder(project, error))) return NULL;
    if (!read_lock(shown(print("%s/cauce.lock", folder)), &lock, error)) return NULL;
    locked_folder = folder;
  }
  const Locked *locked = find_locked(&lock, source);
  if (!locked) {
    reject(error, manifest->path, value->span, "C334", "'%.120s' is not in %.80s. Run 'cauce install'", source,
           shown(print("%s/cauce.lock", locked_folder)));
    return NULL;
  }
  const char *folder = real_path(vendored_folder(locked_folder, source));
  if (folder && exists(folder, "cauce.toml")) return folder;
  folder = cached_folder(source, locked->sha);
  folder = folder ? real_path(folder) : NULL;
  if (folder && exists(folder, "cauce.toml")) return folder;
  reject(error, manifest->path, value->span, "C334", "'%.150s' is not downloaded. Run 'cauce install'", source);
  return NULL;
}

int resolve_import(const char *importer, const char *name, char *path, size_t size, Diagnostic *error) {
  *error = (Diagnostic){0};
  const char *folder = package_folder(folder_of(importer));
  const Manifest *manifest = folder ? load_manifest(folder, error) : NULL;
  if (!manifest) return 0;
  size_t length = strcspn(name, "/");
  const char *start = print("%.*s", (int)length, name);
  if (*name == '@') {
    const Entry *alias = find_entry(manifest, "aliases", start);
    if (!alias) return reject(error, "", (Span){0}, "C333", "'%.100s' is not in [aliases] of %.100s", start, manifest->path);
    const char *target = print("%s/%s%s", manifest->folder, alias->values[0].text + 2, name + length);
    // The compiler follows the same rule in the paths with a slash.
    size_t end = strlen(target);
    if (!name[length] && (end < 4 || !same(target + end - 4, ".cau"))) target = print("%s/index.cau", target);
    if (!name[length] && access(target, F_OK))
      return reject(error, "", (Span){0}, "C333", "Cannot open '%.150s', which is '%.60s'", shown(target), name);
    return write_path(target, path, size, error);
  }
  const Entry *entry = find_entry(manifest, "dependencies", name);
  if (!entry) {
    if (name[length] && find_entry(manifest, "dependencies", start))
      return reject(error, "", (Span){0}, "C333", "A package only shows what its src/lib.cau exports. Import \"%.150s\"", start);
    return reject(error, "", (Span){0}, "C333", "'%.100s' is not in [dependencies] of %.100s", name, manifest->path);
  }
  const Manifest *target = find_dependency(manifest, entry, find_installed, error);
  if (!target) return 0;
  if (!exists(target->folder, "src/lib.cau"))
    return reject(error, "", (Span){0}, "C333", "The package '%.100s' has no src/lib.cau", target->name);
  return write_path(print("%s/src/lib.cau", target->folder), path, size, error);
}

int find_program(const char *name, char *path, size_t size, Diagnostic *error) {
  *error = (Diagnostic){0};
  const char *folder = package_folder(real_path("."));
  if (!folder) return reject(error, "cauce", (Span){0}, "C333", "There is no cauce.toml here. Create one with 'cauce init'");
  const Manifest *manifest = load_manifest(folder, error);
  if (!manifest) return 0;
  if (name || !manifest->name) {
    Members members = {0};
    const Manifest *root = find_workspace(manifest, &members, error);
    if (!root && error->code) return 0;
    if (!root) return reject(error, manifest->path, (Span){0}, "C333", name ? "This package is not a member of a workspace" : "There is no [package] to run");
    const char *names = "";
    const Manifest *only = NULL;
    size_t count = 0;
    for (size_t i = 0; i < members.count; i++) {
      if (!exists(members.items[i]->folder, "src/main.cau")) continue;
      only = members.items[i];
      names = print("%s%s%s", names, count++ ? ", " : "", only->name);
    }
    manifest = name ? find_member(&members, name) : count == 1 ? only : NULL;
    if (!manifest && name) return reject(error, root->path, (Span){0}, "C333", "The workspace has no member '%.150s'", name);
    if (!manifest)
      return reject(error, root->path, (Span){0}, "C333", count ? "Choose what to run: %.200s" : "No member has a src/main.cau%s", names);
  }
  if (!exists(manifest->folder, "src/main.cau"))
    return reject(error, manifest->path, (Span){0}, "C333", "The package '%.150s' has no src/main.cau", manifest->name);
  return write_path(print("%s/src/main.cau", manifest->folder), path, size, error);
}

// Never overwrites a file.
static int create_file(const char *path, const char *text) {
  FILE *file = fopen(path, "wx");
  if (!file) return 0;
  int ok = fputs(text, file) >= 0;
  return !fclose(file) && ok;
}

const char *create_package(const char *folder, int library) {
  if (!create_folders(folder)) return "Cannot create the folder";
  const char *real = real_path(folder);
  if (!real) return "Cannot open the folder";
  if (exists(real, "cauce.toml")) return "There is already a cauce.toml";
  // The name of the folder, with the characters that a package can have.
  const char *base = strrchr(real, '/') + 1;
  char *name = print("%s", base);
  size_t count = 0;
  for (const char *c = base; *c; c++) {
    int letter = tolower((unsigned char)*c);
    int valid = (letter >= 'a' && letter <= 'z') || (count && ((letter >= '0' && letter <= '9') || letter == '_'));
    if (valid) name[count++] = letter;
    else if (count && name[count - 1] != '-') name[count++] = '-';
  }
  while (count && name[count - 1] == '-') count--;
  name[count] = 0;
  if (!is_package_name(name)) name = "app";
  const char *source = print("%s/src", real);
  if (mkdir(source, 0777) && errno != EEXIST) return "Cannot create the folder src";
  if (!exists(source, "main.cau") && !exists(source, "lib.cau")) {
    const char *main = "from \"std/console\" import { console };\n\nconsole.log(\"Hello from Cauce\")!;\n";
    const char *lib = "export fn greet(name: string) -> string {\n  return \"Hello, {name}\";\n}\n\n"
                      "test \"greet\" {\n  assert(greet(\"Ana\") == \"Hello, Ana\");\n}\n";
    if (!create_file(print("%s/%s", source, library ? "lib.cau" : "main.cau"), library ? lib : main)) return "Cannot write in src";
  }
  if (!create_file(print("%s/cauce.toml", real), print("[package]\nname = \"%s\"\nversion = \"0.1.0\"\n", name)))
    return "Cannot write cauce.toml";
  return NULL;
}
