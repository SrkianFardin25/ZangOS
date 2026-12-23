What belongs here: the initramfs: the cpio list and the generator that packs one into the kernel image.

Linux keeps this in `linux-7.3.10/usr/`: `gen_init_cpio.c`, `gen_initramfs.sh`, `initramfs_data.S`, `default_cpio_list`, `Kconfig`, `Makefile`, and the `dummy-include/` and `include/` headers its build needs.

Nothing is here yet, and this kernel does not build an initramfs: `ROADMAP.md` M3 records that none was needed, because the filesystem on the disk holds the programs.
