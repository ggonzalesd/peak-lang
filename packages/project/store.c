#define _XOPEN_SOURCE 700
#include "store.h"
#include "sha256.h"
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <unistd.h>

static const char no_git[] = "Cannot run git. Install it to use packages from GitHub";

const char *real_path(const char *path) {
  char *real = realpath(path, NULL);
  const char *result = real ? print("%s", real) : NULL;
  free(real);
  return result;
}

const char *parent(const char *path) {
  const char *slash = strrchr(path, '/');
  return !slash || !slash[1] ? NULL : slash == path ? "/" : print("%.*s", (int)(slash - path), path);
}

int exists(const char *folder, const char *file) {
  return !access(print("%s/%s", folder, file), F_OK);
}

int create_folders(const char *path) {
  const char *above = parent(path);
  if (!mkdir(path, 0777) || errno == EEXIST) return 1;
  return errno == ENOENT && above && create_folders(above) && (!mkdir(path, 0777) || errno == EEXIST);
}

typedef struct {
  const char **items;
  size_t count, capacity;
} Names;

static void add_name(Names *names, const char *name) {
  if (names->count == names->capacity) {
    names->capacity = names->capacity ? names->capacity * 2 : 32;
    const char **items = keep(names->capacity * sizeof *items);
    if (names->count) memcpy(items, names->items, names->count * sizeof *items);
    names->items = items;
  }
  names->items[names->count++] = name;
}

// Adds every file with its path from the folder.
static const char *list_files(const char *folder, const char *inside, Names *names) {
  DIR *open = opendir(*inside ? print("%s/%s", folder, inside) : folder);
  if (!open) return "Cannot read the folder of the package";
  const char *reason = NULL;
  for (struct dirent *entry; !reason && (entry = readdir(open));) {
    if (!strcmp(entry->d_name, ".") || !strcmp(entry->d_name, "..")) continue;
    const char *name = *inside ? print("%s/%s", inside, entry->d_name) : print("%s", entry->d_name);
    struct stat info;
    if (lstat(print("%s/%s", folder, name), &info)) reason = "Cannot read a file of the package";
    else if (S_ISDIR(info.st_mode)) reason = list_files(folder, name, names);
    else if (S_ISREG(info.st_mode)) add_name(names, name);
    else reason = print("A package only has files and folders, and '%.100s' is a link", name);
  }
  closedir(open);
  return reason;
}

static int by_name(const void *a, const void *b) {
  return strcmp(*(const char *const *)a, *(const char *const *)b);
}

const char *hash_folder(const char *folder, const char **reason) {
  Names names = {0};
  if ((*reason = list_files(folder, "", &names))) return NULL;
  if (names.count) qsort(names.items, names.count, sizeof *names.items, by_name);
  Sha256 all;
  sha256_start(&all);
  // The hash of a list with a line for each file, as sha256sum writes it.
  for (size_t i = 0; i < names.count; i++) {
    FILE *file = fopen(print("%s/%s", folder, names.items[i]), "rb");
    char bytes[65536], text[65];
    size_t size;
    Sha256 one;
    sha256_start(&one);
    while (file && (size = fread(bytes, 1, sizeof bytes, file))) sha256_add(&one, bytes, size);
    int failed = !file || ferror(file);
    if (file) fclose(file);
    if (failed) {
      *reason = "Cannot read a file of the package";
      return NULL;
    }
    sha256_end(&one, text);
    sha256_add(&all, text, 64);
    sha256_add(&all, "  ", 2);
    // With the zero, so that two lists of names never look the same.
    sha256_add(&all, names.items[i], strlen(names.items[i]) + 1);
  }
  char *result = keep(65);
  sha256_end(&all, result);
  return result;
}

int remove_folder(const char *folder) {
  DIR *open = opendir(folder);
  int ok = open != NULL;
  for (struct dirent *entry; open && (entry = readdir(open));) {
    if (!strcmp(entry->d_name, ".") || !strcmp(entry->d_name, "..")) continue;
    const char *path = print("%s/%s", folder, entry->d_name);
    struct stat info;
    // Never follows a link.
    if (lstat(path, &info)) ok = 0;
    else if (S_ISDIR(info.st_mode)) ok &= remove_folder(path);
    else ok &= !unlink(path);
  }
  if (open) closedir(open);
  return !rmdir(folder) && ok;
}

static int copy_file(const char *from, const char *to) {
  FILE *input = fopen(from, "rb"), *output = input ? fopen(to, "wbx") : NULL;
  char bytes[65536];
  size_t size;
  int ok = output != NULL;
  while (ok && (size = fread(bytes, 1, sizeof bytes, input))) ok = fwrite(bytes, 1, size, output) == size;
  if (input) ok &= !ferror(input), fclose(input);
  if (output) ok &= !fclose(output);
  return ok;
}

int copy_folder(const char *from, const char *to) {
  Names names = {0};
  if (exists(to, "") || list_files(from, "", &names)) return 0;
  int ok = create_folders(to);
  for (size_t i = 0; ok && i < names.count; i++) {
    const char *path = print("%s/%s", to, names.items[i]);
    ok = create_folders(parent(path)) && copy_file(print("%s/%s", from, names.items[i]), path);
  }
  if (!ok) remove_folder(to);
  return ok;
}

// The part of the source with the user, the name and the version.
static const char *location(const char *source) {
  return source + strlen("github:");
}

static const char *cache(void) {
  const char *base = getenv("XDG_CACHE_HOME"), *home = getenv("HOME");
  if (base && *base == '/') return print("%s/cauce", base);
  return home && *home == '/' ? print("%s/.cache/cauce", home) : NULL;
}

const char *cached_folder(const char *source, const char *sha) {
  const char *base = cache();
  return base ? print("%s/github/%s/%s", base, location(source), sha) : NULL;
}

const char *vendored_folder(const char *project, const char *source) {
  return print("%s/vendor/github/%s", project, location(source));
}

// Runs git without a shell and returns what it writes, or NULL if it fails.
static const char *git(const char *const *arguments, const char **reason) {
  int ends[2];
  *reason = "Cannot start git";
  if (pipe(ends)) return NULL;
  fflush(NULL);
  pid_t child = fork();
  if (child < 0) {
    close(ends[0]);
    close(ends[1]);
    return NULL;
  }
  if (!child) {
    dup2(ends[1], STDOUT_FILENO);
    close(ends[0]);
    close(ends[1]);
    // The variables of a hook of git name another repository.
    unsetenv("GIT_DIR");
    unsetenv("GIT_WORK_TREE");
    unsetenv("GIT_INDEX_FILE");
    // A repository that does not exist would ask for a password.
    setenv("GIT_TERMINAL_PROMPT", "0", 1);
    execvp("git", (char *const *)arguments);
    _exit(127);
  }
  close(ends[1]);
  FILE *output = fdopen(ends[0], "rb");
  char *text = keep(1);
  size_t length = 0, size;
  char bytes[4096];
  while (output && (size = fread(bytes, 1, sizeof bytes, output))) {
    char *longer = keep(2 * (length + size) + 1);
    memcpy(longer, text, length);
    memcpy(longer + length, bytes, size);
    text = longer;
    length += size;
  }
  if (output) fclose(output);
  int status;
  while (waitpid(child, &status, 0) < 0)
    if (errno != EINTR) return NULL;
  if (WIFEXITED(status) && !WEXITSTATUS(status)) return text;
  *reason = WIFEXITED(status) && WEXITSTATUS(status) == 127 ? no_git : NULL;
  return NULL;
}

static const char *address(const char *source) {
  const char *place = location(source);
  return print("https://github.com/%.*s.git", (int)strcspn(place, "@"), place);
}

// Leaves the files of the tag in the folder and returns its commit.
static const char *checkout(const char *folder, const char *source, const char **reason) {
  const char *tag = print("refs/tags/v%s", strchr(source, '@') + 1);
  const char *start[] = { "git", "init", "--quiet", "--template=", folder, NULL };
  const char *fetch[] = { "git", "-C", folder, "fetch", "--quiet", "--depth", "1", "--no-tags", "--no-recurse-submodules",
                          address(source), tag, NULL };
  const char *files[] = { "git", "-C", folder, "-c", "core.symlinks=true", "-c", "core.hooksPath=/dev/null", "checkout",
                          "--quiet", "--detach", "FETCH_HEAD", NULL };
  const char *commit[] = { "git", "-C", folder, "rev-parse", "HEAD", NULL };
  if (!git(start, reason)) return NULL;
  // The same bytes in every computer, whatever the settings of git are.
  const char *info = print("%s/.git/info", folder);
  mkdir(info, 0777);
  FILE *attributes = fopen(print("%s/attributes", info), "w");
  int written = attributes && fputs("* -text !eol -filter -ident !working-tree-encoding\n", attributes) >= 0;
  if (attributes) written &= !fclose(attributes);
  if (!written) {
    *reason = "Cannot write in the cache";
    return NULL;
  }
  if (!git(fetch, reason)) {
    if (!*reason) *reason = print("Cannot download the tag v%s of %s", strchr(source, '@') + 1, address(source));
    return NULL;
  }
  const char *text = git(files, reason) ? git(commit, reason) : NULL;
  if (!text) {
    if (!*reason) *reason = "git cannot write the files of the package";
    return NULL;
  }
  if (!remove_folder(print("%s/.git", folder))) {
    *reason = "Cannot write in the cache";
    return NULL;
  }
  return print("%.*s", (int)strcspn(text, "\n"), text);
}

static const char *check_package(const char *folder, const char *source) {
  Diagnostic error = {0};
  if (!exists(folder, "cauce.toml")) return "The package has no cauce.toml";
  const Manifest *manifest = read_manifest(folder, print("%s/cauce.toml", folder), &error);
  if (!manifest) return print("Its cauce.toml has an error in line %zu: %s", error.span.line, error.message);
  if (!manifest->name) return "Its cauce.toml has no [package]";
  const Entry *version = find_entry(manifest, "package", "version");
  const char *wanted = strchr(source, '@') + 1;
  if (!version || strcmp(version->values[0].text, wanted))
    return print("Its cauce.toml says version %s and not %s", version ? version->values[0].text : "nothing", wanted);
  return NULL;
}

const char *download(const char *source, const Locked *expected, Locked *found, const char **reason) {
  const char *base = cache();
  if (!base || !create_folders(base)) {
    *reason = base ? print("Cannot create the cache %s", base) : "Set HOME or XDG_CACHE_HOME to store the packages";
    return NULL;
  }
  char *temporary = print("%s/download.XXXXXX", base);
  if (!mkdtemp(temporary)) {
    *reason = "Cannot write in the cache";
    return NULL;
  }
  const char *folder = NULL;
  *found = (Locked){ .source = source, .commit = checkout(temporary, source, reason) };
  if (found->commit && expected && strcmp(expected->commit, found->commit)) {
    *reason = print("Its tag changed after cauce.lock: it was the commit %.12s and now it is %.12s", expected->commit, found->commit);
  } else if (found->commit && !(*reason = check_package(temporary, source)) && (found->sha = hash_folder(temporary, reason))) {
    if (expected && strcmp(expected->sha, found->sha)) {
      *reason = "Its content does not have the sha256 of cauce.lock";
    } else {
      folder = cached_folder(source, found->sha);
      // Another process can finish the same package before.
      if (!create_folders(parent(folder)) || (rename(temporary, folder) && !exists(folder, "cauce.toml"))) {
        *reason = "Cannot write in the cache";
        folder = NULL;
      }
    }
  }
  if (!access(temporary, F_OK)) remove_folder(temporary);
  return folder;
}

// Compares two numbers without a size limit. Both have no zeros before them.
static int compare_part(const char *a, size_t a_size, const char *b, size_t b_size) {
  return a_size != b_size ? (a_size > b_size) - (a_size < b_size) : strncmp(a, b, a_size);
}

int is_newer(const char *version, const char *old) {
  for (int part = 0; part < 3; part++) {
    size_t size = strspn(version, "0123456789"), old_size = strspn(old, "0123456789");
    int order = compare_part(version, size, old, old_size);
    if (order) return order > 0;
    version += size + (part < 2);
    old += old_size + (part < 2);
  }
  return !*version && *old;
}

const char *latest_version(const char *source, const char **reason) {
  const char *arguments[] = { "git", "ls-remote", "--tags", "--refs", address(source), NULL };
  const char *text = git(arguments, reason);
  if (!text) {
    if (!*reason) *reason = print("Cannot read the versions of %s", address(source));
    return NULL;
  }
  const char *best = NULL;
  for (const char *line = text; *line; line += strcspn(line, "\n"), line += *line == '\n') {
    size_t length = strcspn(line, "\n"), start = strcspn(line, "\t");
    const char prefix[] = "\trefs/tags/v";
    if (start >= length || strncmp(line + start, prefix, sizeof prefix - 1)) continue;
    start += sizeof prefix - 1;
    const char *version = print("%.*s", (int)(length - start), line + start);
    if (is_version(version) && !strchr(version, '-') && (!best || is_newer(version, best))) best = version;
  }
  if (!best) *reason = print("%s has no version, which is a tag such as v1.0.0", address(source));
  return best;
}
