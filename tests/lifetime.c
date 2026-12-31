#include "compiler/compiler.h"
#include "runtime/vm.h"
#include <string.h>

// Inspect placement without relying on timings, allocator hooks or opcode
// offsets. Both source and reloaded bytecode must yield the same plan.
static int placement(const char *body, unsigned expected) {
  FILE *source = tmpfile();
  if (!source) return 0;
  fputs("struct P { x: int } ", source);
  fputs(body, source);
  rewind(source);
  Source root = { .file = source, .path = "lifetime.peak" };
  Program program = {0};
  Diagnostic error;
  int ok = compile_source(&root, NULL, &program, &error);
  fclose(source);
  if (!ok) {
    fprintf(stderr, "%s: %s\n", body, error.message);
    return 0;
  }
  FILE *binary = tmpfile();
  if (!binary) return 0;
  for (int pass = 0; pass < 2; pass++) {
    size_t offset;
    // Fake metadata must never survive the verification of an input file.
    if (program.local_sites) memset(program.local_sites, 1, program.length);
    const char *failure = verify(&program, &offset);
    unsigned sites = 0;
    for (size_t i = 0; i < program.length; i++) sites += program.local_sites[i];
    if (!failure && sites == expected) {
      Trace trace;
      failure = run(&program, &trace);
    }
    if (failure || sites != expected) {
      fprintf(stderr, "%s: %s (%u local sites, expected %u)\n", body,
              failure ? failure : "Wrong placement", sites, expected);
      fclose(binary);
      release_program(&program);
      return 0;
    }
    if (!pass) {
      const char *io = save_bytecode(binary, &program);
      rewind(binary);
      if (io || load_bytecode(binary, &program)) {
        fclose(binary);
        release_program(&program);
        return 0;
      }
    }
  }
  fclose(binary);
  release_program(&program);
  return 1;
}

int main(void) {
  if (!placement("let a = P { x: 1 }; let x = a.x;", 1)) return 1;
  if (!placement("let a = P { x: 1 }; let b = move a; let x = b.x;", 1)) return 1;
  if (!placement("let a = P { x: 1 }; if false { let b = a; } let x = a.x;", 0)) return 1;
  if (!placement("let a = P { x: 1 }; let b = move a; let c = Some(b);", 0)) return 1;
  if (!placement("fn make() -> P { let a = P { x: 3 }; return move a; } let p = make(); let n = p.x;", 0)) return 1;
  if (!placement("impl P { fn get(this) -> int { return this.x; } } let p = P { x: 1 }; let get = p.get; let x = get();", 0)) return 1;
  if (!placement("let a = P { x: 1 }; let box = struct { value: a }; let n = box.value.x;", 0)) return 1;
  if (!placement("let a = P { x: 1 }; a.x = 3; let n = a.x;", 0)) return 1;
  if (!placement("for i in 0..5000 { let p = P { x: i }; let n = p.x; continue; }", 1)) return 1;
  return 0;
}
