What belongs here: the data-race detector - watching memory accesses and
reporting two that raced without a barrier between them.

Linux keeps this in `linux-7.3.10/kernel/kcsan/`: `core.c`, `report.c`,
`encoding.h`, `kcsan.h`, `selftest.c`.

Nothing is here yet: this kernel has no data-race detector.
