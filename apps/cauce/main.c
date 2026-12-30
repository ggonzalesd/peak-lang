#include "compiler/compiler.h"
#include "runtime/vm.h"
#include <string.h>

enum { FAILURE = 1, USAGE = 2 };

static int report(const char *path, const char *phase, const char *message) {
    fprintf(stderr, "%s: %s: %s\n", path, phase, message);
    return FAILURE;
}

static int save(const char *path, const Program *program) {
    FILE *output = fopen(path, "wb");
    if (!output) return report(path, "E/S", "No se pudo abrir la salida");
    const char *error = save_bytecode(output, program);
    if (fclose(output)) error = "Error de escritura";
    return error ? report(path, "E/S", error) : 0;
}

int main(int argc, char **argv) {
    int check = argc > 1 && !strcmp(argv[1], "check");
    int build = argc == 4 && !strcmp(argv[2], "-o");
    if (check ? argc != 3 : (argc != 2 && !build)) {
        fprintf(stderr, "Uso: cauce [check] archivo | cauce fuente -o salida\n");
        return USAGE;
    }
    const char *path = argv[check ? 2 : 1];
    const char *suffix = strrchr(path, '.');
    int binary = suffix && !strcmp(suffix, ".cb");
    if (binary && build) return report(path, "CLI", "Se esperaba código fuente");
    FILE *input = fopen(path, "rb");
    if (!input) return report(path, "E/S", "No se pudo abrir la entrada");

    Program program;
    if (binary) {
        const char *error = load_bytecode(input, &program);
        fclose(input);
        if (error) return report(path, "bytecode", error);
    } else {
        Diagnostic error;
        int ok = compile_source(input, path, &program, &error);
        fclose(input);
        if (!ok) {
            fprintf(stderr, "%s", path);
            if (error.line) fprintf(stderr, ":%u", error.line);
            fprintf(stderr, ": compilación: %s\n", error.message);
            return FAILURE;
        }
    }

    size_t offset;
    const char *error = verify(&program, &offset);
    const char *phase = "verificación";
    if (!error && check) return 0;
    if (!error && build) return save(argv[3], &program);
    if (!error) {
        phase = "ejecución";
        error = run(&program, &offset);
    }
    if (!error) return 0;
    fprintf(stderr, "%s: %s (byte %zu): %s\n", path, phase, offset, error);
    return FAILURE;
}
