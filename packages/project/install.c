#define _XOPEN_SOURCE 700
#include "project.h"
#include "store.h"
#include "workspace.h"
#include <dirent.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

// What cauce.lock had, and what the packages of the project need now.
static const char *project;
static Lock old, needed;
static size_t capacity;
// The package that add has just downloaded.
static Locked added;
static int only_locked;  // Nothing can be added to cauce.lock.

static int starts_with(const char *text, const char *start) {
  return !strncmp(text, start, strlen(start));
}

static const char *fail_at(const Manifest *manifest, const Word *value, const char *source, const char *reason, Diagnostic *error) {
  reject(error, manifest->path, value->span, "C334", "%.90s: %.160s", source, reason);
  return NULL;
}

// Checks every byte of a stored package. Returns zero if it is not there.
static int is_intact(const char *folder, const Locked *locked) {
  const char *reason;
  const char *sha = folder && exists(folder, "cauce.toml") ? hash_folder(folder, &reason) : NULL;
  return sha && !strcmp(sha, locked->sha);
}

static const char *install(const Manifest *manifest, const Word *value, const char *source, Diagnostic *error) {
  const Locked *locked = find_locked(&needed, source);
  const char *folder, *reason;
  if (locked) return real_path(cached_folder(source, locked->sha));
  locked = find_locked(&old, source);
  if (!locked && only_locked) return fail_at(manifest, value, source, "It is not in cauce.lock. Run 'cauce install' and save the file", error);
  Locked found;
  if (!locked && added.source && !strcmp(added.source, source)) {
    found = added;
    folder = cached_folder(source, found.sha);
    printf("Downloaded %s\n", source);
  } else if (locked && is_intact(folder = cached_folder(source, locked->sha), locked)) {
    found = *locked;
  } else if (locked && is_intact(folder = vendored_folder(project, source), locked)) {
    // Works without a network when the project has vendor.
    found = *locked;
    const char *copy = cached_folder(source, locked->sha);
    if (copy && !exists(copy, "") && copy_folder(folder, copy)) folder = copy;
  } else {
    // A file of the cache changed, so download the package again.
    folder = locked ? cached_folder(source, locked->sha) : NULL;
    if (folder && exists(folder, "") && !remove_folder(folder)) return fail_at(manifest, value, source, "Cannot write in the cache", error);
    folder = download(source, locked, &found, &reason);
    if (!folder) return fail_at(manifest, value, source, reason, error);
    printf("Downloaded %s\n", source);
  }
  if (needed.count == capacity) {
    capacity = capacity ? capacity * 2 : 16;
    Locked *items = keep(capacity * sizeof *items);
    if (needed.count) memcpy(items, needed.items, needed.count * sizeof *items);
    needed.items = items;
  }
  needed.items[needed.count++] = found;
  return real_path(folder);
}

typedef struct Visited {
  struct Visited *next;
  const Manifest *manifest;
} Visited;

// Installs what a package needs, and what those need.
static int visit(const Manifest *manifest, Visited **visited, Diagnostic *error) {
  for (const Visited *item = *visited; item; item = item->next)
    if (item->manifest == manifest) return 1;
  Visited *item = keep(sizeof *item);
  *item = (Visited){ *visited, manifest };
  *visited = item;
  for (size_t i = 0; i < manifest->count; i++) {
    const Entry *entry = &manifest->entries[i];
    if (strcmp(entry->table, "dependencies") || !entry->count) continue;
    const Manifest *target = find_dependency(manifest, entry, install, error);
    if (!target || !visit(target, visited, error)) return 0;
  }
  return 1;
}

static int by_source(const void *a, const void *b) {
  return strcmp(((const Locked *)a)->source, ((const Locked *)b)->source);
}

// Replaces a file in one step, so that it is never half written.
static int write_file(const char *path, const char *text) {
  const char *real = real_path(path);
  if (real) path = real;
  char *temporary = print("%s.XXXXXX", path);
  int descriptor = mkstemp(temporary);
  if (descriptor < 0) return 0;
  struct stat info;
  mode_t mask = umask(0);
  umask(mask);
  fchmod(descriptor, stat(path, &info) ? 0666 & ~mask : info.st_mode & 0777);
  FILE *file = fdopen(descriptor, "wb");
  int ok = file && fputs(text, file) >= 0;
  if (file) ok &= !fclose(file);
  ok = ok && !rename(temporary, path);
  if (!ok) unlink(temporary);
  return ok;
}

static int no_project(Diagnostic *error) {
  return reject(error, "cauce", (Span){0}, "C333", "There is no cauce.toml here. Create one with 'cauce init'");
}

// Finds the manifests of the project: the workspace and its members, or the
// package alone.
static int open_project(const Manifest **root, Members *members, Diagnostic *error) {
  *error = (Diagnostic){0};
  const char *folder = package_folder(real_path("."));
  if (!folder) return no_project(error);
  Manifest *manifest = load_manifest(folder, error);
  if (!manifest) return 0;
  *root = find_workspace(manifest, members, error);
  if (error->code) return 0;
  if (!*root) {
    *root = manifest;
    *members = (Members){ .items = keep(sizeof manifest), .count = 1 };
    members->items[0] = manifest;
  }
  project = (*root)->folder;
  return 1;
}

static const char *lock_path(void) {
  return shown(print("%s/cauce.lock", project));
}

static int save_lock(int frozen, Diagnostic *error) {
  if (needed.count) qsort(needed.items, needed.count, sizeof *needed.items, by_source);
  const char *text = "# Written by cauce. Keep it in git and do not change it.\n";
  int changed = needed.count != old.count;
  for (size_t i = 0; i < needed.count; i++) {
    const Locked *item = &needed.items[i];
    changed |= !find_locked(&old, item->source);
    text = print("%s\n[\"%s\"]\ncommit = \"%s\"\nsha256 = \"%s\"\n", text, item->source, item->commit, item->sha);
  }
  if (!changed) return 1;
  if (frozen) return reject(error, lock_path(), (Span){0}, "C334", "It has packages that nothing uses. Run 'cauce install' and save the file");
  return write_file(lock_path(), text) || reject(error, lock_path(), (Span){0}, "C334", "Cannot write this file");
}

static int install_project(int frozen, Diagnostic *error) {
  const Manifest *root;
  Members members = {0};
  if (!open_project(&root, &members, error) || !read_lock(lock_path(), &old, error)) return 0;
  needed = (Lock){0};
  capacity = 0;
  only_locked = frozen;
  Visited *visited = NULL;
  if (!visit(root, &visited, error)) return 0;
  for (size_t i = 0; i < members.count; i++)
    if (!visit(members.items[i], &visited, error)) return 0;
  return save_lock(frozen, error);
}

static void count_packages(const char *text) {
  printf("%zu package%s %s\n", needed.count, needed.count == 1 ? "" : "s", text);
}

int install_packages(int frozen, Diagnostic *error) {
  if (!install_project(frozen, error)) return 0;
  // A program uses vendor before the cache.
  for (size_t i = 0; i < needed.count; i++) {
    const char *folder = vendored_folder(project, needed.items[i].source);
    if (exists(folder, "") && !is_intact(folder, &needed.items[i]))
      return reject(error, shown(folder), (Span){0}, "C334", "Its content does not have the sha256 of cauce.lock");
  }
  count_packages("ready");
  return 1;
}

static char *read_file(const char *path) {
  FILE *file = fopen(path, "rb");
  if (!file) return NULL;
  char *text = keep(1);
  size_t length = 0, size;
  char bytes[4096];
  while ((size = fread(bytes, 1, sizeof bytes, file))) {
    char *longer = keep(length + size + 1);
    memcpy(longer, text, length);
    memcpy(longer + length, bytes, size);
    text = longer;
    length += size;
  }
  int failed = ferror(file);
  fclose(file);
  return failed ? NULL : text;
}

// Changes only some bytes, so the rest keeps its comments and its format.
static int replace(const Manifest *manifest, size_t offset, size_t length, const char *text) {
  const char *all = read_file(manifest->path);
  return all && strlen(all) >= offset + length &&
         write_file(manifest->path, print("%.*s%s%s", (int)offset, all, text, all + offset + length));
}

static int cannot_write(const Manifest *manifest, Diagnostic *error) {
  return reject(error, manifest->path, (Span){0}, "C334", "Cannot write this file");
}

static int write_dependency(const Manifest *manifest, const char *name, const char *source) {
  const char *key = strchr(name, '/') ? print("\"%s\"", name) : name;
  const Entry *last = NULL;
  for (size_t i = 0; i < manifest->count; i++)
    if (!strcmp(manifest->entries[i].table, "dependencies")) last = &manifest->entries[i];
  const char *text = read_file(manifest->path);
  if (!text) return 0;
  size_t length = strlen(text);
  if (!last) {
    const char *before = !length || text[length - 1] == '\n' ? "\n" : "\n\n";
    return replace(manifest, length, 0, print("%s[dependencies]\n%s = \"%s\"\n", before, key, source));
  }
  size_t end = last->count ? last->values[0].span.offset : last->key.span.offset;
  end += strcspn(text + end, "\n");
  const char *line = print("%s = \"%s\"\n", key, source);
  return text[end] ? replace(manifest, end + 1, 0, line) : replace(manifest, end, 0, print("\n%s", line));
}

int add_package(const char *source, const char *name, Diagnostic *error) {
  *error = (Diagnostic){0};
  const char *folder = package_folder(real_path("."));
  if (!folder) return no_project(error);
  const Manifest *manifest = load_manifest(folder, error);
  if (!manifest) return 0;
  if (!manifest->name)
    return reject(error, manifest->path, (Span){0}, "C333", "There is no [package] here. Go to the folder of the one that needs it");
  const char *reason = NULL;
  if (starts_with(source, "github:") && is_github(source + 7, 0)) {
    const char *version = latest_version(source, &reason);
    if (!version) return reject(error, "cauce", (Span){0}, "C334", "%.250s", reason);
    source = print("%s@%s", source, version);
  }
  if ((reason = source_problem(source, 0))) return reject(error, "cauce", (Span){0}, "C334", "%.250s", reason);
  if (starts_with(source, "catalog:") && !name)
    return reject(error, "cauce", (Span){0}, "C334", "Write its name in the catalog, as in cauce add catalog: --as router");
  if (!name && !strcmp(source, "workspace:"))
    return reject(error, "cauce", (Span){0}, "C334", "Write the name of the member, as in cauce add workspace:users");
  const char *downloaded = NULL;
  if (starts_with(source, "github:")) {
    downloaded = download(source, NULL, &added, &reason);
    if (!downloaded) return reject(error, "cauce", (Span){0}, "C334", "%.90s: %.160s", source, reason);
    downloaded = real_path(downloaded);
  }
  if (!name) {
    if (starts_with(source, "github:")) {
      isolate(downloaded);
      const Manifest *target = load_manifest(downloaded, error);
      if (!target) return 0;
      name = target->name;
    } else if (starts_with(source, "workspace:")) {
      name = source + 10;
    } else {
      folder = real_path(print("%s/%s", manifest->folder, source + 5));
      const Manifest *target = folder && exists(folder, "cauce.toml") ? load_manifest(folder, error) : NULL;
      if (error->code) return 0;
      if (!target || !target->name) return reject(error, "cauce", (Span){0}, "C334", "The folder '%.150s' has no package", source + 5);
      name = target->name;
    }
  }
  if (!is_package_name(name)) return reject(error, "cauce", (Span){0}, "C334", "'%.100s' is not a valid name", name);
  const Entry *entry = find_entry(manifest, "dependencies", name);
  if (entry && strcmp(entry->values[0].text, source))
    return reject(error, manifest->path, entry->key.span, "C334", "'%.100s' already exists. Choose another name with --as", name);
  const char *before = read_file(manifest->path);
  if (!before || (!entry && !write_dependency(manifest, name, source))) return cannot_write(manifest, error);
  forget_manifests();
  if (!install_project(0, error)) {
    // Leave the manifest as it was, so that the project still works.
    if (!entry) {
      write_file(manifest->path, before);
      // The error can point to the line that is not there any more.
      if (!strcmp(error->path, manifest->path)) {
        error->span = (Span){0};
        snprintf(error->path, sizeof error->path, "cauce");
      }
    }
    return 0;
  }
  printf("%s %s = \"%s\"\n", entry ? "Already there:" : "Added", name, source);
  return 1;
}

// Changes the sources of a manifest from the last one to the first one, so
// that the positions of the others stay the same.
static int update_manifest(const Manifest *manifest, const char *name, int *found, int *changes, Diagnostic *error) {
  for (size_t i = manifest->count; i-- > 0;) {
    const Entry *entry = &manifest->entries[i];
    if (!entry->count || (strcmp(entry->table, "dependencies") && !starts_with(entry->table, "catalog"))) continue;
    if (name && strcmp(entry->key.text, name)) continue;
    *found = 1;
    const char *source = entry->values[0].text, *reason;
    if (!starts_with(source, "github:")) continue;
    const char *version = latest_version(source, &reason), *current = strchr(source, '@') + 1;
    if (!version) return reject(error, manifest->path, entry->values[0].span, "C334", "%.250s", reason);
    if (!is_newer(version, current)) continue;
    const char *text = print("\"%.*s%s\"", (int)(current - source), source, version);
    if (!replace(manifest, entry->values[0].span.offset, entry->values[0].span.length, text)) return cannot_write(manifest, error);
    size_t major = strcspn(version, ".");
    int breaks = major != strcspn(current, ".") || strncmp(version, current, major);
    printf("%s %s -> %s%s (%s)\n", entry->key.text, current, version, breaks ? ", which can break programs" : "", manifest->path);
    ++*changes;
  }
  return 1;
}

int update_packages(const char *name, Diagnostic *error) {
  const Manifest *root;
  Members members = {0};
  int found = 0, changes = 0;
  if (!open_project(&root, &members, error) || !update_manifest(root, name, &found, &changes, error)) return 0;
  for (size_t i = 0; i < members.count; i++)
    if (members.items[i] != root && !update_manifest(members.items[i], name, &found, &changes, error)) return 0;
  if (name && !found) return reject(error, root->path, (Span){0}, "C333", "No package has the dependency '%.100s'", name);
  forget_manifests();
  if (!install_project(0, error)) return 0;
  if (!changes) printf("Everything has its latest version\n");
  return 1;
}

static int visible(const struct dirent *entry) {
  return entry->d_name[0] != '.';
}

// Shows what is in vendor/github and no package uses.
static void show_unused(const char *folder, const char *source, int depth) {
  struct dirent **entries;
  int count = scandir(folder, &entries, visible, alphasort);
  for (int i = 0; i < count; i++) {
    const char *path = print("%s/%s", folder, entries[i]->d_name);
    const char *name = print("%s%s%s", source, depth ? "/" : "", entries[i]->d_name);
    if (!depth) show_unused(path, name, 1);
    else if (!find_locked(&needed, name)) printf("Nothing uses %s. You can delete it\n", shown(path));
    free(entries[i]);
  }
  if (count >= 0) free(entries);
}

int vendor_packages(Diagnostic *error) {
  if (!install_project(0, error)) return 0;
  for (size_t i = 0; i < needed.count; i++) {
    const Locked *item = &needed.items[i];
    const char *folder = vendored_folder(project, item->source);
    if (is_intact(folder, item)) continue;
    // Someone could have changed it on purpose.
    if (exists(folder, ""))
      return reject(error, shown(folder), (Span){0}, "C334", "This package has changes. Delete the folder to copy it again");
    if (!copy_folder(cached_folder(item->source, item->sha), folder))
      return reject(error, shown(folder), (Span){0}, "C334", "Cannot write this folder");
  }
  count_packages("in vendor");
  show_unused(print("%s/vendor/github", project), "github:", 0);
  return 1;
}
