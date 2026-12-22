# kernel/futex

Futexes: the wait and wake a thread library builds its locks on, which is what makes a lock in a program cost a system call only when it is contended. Linux keeps this in `linux-7.3.10/kernel/futex/`.
