CFLAGS = -std=c11 -Wall -Wextra -Werror -O2
CPPFLAGS += -Iapps -Ipackages -Ilibs -Ibuild
COMPILER = $(addprefix packages/compiler/, source.c modules.c lexer.c parser.c derive.c check.c generate.c)
PROJECT = $(addprefix packages/project/, sha256.c manifest.c store.c project.c install.c)
STD_MODULES = collections csv data encoding json log math prelude random toml url
STD = libs/std/std.c libs/std/log/native.c libs/std/math/native.c libs/std/random/native.c
SOURCES = apps/peak/main.c apps/peak/files.c apps/peak/test.c apps/peak/help.c apps/peak/diagnostics.c $(COMPILER) packages/formatter/formatter.c $(PROJECT) \
          packages/bytecode/program.c packages/bytecode/number.c packages/bytecode/text.c packages/bytecode/list.c \
          packages/bytecode/verify.c packages/runtime/vm.c $(STD)
OBJECTS = $(SOURCES:%.c=build/%.o)

.PHONY: test check rust rust-test

build/peak: $(OBJECTS)
	gcc $(CFLAGS) $^ -o $@ -lm

build/%.o: %.c
	@mkdir -p $(@D)
	gcc $(CPPFLAGS) $(CFLAGS) -MMD -MP -c $< -o $@

# The source of a std module as a C string, one literal per line.
build/std/%.inc: libs/std/%/index.peak
	@mkdir -p $(@D)
	sed 's/\\/\\\\/g; s/"/\\"/g; s/^/"/; s/$$/\\n"/' $< > $@

build/libs/std/std.o: $(STD_MODULES:%=build/std/%.inc)

check: build/peak
	@set -e; for script in $$(find examples -name '*.peak'); do ./build/peak check $$script; ./build/peak fmt --check $$script; done; \
	for module in libs/std/*/index.peak; do ./build/peak fmt --check $$module; done

COMPILE = $(COMPILER:%.c=build/%.o) $(STD:%.c=build/%.o) $(patsubst %.c,build/%.o,$(filter packages/bytecode/% packages/runtime/%,$(SOURCES)))

build/errors-test: build/tests/errors.o build/apps/peak/files.o $(PROJECT:%.c=build/%.o) $(COMPILE)
	gcc $(CFLAGS) $^ -o $@ -lm

C_TESTS = lifetime diagnostics units bytecode

$(C_TESTS:%=build/%-test): build/%-test: build/tests/%.o $(COMPILE)
	gcc $(CFLAGS) $^ -o $@ -lm

test: check $(C_TESTS:%=build/%-test) build/errors-test
	@set -e; for name in $(C_TESTS); do ./build/$$name-test; done
	./build/errors-test tests/errors/*.peak*
	./build/peak test --ci tests libs examples
	sh tests/run.sh
	sh tests/packages.sh
	sh tests/github.sh

# The Rust that will replace the C. See docs/rust.md.
RUST = build/cargo/release/peak

rust:
	CARGO_TARGET_DIR=build/cargo cargo build --release --offline -p peak-cli

rust-test: rust
	cargo fmt --all --check
	CARGO_TARGET_DIR=build/cargo cargo clippy --workspace --all-targets --offline -- -D warnings
	CARGO_TARGET_DIR=build/cargo cargo test --workspace --offline
	CARGO_TARGET_DIR=build/cargo cargo run --release --offline -p peak-cli --example errors -- tests/errors/*.peak*
	@set -e; for file in $$(find examples -name '*.peak'); do $(RUST) check $$file; $(RUST) fmt --check $$file; done; \
	for module in libs/std/*/index.peak; do $(RUST) fmt --check $$module; done
	$(RUST) test --ci tests libs examples
	PEAK=$(RUST) sh tests/run.sh
	PEAK=$(RUST) sh tests/packages.sh
	PEAK=$(RUST) sh tests/github.sh

-include $(OBJECTS:.o=.d) $(C_TESTS:%=build/tests/%.d) build/tests/errors.d
