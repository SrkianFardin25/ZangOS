What belongs here: the in-kernel BPF runtime - the verifier, the maps, the
program types and the helpers they call.

Linux keeps this in `linux-7.3.10/kernel/bpf/`: `verifier.c`, `syscall.c`,
`arraymap.c`, `hashtab.c`, `bpf_iter.c` and the per-program-type files.

Nothing is here yet: this kernel has no BPF support.
