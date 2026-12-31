#define _XOPEN_SOURCE 700
#include "test.h"
#include "diagnostics.h"
#include "files.h"
#include "compiler/lexer.h"
#include <dirent.h>
#include <signal.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <time.h>

typedef struct {
  char *path;
  Program program;
} Suite;

static Suite *suites;
static size_t suite_count, suite_capacity;
static const char *filter;
static int only;  // Some test has .only, so the others do not run.
static unsigned passed, failed, skipped, pending, known, ignored;

static unsigned timeout = 5000;  // In milliseconds, or zero without a limit.

enum { SLOW = 300 };

static void time_out(int number) {
  (void)number;
  interrupted = 1;
}

static void set_timer(unsigned milliseconds) {
  struct itimerval timer = { .it_value = { milliseconds / 1000, milliseconds % 1000 * 1000 } };
  setitimer(ITIMER_REAL, &timer, NULL);
}

static unsigned elapsed(const struct timespec *start) {
  struct timespec now;
  clock_gettime(CLOCK_MONOTONIC, &now);
  return (now.tv_sec - start->tv_sec) * 1000 + (now.tv_nsec - start->tv_nsec) / 1000000;
}

static void *checked(void *memory) {
  if (memory) return memory;
  fprintf(stderr, "Out of memory\n");
  exit(1);
}

static int ends_with(const char *text, const char *end) {
  size_t length = strlen(text), size = strlen(end);
  return length >= size && !strcmp(text + length - size, end);
}

// Looks for a test without compiling the file. A wrong guess costs nothing
// more than that.
static int may_have_tests(const char *path) {
  FILE *file = fopen(path, "rb");
  size_t length;
  char *source = file ? read_source(file, &length) : NULL;
  if (file) fclose(file);
  if (!source) return 1;
  Lexer lexer;
  Token token;
  int found = 0, state = 0;
  start_lexer(&lexer, source, length);
  for (next_token(&lexer, &token); !found && token.kind != EOF && !token.error_code; next_token(&lexer, &token)) {
    found = (state == 1 && token.kind == STRING_LITERAL) || (state == 2 && token.kind == IDENTIFIER);
    state = token_is(&token, "test") || token_is(&token, "describe") ? 1 : state == 1 && token.kind == '.' ? 2 : 0;
  }
  free(source);
  return found;
}

// Returns zero if the file does not compile.
static int add_file(const char *path) {
  Source source = {0};
  Diagnostic error;
  if (!open_file(NULL, path, &source, &error)) {
    fprintf(stderr, "%s: I/O: Cannot open input file\n", path);
    return 0;
  }
  source.tests = 1;
  Program program;
  int ok = compile_source(&source, open_file, &program, &error);
  fclose(source.file);
  if (!ok) {
    report_compile(&error);
    return 0;
  }
  size_t offset;
  const char *invalid = verify(&program, &offset);
  if (invalid) {
    fprintf(stderr, "%s: verify (byte %zu): %s\n", path, offset, invalid);
    release_program(&program);
    return 0;
  }
  if (!program.test_count) {
    release_program(&program);
    return 1;
  }
  for (size_t i = 0; i < program.test_count; i++) only |= program.tests[i].kind == TEST_ONLY;
  if (suite_count == suite_capacity) {
    suite_capacity = suite_capacity ? suite_capacity * 2 : 16;
    suites = checked(realloc(suites, suite_capacity * sizeof *suites));
  }
  suites[suite_count++] = (Suite){ .path = checked(strdup(path)), .program = program };
  return 1;
}

static int visible(const struct dirent *entry) {
  return entry->d_name[0] != '.' && strcmp(entry->d_name, "vendor");
}

// Returns the number of files that do not compile.
static unsigned add_path(const char *path, int explicit) {
  struct stat info;
  if (explicit ? stat(path, &info) : lstat(path, &info)) {
    fprintf(stderr, "%s: I/O: Cannot open input file\n", path);
    return 1;
  }
  if (!S_ISDIR(info.st_mode)) {
    if (!explicit && (!S_ISREG(info.st_mode) || !ends_with(path, ".peak") || !may_have_tests(path))) return 0;
    return !add_file(path);
  }
  struct dirent **entries;
  int count = scandir(path, &entries, visible, alphasort);
  if (count < 0) {
    fprintf(stderr, "%s: I/O: Cannot read folder\n", path);
    return 1;
  }
  unsigned broken = 0;
  int bare = !strcmp(path, ".");
  for (int i = 0; i < count; i++) {
    size_t size = strlen(path) + strlen(entries[i]->d_name) + 2;
    char *child = checked(malloc(size));
    snprintf(child, size, "%s%s%s", bare ? "" : path, bare || ends_with(path, "/") ? "" : "/", entries[i]->d_name);
    broken += add_path(child, 0);
    free(child);
    free(entries[i]);
  }
  free(entries);
  return broken;
}

static void print_line(unsigned depth, const char *color, const char *mark, const char *name) {
  int colored = use_color();
  printf("%*s%s%s%s %s", 2 * (int)depth + 2, "", colored ? color : "", mark, colored ? "\033[0m" : "", name);
}

static const char green[] = "\033[32m", red[] = "\033[1;31m", yellow[] = "\033[33m";

// Returns why the test failed, or NULL. An empty reason leaves the
// explanation to the error of the program.
static const char *verdict(const Test *test, const Trace *trace, const char *error, char *text, size_t size) {
  if (error) {
    if (!test->stops || trace->event != TEST_STARTED || trace->detail) return "";
    if (strstr(error, test->stops)) return NULL;
  } else if (trace->event != TEST_PASSED) {
    return "it did not run";
  } else if (!test->stops) {
    return NULL;
  }
  snprintf(text, size, "expected it to stop with \"%s\"", test->stops);
  return text;
}

// Returns zero when there are no more cases.
static int run_case(const Suite *suite, unsigned index, unsigned number) {
  const Program *program = &suite->program;
  const Test *test = &program->tests[index];
  Trace trace;
  unsigned limit = test->timeout && timeout ? test->timeout : timeout;
  struct timespec start;
  clock_gettime(CLOCK_MONOTONIC, &start);
  interrupted = 0;
  set_timer(limit);
  const char *error = run_test(program, index, number, &trace);
  set_timer(0);
  unsigned time = elapsed(&start);
  char late[64];
  if (interrupted) {
    // The signal can end a read, which must not fail in the next test.
    clearerr(stdin);
    snprintf(late, sizeof late, "it took more than %u ms", limit);
    error = late;
    trace.detail = NULL;
  }
  const char *name = *trace.title ? trace.title : test->name;
  if (!error && trace.event == TEST_NO_CASE && number) return 0;
  if (!error && trace.event == TEST_SKIPPED) {
    print_line(test->depth, yellow, "-", name);
    printf(test->reason ? " (skip: %s)\n" : " (skip)\n", test->reason);
    skipped++;
    return 0;
  }
  char text[512];
  const char *reason = !error && trace.event == TEST_NO_CASE ? "it has no cases" : verdict(test, &trace, error, text, sizeof text);
  int started = trace.event == TEST_STARTED || trace.event == TEST_PASSED;
  if (test->kind == TEST_FAILING && started) {
    if (reason) {
      print_line(test->depth, yellow, "!", name);
      printf(" (known failure)\n");
      known++;
      return test->has_cases;
    }
    reason = "it passes now, remove .failing";
    error = NULL;
  }
  if (!reason) {
    print_line(test->depth, green, "✓", name);
    if (time >= SLOW) printf(" (%u ms)", time);
    putchar('\n');
    passed++;
    return test->has_cases;
  }
  failed++;
  print_line(test->depth, red, "✗", name);
  printf(*reason ? ": %s\n" : "%s\n", reason);
  if (error) report_runtime(suite->path, program, &trace, error, 1);
  // An error before the test starts would repeat for every case.
  return test->has_cases && started;
}

static int matches(const Program *program, size_t index) {
  if (!filter) return 1;
  char name[4096];
  size_t used = 0;
  unsigned depth = program->tests[index].depth;
  // The groups around a test come before it, the nearest one last.
  for (unsigned level = 0; level <= depth && used < sizeof name; level++) {
    size_t i = index;
    while (program->tests[i].depth != level || (level < depth && program->tests[i].kind != TEST_GROUP)) i--;
    used += snprintf(name + used, sizeof name - used, "%s%s", level ? " " : "", program->tests[i].name);
  }
  return strstr(name, filter) != NULL;
}

static void run_suite(const Suite *suite) {
  const Program *program = &suite->program;
  int titled = 0;
  size_t shown = 0;  // The headers before this test are not pending.
  for (size_t i = 0; i < program->test_count; i++) {
    const Test *test = &program->tests[i];
    if (test->kind == TEST_GROUP || !matches(program, i)) continue;
    if (only && test->kind != TEST_ONLY) {
      ignored++;
      continue;
    }
    if (!titled) printf("%s\n", suite->path);
    titled = 1;
    for (unsigned level = 0; level < test->depth; level++) {
      size_t group = i;
      while (program->tests[group].kind != TEST_GROUP || program->tests[group].depth != level) group--;
      if (group >= shown) printf("%*s%s\n", 2 * (int)level + 2, "", program->tests[group].name);
    }
    shown = i + 1;
    if (test->kind == TEST_SKIP || test->kind == TEST_TODO) {
      print_line(test->depth, yellow, "-", test->name);
      if (test->kind == TEST_TODO) printf(" (todo)\n");
      else printf(test->reason ? " (skip: %s)\n" : " (skip)\n", test->reason);
      ++*(test->kind == TEST_TODO ? &pending : &skipped);
      continue;
    }
    for (unsigned number = 0; run_case(suite, i, number); number++) {}
  }
}

static void summary(unsigned count, const char *text) {
  if (count) printf(", %u %s", count, text);
}

int test_command(int count, char **arguments) {
  int ci = 0, paths = 0;
  for (int i = 0; i < count; i++) {
    if (!strcmp(arguments[i], "--ci")) {
      ci = 1;
    } else if (!strcmp(arguments[i], "--filter") && i + 1 < count) {
      filter = arguments[++i];
    } else if (!strcmp(arguments[i], "--timeout") && i + 1 < count) {
      char *end;
      unsigned long value = strtoul(arguments[++i], &end, 10);
      if (arguments[i][0] < '0' || arguments[i][0] > '9' || *end || value > INT32_MAX) return -1;
      timeout = value;
    } else if (arguments[i][0] == '-') {
      return -1;
    } else {
      paths++;
    }
  }
  report_to(stdout);
  sigaction(SIGALRM, &(struct sigaction){ .sa_handler = time_out }, NULL);
  unsigned broken = paths ? 0 : add_path(".", 1);
  for (int i = 0; i < count; i++) {
    if (!strcmp(arguments[i], "--filter") || !strcmp(arguments[i], "--timeout")) i++;
    else if (arguments[i][0] != '-') broken += add_path(arguments[i], 1);
  }
  for (size_t i = 0; i < suite_count; i++) {
    run_suite(&suites[i]);
    release_program(&suites[i].program);
    free(suites[i].path);
  }
  free(suites);
  unsigned total = passed + failed + skipped + pending + known;
  if (!total && !broken) {
    printf("No tests found\n");
    return 1;
  }
  printf("%s%u passed", total ? "\n" : "", passed);
  summary(failed, "failed");
  summary(known, known == 1 ? "known failure" : "known failures");
  summary(skipped, "skipped");
  summary(pending, "todo");
  summary(ignored, "not run because of .only");
  summary(broken, broken == 1 ? "file with errors" : "files with errors");
  putchar('\n');
  if (ci && only) printf("Remove .only before publishing the tests\n");
  return failed || broken || (ci && only);
}
