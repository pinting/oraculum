.PHONY: build test benchmark clean

build:
	@cargo build --release --locked -p kernel

test:
	@cargo test --release --locked -p kernel

benchmark:
	@cargo run --release --locked -p kernel --bin benchmark

clean:
	@cargo clean -p kernel
