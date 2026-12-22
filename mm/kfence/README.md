# mm/kfence

Kernel electric fence: a sample of allocations each placed alone on its own page, so an out-of-bounds write lands on a guard page and is reported at once instead of corrupting a neighbour. Linux keeps it in `linux-7.3.10/mm/kfence/`; nothing here yet.
