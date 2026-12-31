#include "std.h"
#include <string.h>

// The build turns each index.peak into a string literal.
static const char collections_source[] =
#include "std/collections.inc"
;

static const char csv_source[] =
#include "std/csv.inc"
;

static const char data_source[] =
#include "std/data.inc"
;

static const char encoding_source[] =
#include "std/encoding.inc"
;

static const char json_source[] =
#include "std/json.inc"
;

static const char log_source[] =
#include "std/log.inc"
;

static const char math_source[] =
#include "std/math.inc"
;

static const char prelude_source[] =
#include "std/prelude.inc"
;

static const char random_source[] =
#include "std/random.inc"
;

static const char toml_source[] =
#include "std/toml.inc"
;

static const char url_source[] =
#include "std/url.inc"
;

static const struct {
  const char *name, *source;
  const Native *natives;
} modules[] = {
  { "std/collections", collections_source, NULL },
  { "std/csv", csv_source, NULL },
  { "std/data", data_source, NULL },
  { "std/encoding", encoding_source, NULL },
  { "std/json", json_source, NULL },
  { "std/log", log_source, log_natives },
  { "std/math", math_source, math_natives },
  { "std/prelude", prelude_source, NULL },
  { "std/random", random_source, random_natives },
  { "std/toml", toml_source, NULL },
  { "std/url", url_source, NULL },
};

enum { MODULES = sizeof modules / sizeof *modules };

const char *std_source(const char *name) {
  for (size_t i = 0; i < MODULES; i++)
    if (!strcmp(modules[i].name, name)) return modules[i].source;
  return NULL;
}

const Native *find_native(const char *name, size_t length) {
  for (size_t i = 0; i < MODULES; i++)
    for (const Native *native = modules[i].natives; native && native->name; native++)
      if (strlen(native->name) == length && !memcmp(native->name, name, length)) return native;
  return NULL;
}
