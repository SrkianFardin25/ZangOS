What belongs here: the vDSO: kernel code mapped into every program so a few calls need no privilege switch.

Linux keeps this in `linux-7.3.10/arch/x86/entry/vdso/`: `extable.c`, `extable.h`, `vdso32-setup.c`, `vma.c`.

Nothing is here yet.
