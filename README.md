> 💼 **Open to work** · [astameteo@posteo.net](mailto:astameteo@posteo.net) · [CV](https://pinting.github.io/cv)

# oraculum

oraculum restricts a language model to valid SQL or Bash. The model can only use tables, columns, variables and commands that exist.

<p align="center">
  <a href="https://pinting.github.io/oraculum/">
    <img src="preview.png" max-width="1150">
    Click here to open the WASM demo which runs 100% in your browser!
  </a>
</p>

## Setup

You need [Rust](https://rustup.rs), a C++ compiler, CMake and libclang.

```bash
make build
target/release/warden Count all the files in this directory
```

`make test` runs the tests and `make docs` builds the demo.

## License

[GNU Affero General Public License v3.0](LICENSE)
