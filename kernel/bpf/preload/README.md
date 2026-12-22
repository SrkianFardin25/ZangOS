What belongs here: the small user-space loader that runs before the BPF preload program, and the iterators it walks.

Linux keeps this in `linux-7.3.10/kernel/bpf/preload/` (`iterators/`), loaded from `kernel/bpf/preload/bpf_preload_kern.c`.

Nothing is here yet: this kernel has no BPF support.
