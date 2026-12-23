# Every version this repository pins, in one file, so that a build that works
# today works in ten years. Nothing is fetched from a network without a version
# next to it.
#
# All of them are `?=`, so the environment wins:
#
#     RUST_VERSION=1.99.0 make docs

# Checked, not installed. Cargo.lock pins the dependency graph, which is the
# half that drifts, so a mismatched rustc gets a warning rather than a refusal.
RUST_VERSION              ?= 1.98.1

# Writes the JavaScript around the compiled engine. It has to be the version
# wasm/Cargo.toml asks for, to the last digit.
WASM_BINDGEN_VERSION      ?= 0.2.130

# What llama.cpp is compiled for, on top of the processor: cuda, vulkan or
# metal.
WARDEN_FEATURES           ?=

# make runs SHELL directly and will not search PATH for it.
BASH                      ?= $(shell command -v bash 2>/dev/null || echo /bin/bash)
