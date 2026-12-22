What belongs here: kernel coverage - the gcov format writers the compiler
calls into.

Linux keeps this in `linux-7.3.10/kernel/gcov/`: `base.c`, `gcc_base.c`,
`gcc_4_7.c`, `clang.c`, `fs.c`, `gcov.h`.

Nothing is here yet: this kernel is not built with coverage.
