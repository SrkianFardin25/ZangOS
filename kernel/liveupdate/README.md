What belongs here: live update - carrying state across a kexec into the next
kernel instead of rebooting from nothing.

Linux keeps this in `linux-7.3.10/kernel/liveupdate/`: `luo_core.c`,
`kexec_handover.c`, `kho_block.c`, `luo_file.c`.

Nothing is here yet: this kernel has no kexec.
