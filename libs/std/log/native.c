#define _DEFAULT_SOURCE
#include "std/std.h"
#include <stdlib.h>
#include <string.h>
#include <time.h>

// Milliseconds since 1970.
static Number call_now(const Number *arguments) {
  (void)arguments;
  struct timespec now;
  if (!timespec_get(&now, TIME_UTC)) return (Number){ .integer = 0 };
  return (Number){ .integer = (int64_t)now.tv_sec * 1000 + now.tv_nsec / 1000000 };
}

// The local time of day in seconds.
static Number call_time_of_day(const Number *arguments) {
  time_t seconds = (time_t)(arguments[0].integer / 1000);
  struct tm local;
  if (!localtime_r(&seconds, &local)) return (Number){ .integer = 0 };
  return (Number){ .integer = local.tm_hour * 3600 + local.tm_min * 60 + local.tm_sec };
}

// The position in the names, the default if it is not set and -1 if unknown.
static int64_t choice(const char *variable, const char *const *names, int64_t otherwise) {
  const char *value = getenv(variable);
  if (!value || !*value) return otherwise;
  for (int64_t i = 0; names[i]; i++)
    if (!strcmp(names[i], value)) return i;
  return -1;
}

static Number call_chosen_level(const Number *arguments) {
  static const char *const names[] = { "debug", "info", "warn", "error", "off", NULL };
  (void)arguments;
  return (Number){ .integer = choice("CAUCE_LOG", names, 1) };
}

static Number call_chosen_format(const Number *arguments) {
  static const char *const names[] = { "text", "json", NULL };
  (void)arguments;
  return (Number){ .integer = choice("CAUCE_LOG_FORMAT", names, 0) };
}

const Native log_natives[] = {
  { "std/log.now", INTEGER, { 0 }, call_now },
  { "std/log.time_of_day", INTEGER, { INTEGER }, call_time_of_day },
  { "std/log.chosen_level", INTEGER, { 0 }, call_chosen_level },
  { "std/log.chosen_format", INTEGER, { 0 }, call_chosen_format },
  { 0 },
};
