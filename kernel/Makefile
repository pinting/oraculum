.PHONY: build test benchmark clean

build:
	@cargo build --release --locked -p kernel

test:
	@cargo test --release --locked -p kernel

# make benchmark MODEL=/path/to/model.gguf
benchmark:
	@cargo run --release --locked -p kernel --example benchmark -- "$(abspath $(MODEL))"

clean:
	@cargo clean -p kernel
