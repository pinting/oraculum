.PHONY: build test lint

build:
	@cargo build --release --locked -p sqlp

test:
	@cargo test --release --locked -p sqlp

lint:
	@cargo clippy --locked -p sqlp --all-targets --no-deps -- -D warnings
	@cargo fmt -p sqlp --check
