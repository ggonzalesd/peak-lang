export CARGO_TARGET_DIR = build/cargo
CARGO = cargo
RELEASE = --release --offline -p peak-cli
PROGRAMS = peak peak-runner

.PHONY: build check lint unit errors editors test

build:
	$(CARGO) build $(RELEASE) -p peak-runner
	@for name in $(PROGRAMS); do cp build/cargo/release/$$name build/$$name.new && mv build/$$name.new build/$$name; done

check: build
	./build/peak check examples
	./build/peak check extra
	./build/peak fmt --check examples
	./build/peak fmt --check libs
	./build/peak fmt --check extra
	./build/peak fmt --check tests/language

lint:
	$(CARGO) fmt --all --check
	$(CARGO) clippy --workspace --all-targets --offline -- -D warnings

unit:
	$(CARGO) test --workspace --offline

# With UPDATE=--update it writes the current errors in the files.
errors:
	$(CARGO) run $(RELEASE) --example errors -- $(UPDATE) tests/errors/*.peak*

# The grammar for Neovim and the extension for Zed. INSTALL=--install links it in Zed.
editors:
	sh editors/build.sh $(INSTALL)

test: check lint unit errors
	./build/peak test --ci tests libs extra examples
	sh tests/run.sh
	sh tests/packages.sh
	sh tests/build.sh
	sh tests/github.sh
	sh tests/neovim.sh
	sh tests/grammar.sh
