# warden

warden is the command line. To build it you need [Rust](https://rustup.rs), a C++ compiler, CMake and libclang.

```bash
make build
make build WARDEN_FEATURES=cuda    # or vulkan or metal
make test
```

The first run asks which model and language to use. `warden setup` changes both later and can turn on running the commands that warden writes. You still have to type `YES` for each one.

```bash
warden Count all the files in this directory
warden --print Count all the files in this directory    # never runs it
warden debug                                            # write it yourself
```
