#include "diagnostics.h"
#include "runtime/vm.h"
#include "formatter/formatter.h"
#include <string.h>

enum { FAILURE = 1, USAGE = 2 };

static int report(const char *path, const char *phase, const char *message) {
    fprintf(stderr, "%s: %s: %s\n", path, phase, message);
    return FAILURE;
}

static int save(const char *path, const Program *program) {
    FILE *output = fopen(path, "wb");
    if (!output) return report(path, "I/O", "Cannot open output file");
    const char *error = save_bytecode(output, program);
    if (fclose(output)) error = "Write error";
    return error ? report(path, "I/O", error) : 0;
}

static int format(const char *path, FILE *input, int check) {
    if (fseek(input, 0, SEEK_SET)) return report(path, "I/O", "Cannot rewind source");
    FILE *output = check ? tmpfile() : stdout;
    if (!output) return report(path, "I/O", "Cannot open temporary file");
    const char *error = format_script(input, output);
    if (!error && fflush(output)) error = "Write error";
    if (check) {
        if (!error && (fseek(input, 0, SEEK_SET) || fseek(output, 0, SEEK_SET)))
            error = "Cannot compare formatted source";
        while (!error) {
            int original = fgetc(input);
            int formatted = fgetc(output);
            if (ferror(input) || ferror(output)) error = "Read error";
            else if (original != formatted) error = "Formatting required";
            if (original == EOF) break;
        }
        fclose(output);
    }
    return error ? report(path, "fmt", error) : 0;
}

int main(int argc, char **argv) {
    int check = argc > 1 && !strcmp(argv[1], "check");
    int fmt = argc > 1 && !strcmp(argv[1], "fmt");
    int fmt_check = fmt && argc == 4 && !strcmp(argv[2], "--check");
    int build = !check && !fmt && argc == 4 && !strcmp(argv[2], "-o");
    if ((check && argc != 3) || (fmt && !fmt_check && argc != 3) ||
        (!check && !fmt && argc != 2 && !build)) {
        fprintf(stderr, "Usage: cauce [check] file | cauce source -o output | cauce fmt [--check] file\n");
        return USAGE;
    }
    const char *path = argv[build ? 1 : argc - 1];
    const char *suffix = strrchr(path, '.');
    int binary = suffix && !strcmp(suffix, ".cb");
    if (binary && (build || fmt)) return report(path, "CLI", "Expected source code");
    FILE *input = fopen(path, "rb");
    if (!input) return report(path, "I/O", "Cannot open input file");

    Program program;
    if (binary) {
        const char *error = load_bytecode(input, &program);
        fclose(input);
        if (error) return report(path, "bytecode", error);
    } else {
        Diagnostic error;
        int ok = compile_source(input, path, &program, &error);
        if (ok && fmt) {
            int status = format(path, input, fmt_check);
            fclose(input);
            return status;
        }
        fclose(input);
        if (!ok) {
            report_compile(&error);
            return FAILURE;
        }
    }

    size_t offset;
    const char *error = verify(&program, &offset);
    const char *phase = "verify";
    if (!error && check) return 0;
    if (!error && build) return save(argv[3], &program);
    if (!error) {
        phase = "runtime";
        error = run(&program, &offset);
    }
    if (!error) return 0;
    fprintf(stderr, "%s: %s (byte %zu): %s\n", path, phase, offset, error);
    return FAILURE;
}
