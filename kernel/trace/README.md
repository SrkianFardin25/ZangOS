What belongs here: tracing - ftrace, the function graph, tracepoints, probes
and the ring buffer they write into.

Linux keeps it in `linux-7.3.10/kernel/trace/`: `ftrace.c`, `trace.c`,
`ring_buffer.c`, `trace_events.c`, `fprobe.c`, `bpf_trace.c`.

Nothing is here yet: this kernel prints to the serial port and has no tracing.
