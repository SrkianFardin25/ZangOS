# mm/kmsan

Kernel memory sanitizer: shadow that tracks which bytes were written before they were read, so a use of uninitialised memory is reported where it happens. Linux keeps it in `linux-7.3.10/mm/kmsan/`; nothing here yet.
