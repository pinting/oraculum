# The whole repository from its top. Each project has a Makefile of its own for
# working on it alone.
#
#     make build     warden, the command line everything is reached through
#     make test      every test suite
#     make lint      clippy and rustfmt
#     make docs      the playground, into docs/
#
# The playground is a page and the files next to it, so any web server will do:
# `python3 -m http.server --directory docs`, for one.

include versions.mk

SHELL       := $(BASH)
.SHELLFLAGS := -euo pipefail -c
.ONESHELL:

PROJECTS := common sqlp bashp warden wasm

# GitHub Pages serves this as the site root when the repository publishes from
# the /docs folder, so committing it is publishing it. index.html is written by
# hand; everything in dist is made here.
DOCS := docs
DIST := $(DOCS)/dist

TARGET  := wasm32-unknown-unknown
TOOLS   := target/tools
BINDGEN := $(TOOLS)/bin/wasm-bindgen

.PHONY: build test lint docs toolchain

.DEFAULT_GOAL := build

build: toolchain
	@$(MAKE) --no-print-directory -C warden build
	echo "target/release/warden --help"

test: toolchain
	@$(MAKE) --no-print-directory -C kernel test
	for PROJECT in $(PROJECTS); do
		$(MAKE) --no-print-directory -C "$$PROJECT" test
	done

lint: toolchain
	@for PROJECT in $(PROJECTS); do
		$(MAKE) --no-print-directory -C "$$PROJECT" lint
	done

toolchain:
	@command -v cargo > /dev/null || { echo "Error: Rust is not installed, see https://rustup.rs"; exit 1; }

	FOUND=$$(rustc --version | cut -d' ' -f2)

	if [ "$$FOUND" != "$(RUST_VERSION)" ]; then
		echo "Warning: rustc is $$FOUND, and this was last built with $(RUST_VERSION)"
	fi

docs: toolchain
	@if [ ! -d "$$(rustc --print sysroot)/lib/rustlib/$(TARGET)" ]; then
		echo "Error: run 'rustup target add $(TARGET)' first"
		exit 1
	fi

	if [ "$$($(BINDGEN) --version 2>/dev/null || true)" != "wasm-bindgen $(WASM_BINDGEN_VERSION)" ]; then
		echo ">> installing wasm-bindgen $(WASM_BINDGEN_VERSION) into $(TOOLS)/"
		cargo install -q wasm-bindgen-cli --version $(WASM_BINDGEN_VERSION) --locked --root $(TOOLS)
	fi

	echo ">> compiling the engines"

	cargo build --profile wasm --locked -p wasm --target $(TARGET)

	mkdir -p $(DIST)

	$(BINDGEN) target/$(TARGET)/wasm/wasm.wasm \
		--target web --no-typescript --remove-name-section --out-dir $(DIST)

	cp vocabulary.tiktoken sqlp/schema.sql $(DIST)/
	cp wasm/samples/bash.json wasm/samples/texts.json $(DIST)/

	# Jekyll would otherwise run over the site on publish, and it drops files
	# whose names begin with an underscore.
	touch $(DOCS)/.nojekyll

	echo
	echo "$(DOCS)/ is the site - commit it and GitHub Pages serves it:"
	du -b $(DOCS)/index.html $(DIST)/* | awk '{printf "  %-40s %10s\n", $$2, $$1}'
	echo
	echo "locally: python3 -m http.server --directory $(DOCS)"
