.PHONY: build test lint

build:
	@cargo build --release --locked -p bashp

test:
	@cargo test --release --locked -p bashp

lint:
	@cargo clippy --locked -p bashp --all-targets --no-deps -- -D warnings
	@cargo fmt -p bashp --check
