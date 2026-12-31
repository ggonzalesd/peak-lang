CFLAGS = -std=c11 -Wall -Wextra -Werror -O2
CPPFLAGS += -Ipackages -Ilibs -Ibuild
COMPILER = $(addprefix packages/compiler/, source.c modules.c lexer.c parser.c check.c generate.c)
STD_MODULES = math
STD = libs/std/std.c $(STD_MODULES:%=libs/std/%/native.c)
SOURCES = apps/cauce/main.c apps/cauce/files.c apps/cauce/test.c apps/cauce/diagnostics.c $(COMPILER) packages/formatter/formatter.c \
          packages/bytecode/program.c packages/bytecode/number.c packages/bytecode/text.c packages/bytecode/list.c \
          packages/bytecode/verify.c packages/runtime/vm.c $(STD)
OBJECTS = $(SOURCES:%.c=build/%.o)

.PHONY: test check

build/cauce: $(OBJECTS)
	gcc $(CFLAGS) $^ -o $@ -lm

build/%.o: %.c
	@mkdir -p $(@D)
	gcc $(CPPFLAGS) $(CFLAGS) -MMD -MP -c $< -o $@

# The source of a std module as a C string, one literal per line.
build/std/%.inc: libs/std/%/index.cau
	@mkdir -p $(@D)
	sed 's/\\/\\\\/g; s/"/\\"/g; s/^/"/; s/$$/\\n"/' $< > $@

build/libs/std/std.o: $(STD_MODULES:%=build/std/%.inc)

check: build/cauce
	@set -e; for script in examples/*.cau; do echo "check $$script"; ./build/cauce check $$script; done

build/diagnostics-test: build/tests/diagnostics.o build/packages/bytecode/program.o $(COMPILER:%.c=build/%.o) $(STD:%.c=build/%.o) build/packages/bytecode/number.o build/packages/bytecode/text.o \
                        build/packages/bytecode/list.o
	gcc $(CFLAGS) $^ -o $@ -lm

build/lifetime-test: build/tests/lifetime.o $(COMPILER:%.c=build/%.o) $(STD:%.c=build/%.o) build/packages/bytecode/program.o \
                     build/packages/bytecode/number.o build/packages/bytecode/text.o \
                     build/packages/bytecode/list.o build/packages/bytecode/verify.o build/packages/runtime/vm.o
	gcc $(CFLAGS) $^ -o $@ -lm

test: check build/diagnostics-test build/lifetime-test
	./build/lifetime-test
	./build/diagnostics-test
	./build/cauce test --ci tests libs
	sh tests/run.sh

-include $(OBJECTS:.o=.d) build/tests/diagnostics.d build/tests/lifetime.d
