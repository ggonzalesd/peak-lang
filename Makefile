export CARGO_TARGET_DIR = build/cargo
CARGO = cargo
RELEASE = --release --offline -p peak-cli

.PHONY: build check lint unit errors editors test

build:
	$(CARGO) build $(RELEASE)
	@cp build/cargo/release/peak build/peak.new && mv build/peak.new build/peak

check: build
	@set -e; for script in $$(find examples -name '*.peak'); do ./build/peak check $$script; ./build/peak fmt --check $$script; done; \
	for module in libs/std/*/index.peak; do ./build/peak fmt --check $$module; done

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
	./build/peak test --ci tests libs examples
	sh tests/run.sh
	sh tests/packages.sh
	sh tests/github.sh
	sh tests/neovim.sh
	sh tests/grammar.sh
