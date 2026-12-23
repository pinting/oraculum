include ../versions.mk

.PHONY: build test lint

build:
	@cargo build --release --locked -p warden --features "$(WARDEN_FEATURES)"

test:
	@cargo test --release --locked -p warden --features "$(WARDEN_FEATURES)"

lint:
	@cargo clippy --locked -p warden --all-targets --no-deps -- -D warnings
	@cargo fmt -p warden --check
