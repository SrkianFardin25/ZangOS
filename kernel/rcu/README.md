# kernel/rcu

Read-copy-update: readers that never take a lock, and the grace period that decides when the memory a writer replaced can be given back. Linux keeps this in `linux-7.3.10/kernel/rcu/`.
