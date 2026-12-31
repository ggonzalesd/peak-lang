#include "std/std.h"
#include <math.h>

#define ONE(name, function) \
  static Number call_##name(const Number *arguments) { \
    return (Number){ .real = function(arguments[0].real) }; \
  }
#define TWO(name, function) \
  static Number call_##name(const Number *arguments) { \
    return (Number){ .real = function(arguments[0].real, arguments[1].real) }; \
  }

ONE(sqrt, sqrt)
ONE(cbrt, cbrt)
ONE(exp, exp)
ONE(ln, log)
ONE(log2, log2)
ONE(log10, log10)
ONE(sin, sin)
ONE(cos, cos)
ONE(tan, tan)
ONE(asin, asin)
ONE(acos, acos)
ONE(atan, atan)
ONE(floor, floor)
ONE(ceil, ceil)
ONE(trunc, trunc)
ONE(round, round)
TWO(pow, pow)
TWO(hypot, hypot)
TWO(atan2, atan2)

const Native math_natives[] = {
  { "std/math.sqrt", F64, { F64 }, call_sqrt },
  { "std/math.cbrt", F64, { F64 }, call_cbrt },
  { "std/math.exp", F64, { F64 }, call_exp },
  { "std/math.ln", F64, { F64 }, call_ln },
  { "std/math.log2", F64, { F64 }, call_log2 },
  { "std/math.log10", F64, { F64 }, call_log10 },
  { "std/math.sin", F64, { F64 }, call_sin },
  { "std/math.cos", F64, { F64 }, call_cos },
  { "std/math.tan", F64, { F64 }, call_tan },
  { "std/math.asin", F64, { F64 }, call_asin },
  { "std/math.acos", F64, { F64 }, call_acos },
  { "std/math.atan", F64, { F64 }, call_atan },
  { "std/math.floor", F64, { F64 }, call_floor },
  { "std/math.ceil", F64, { F64 }, call_ceil },
  { "std/math.trunc", F64, { F64 }, call_trunc },
  { "std/math.round", F64, { F64 }, call_round },
  { "std/math.pow", F64, { F64, F64 }, call_pow },
  { "std/math.hypot", F64, { F64, F64 }, call_hypot },
  { "std/math.atan2", F64, { F64, F64 }, call_atan2 },
  { 0 },
};
