CFLAGS = -std=c11 -Wall -Wextra -Werror -O2
CPPFLAGS += -Ipackages
SOURCES = apps/cauce/main.c packages/compiler/source.c packages/compiler/script.c \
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

test: check
	sh tests/run.sh

-include $(OBJECTS:.o=.d)
