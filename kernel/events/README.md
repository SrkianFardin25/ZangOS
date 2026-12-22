What belongs here: the events layer behind perf - counters, breakpoints,
callchains and the ring buffer they write into.

Linux keeps this in `linux-7.3.10/kernel/events/`: `core.c`, `ring_buffer.c`,
`hw_breakpoint.c`, `callchain.c`, `uprobes.c`.

Nothing is here yet: this kernel has no perf events.
