.PHONY: build test lint

build:
	@cargo build --release --locked -p sql

test:
	@cargo test --release --locked -p sql

lint:
	@cargo clippy --locked -p sql --all-targets --no-deps -- -D warnings
	@cargo fmt -p sql --check
