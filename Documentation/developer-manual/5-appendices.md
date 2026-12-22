# Appendices {.part}

# System calls today

The dispatcher answers these. "Partial" means it returns something useful but ignores part of what Linux specifies.

| Group | Calls | State |
| --- | --- | --- |
| Files | `read` `write` `open` `close` `lseek` `writev` `sendfile` | work; `open` honours only `O_CREAT` and `O_TRUNC` |
| | `openat` `newfstatat` `mkdirat` `unlinkat` `renameat` `renameat2` | partial: the directory descriptor is ignored |
| | `stat` `lstat` `fstat` | partial: no owner and no real mode |
| | `access` `faccessat` `faccessat2` | partial: says whether the file is there; there are no permissions to check |
| Directories | `getdents64` `mkdir` `rmdir` `unlink` `rename` `symlink` `readlink` `getcwd` `chdir` | work |
| Descriptors | `pipe` `pipe2` `dup2` `fcntl` `poll` `ioctl` | partial: `pipe2` ignores flags, `ioctl` is terminal only |
| Memory | `brk` | works within 2 MiB |
| | `mmap` | partial: private anonymous memory only, at an address the kernel picks; anything else returns `ENOSYS` |
| | `munmap` | returns success and does nothing |
| Processes | `fork` `execve` `wait4` `exit` `getpid` | work, within the limits described |
| | `exit_group` `gettid` `set_tid_address` | a process has one thread, so these match `exit` and `getpid` |
| | `getppid` | works; 0 for the first process |
| Groups | `setpgid` `getpgrp` `getpgid` `getsid` | partial: one group per process |
| Signals | `rt_sigaction` `rt_sigreturn` | work for signals 1 to 7 |
| | `kill` | `SIGCONT` only |
| | `rt_sigprocmask` | partial: the mask is kept but not applied |
| Time | `nanosleep` `clock_gettime` `gettimeofday` | 10 ms steps, counted from boot |
| Identity | `getuid` `getgid` `geteuid` `getegid` | always 1000 |
| | `setuid` `setgid` `seteuid` `setegid` | succeed for 1000, `EPERM` for anything else |
| Machine | `uname` `arch_prctl` `set_robust_list` | `arch_prctl` handles the FS base only |

# Boot menu keys

| Key | Runs | Key | Runs |
| --- | --- | --- | --- |
| `a` | `/grow`, files that grow | `n` | `sh -c "ls /docs"` |
| `b` | `/big`, a large binary | `o` | busybox `echo` |
| `c` | `/chain`, `execve` | `p` | `/probe`, basic calls |
| `d` | `/dirs`, directories | `q` | **the interactive shell** |
| `e` | `/hello` | `r` | `cat` on the keyboard |
| `f` | a deliberate fault | `s` | `/sched`, preemption |
| `g` | `/signals`, a handler | `t` | `/sleepy`, sleeping |
| `h` | `/plain`, no handler | `u` | the built-in ring 3 program |
| `i` | busybox `cat` on a file | `v` | `/tty`, what stdin is |
| `j` | `/dup`, descriptor copies | `w` | `/writer`, writing files |
| `k` | `/forker`, `fork` and `wait4` | `x` | busybox `ls /docs` |
| `l` | `/ls`, our own `ls` | `y` | busybox with no arguments |
| `m` | busybox started as `ls` | `z` | only reports the key |

# Limits and constants

| Limit | Value | Where |
| --- | --- | --- |
| Kernel image | 200 sectors, 102,400 bytes | `boot.s`, `mkimage.py` |
| Processes | 4 | `MAX`, `kernel/process.rs` |
| Descriptors per process | 16; 0 to 2 are never handed out by `open` | `MAX_FDS`, `kernel/syscall.rs` |
| Pipes | 8, holding up to 4,095 bytes each | `PIPE_COUNT`, `PIPE_SIZE` |
| Program window | 8 MiB at `0x400000` | `WINDOW`, `paging.rs` |
| Heap, `mmap` | 2 MiB each | `kernel/syscall.rs` |
| Process memory | 24 MiB to 120 MiB | `FRAME_START`, `FRAME_END` |
| Kernel stack for system calls | 64 KiB, shared | `kernel/linker.ld` |
| Kernel stack for interrupts | 16 KiB for each process | `KERNEL_STACK_BYTES`, `kernel/process.rs` |
| Files and directories | 48 | `MAX_FILES`, `fs/mod.rs` |
| File name | 15 characters | `NAME_SIZE` |
| Program header table | 2,048 bytes | `load`, `fs/binfmt_elf.rs` |
| Arguments | 8, of up to 63 bytes | `execve`, `stack.rs` |
| Input line | 256 bytes | `LINE_MAX`, `console.rs` |
| Timer | 100 Hz | `timer.rs` |

# Glossary

| Term | Meaning |
| --- | --- |
| ABI | the binary contract between programs and the kernel: numbers, registers, layouts |
| Auxiliary vector | facts the kernel leaves on a new program's stack for its C library |
| BAR | a PCI register that says where a device's memory or ports are |
| Copy-on-write | sharing a page until someone writes to it, then copying |
| Demand paging | giving a page memory only when it is first touched |
| ELF | the file format of Linux programs and libraries |
| Frame | 4 KiB of physical memory |
| GDT, IDT | CPU tables for segments and privilege, and for interrupts |
| Identity mapping | virtual address equals physical address |
| LBA | a sector's number on a disk, counted from 0 |
| MMIO | device registers that appear as memory |
| Page | 4 KiB of virtual memory, mapped to a frame |
| PIC, PIT | the old PC interrupt controller and timer chips |
| Pitch | bytes from one row of pixels to the next |
| Ring 0, ring 3 | kernel mode and user mode |
| TLB | the CPU's cache of page-table entries |
| Triple fault | a fault while handling a fault while handling a fault; the machine resets |
| TSS | the CPU structure that holds the kernel stack for entries from ring 3 |

# Further reading

Use these to learn what hardware and interfaces do. Do not copy code from them.

- **Intel 64 and IA-32 Software Developer's Manual, volume 3:** paging, interrupts, `syscall`, privilege.
- **System V ABI, AMD64 supplement:** the initial stack, registers and calling convention.
- **ELF specification** and `man 5 elf`: program headers and `PT_INTERP`.
- **Linux man-pages, section 2:** what each system call must return.
- **Intel 8254x software developer's manual:** the e1000 card.
- **RFC 826, 791, 792, 768, 9293:** ARP, IPv4, ICMP, UDP and TCP.
- **VESA BIOS Extension 3.0:** graphics modes.
- **UEFI specification:** boot services and the memory map.
- **OSDev wiki:** a good overview of almost every topic here. Check its details against the primary documents.
