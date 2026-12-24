# wasm

This crate runs SQL and Bash in the browser. Build and serve the demo from the root of the repository:

```bash
rustup target add wasm32-unknown-unknown
make docs
python3 -m http.server --directory docs
```

`make test` runs the tests.
