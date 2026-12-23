.PHONY: build test lint

build:
	@cargo build --release --locked -p bash

test:
	@cargo test --release --locked -p bash

lint:
	@cargo clippy --locked -p bash --all-targets --no-deps -- -D warnings
	@cargo fmt -p bash --check
