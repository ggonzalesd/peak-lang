CFLAGS = -std=c11 -Wall -Wextra -Werror -O2
CPPFLAGS += -Ipackages
COMPILER = packages/compiler/source.c packages/compiler/script.c packages/compiler/lexer.c
SOURCES = apps/cauce/main.c apps/cauce/diagnostics.c $(COMPILER) packages/formatter/formatter.c \
          packages/bytecode/program.c packages/bytecode/verify.c packages/runtime/vm.c
OBJECTS = $(SOURCES:%.c=build/%.o)

.PHONY: test check

build/cauce: $(OBJECTS)
	gcc $(CFLAGS) $^ -o $@

build/%.o: %.c
	@mkdir -p $(@D)
	gcc $(CPPFLAGS) $(CFLAGS) -MMD -MP -c $< -o $@

check: build/cauce
	./build/cauce check examples/example.cau
	./build/cauce check examples/greeting.cau
	./build/cauce check examples/branches.cau
	./build/cauce check examples/loops.cau
	./build/cauce check examples/labels.cau
	./build/cauce check examples/enums.cau
	./build/cauce check examples/results.cau
	./build/cauce check examples/account.cau
	./build/cauce check examples/shared.cau
	./build/cauce check examples/move.cau

build/diagnostics-test: build/tests/diagnostics.o $(COMPILER:%.c=build/%.o)
	gcc $(CFLAGS) $^ -o $@

build/lifetime-test: build/tests/lifetime.o $(COMPILER:%.c=build/%.o) build/packages/bytecode/program.o \
                     build/packages/bytecode/verify.o build/packages/runtime/vm.o
	gcc $(CFLAGS) $^ -o $@

test: check build/diagnostics-test build/lifetime-test
	./build/lifetime-test
	./build/diagnostics-test
	sh tests/run.sh

-include $(OBJECTS:.o=.d) build/tests/diagnostics.d build/tests/lifetime.d
