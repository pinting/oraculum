.PHONY: build test lint

build:
	@cargo build --release --locked -p common --features testing

test:
	@cargo test --release --locked -p common --features testing

lint:
	@cargo clippy --locked -p common --all-targets --no-deps -- -D warnings
	@cargo fmt -p common --check
