# kernel/locking

The locks the kernel takes: a spin lock for the short sections that must not be interrupted, and a mutex for the ones that may sleep. Linux keeps this in `linux-7.3.10/kernel/locking/`.
