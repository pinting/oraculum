.PHONY: build test lint

build:
	@cargo build --release --locked -p wasm

test:
	@cargo test --release --locked -p wasm

lint:
	@cargo clippy --locked -p wasm --all-targets --no-deps -- -D warnings
	@cargo fmt -p wasm --check
