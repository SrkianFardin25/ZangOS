What belongs here: the Rust support layer: what a Rust module is allowed to call into the kernel, and the helpers that make it safe.

Linux keeps this in `linux-7.3.10/rust/`: `Makefile`, `exports.c`, `ffi.rs`, `build_error.rs`, `compiler_builtins.rs`, and the `kernel/`, `macros/`, `helpers/` and `bindings/` folders.

Nothing is here yet.
