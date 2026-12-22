What belongs here: the debugger hooks that live in the kernel itself - the
breakpoint and single-step core, and the remote debug stub.

Linux keeps this in `linux-7.3.10/kernel/debug/`: `debug_core.c`,
`debug_core.h`, `gdbstub.c`.

Nothing is here yet: this kernel has no in-kernel debugger.
