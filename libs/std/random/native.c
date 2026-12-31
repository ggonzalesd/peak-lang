#define _DEFAULT_SOURCE
#include "std/std.h"
#include <time.h>
#include <unistd.h>
#ifdef __APPLE__
#include <sys/random.h>
#endif

// The arithmetic of SplitMix64 wraps around, which int in Cauce does not do.
static Number call_seed(const Number *arguments) {
  (void)arguments;
  uint64_t seed;
  if (getentropy(&seed, sizeof seed)) seed = (uint64_t)time(NULL) * 1000003u + (uint64_t)getpid();
  return (Number){ .integer = (int64_t)seed };
}

static Number call_advance(const Number *arguments) {
  return (Number){ .integer = (int64_t)((uint64_t)arguments[0].integer + 0x9e3779b97f4a7c15u) };
}

static Number call_mix(const Number *arguments) {
  uint64_t value = (uint64_t)arguments[0].integer;
  value = (value ^ (value >> 30)) * 0xbf58476d1ce4e5b9u;
  value = (value ^ (value >> 27)) * 0x94d049bb133111ebu;
  return (Number){ .integer = (int64_t)(value ^ (value >> 31)) };
}

static Number call_distance(const Number *arguments) {
  return (Number){ .integer = (int64_t)((uint64_t)arguments[1].integer - (uint64_t)arguments[0].integer) };
}

static Number call_move(const Number *arguments) {
  return (Number){ .integer = (int64_t)((uint64_t)arguments[0].integer + (uint64_t)arguments[1].integer) };
}

// The 53 bits that a float holds.
static Number call_unit(const Number *arguments) {
  return (Number){ .real = (double)((uint64_t)arguments[0].integer >> 11) * 0x1p-53 };
}

const Native random_natives[] = {
  { "std/random.seed", U64, { 0 }, call_seed },
  { "std/random.advance", U64, { U64 }, call_advance },
  { "std/random.mix", U64, { U64 }, call_mix },
  { "std/random.distance", U64, { INTEGER, INTEGER }, call_distance },
  { "std/random.move_by", INTEGER, { INTEGER, U64 }, call_move },
  { "std/random.start", U64, { INTEGER }, call_mix },
  { "std/random.unit", F64, { U64 }, call_unit },
  { 0 },
};
