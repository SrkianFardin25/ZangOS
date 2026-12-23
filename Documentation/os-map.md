# The map: Linux area by area, and where ZangOS stands

Two sources, both read at the time of writing:

- Linux side: the pinned tarball `linux-7.3.10.tar.xz`. Counts are **files**
  under that path in `tar -tJf` (96,108 files in the whole tree), and folder
  counts come from `scripts/tree-check.py --summary` (6,286 folders).
- Our side: `git ls-files` at `472b4f7` (255 tracked files, 79 of them `.rs`).

Status is one of `done (basic)`, `partial`, `not started`. "done (basic)" means
the area works in QEMU for the case the boot test proves, not that it matches
Linux.

---

## 1. Boot and entry

- **Linux:** `arch/x86/boot/` 82 files, `arch/x86/kernel/head64.c`,
  `init/main.c` (`init/` 17 files).
- **Ours:** `arch/x86/boot/boot.s`, `arch/x86/boot/mod.rs`, `init/mod.rs`.
- **Status:** done (basic). BIOS loads the image, the second stage enters long
  mode with identity tables, Rust takes over and prints `ZANGOS-READY`.
- **Missing:** no EFI stub, no compressed kernel, no `e820` memory map (we
  assume the machine), no initramfs, no command line.
- **Next step:** read the BIOS `e820` map in `arch/x86/boot/mod.rs` and print
  it. Done = the boot-test log shows the real RAM regions of the QEMU machine.
- **Depends on:** nothing.

## 2. arch-CPU: GDT, IDT, interrupts, exceptions

- **Linux:** `arch/x86/kernel/` 269 files (GDT, IDT, traps, TSS),
  `arch/x86/entry/` 51 files.
- **Ours:** `arch/x86/kernel/gdt.rs`, `arch/x86/kernel/interrupts.rs`,
  `arch/x86/kernel/pic.rs`, `arch/x86/include/context.rs`.
- **Status:** done (basic). Own GDT and TSS, IDT with stubs for every vector,
  one common fault handler that prints registers and dies instead of
  triple-faulting.
- **Missing:** no IST stack for double fault or NMI, no APIC, no exception
  table for user-copy fixups, only the page fault path is decoded in detail.
- **Next step:** give `#DF` and `#NMI` their own IST stacks. Done = a forced
  double fault prints its own message and halts cleanly.
- **Depends on:** boot/entry.

## 3. Timer and timekeeping

- **Linux:** `kernel/time/` 45 files, plus the clock source under
  `arch/x86/kernel/`.
- **Ours:** `arch/x86/kernel/timer.rs`, `kernel/time/timekeeping.rs`,
  `kernel/time/nanosleep.rs`, `kernel/time/mod.rs`.
- **Status:** done (basic). PIT at 100 Hz, a tick counter, `nanosleep` and the
  clock syscalls built on it.
- **Missing:** no TSC or HPET, no wall clock (no RTC read), no time namespace,
  no high-resolution timers, timers are only a wake list checked on the tick.
- **Next step:** read the CMOS RTC once at boot so `gettimeofday` returns a real
  date. Done = a boot session prints the host's date from inside the guest.
- **Depends on:** arch-CPU (IRQ 0).

## 4. System-call entry

- **Linux:** `arch/x86/entry/` 51 files (`entry_64.S`, `syscall_64.tbl`),
  `arch/x86/entry/syscalls/` with 423 entries in `syscall_64.tbl`.
- **Ours:** `arch/x86/entry/syscall.rs`, `arch/x86/entry/usermode.rs`,
  `kernel/syscall.rs`.
- **Status:** done (basic). `syscall` instruction into ring 0, one dispatch
  table, 57 calls answered.
- **Missing:** no `sysret` fast path, no argument validation pass, no
  `ptrace`/`seccomp` hooks, no 32-bit `int 0x80` ABI.
- **Next step:** split `kernel/syscall.rs` (1461 lines) by Linux file, as
  `Documentation/where-code-goes.md` requires. Done = every call lives in the
  file Linux keeps it in, `tree-check --strict` wrong place 0.
- **Depends on:** arch-CPU, memory.

## 5. Block and character drivers

- **Linux:** `drivers/ata/` 141, `drivers/block/` 110, `drivers/tty/` 228,
  `drivers/char/` 216, `drivers/video/` 535, `drivers/input/` 480 files.
- **Ours:** `drivers/ata/disk.rs`, `drivers/tty/n_tty.rs`,
  `drivers/tty/serial/port.rs`, `drivers/tty/vt/console.rs`,
  `drivers/video/console/vga.rs`, `drivers/input/keyboard/atkbd.rs`.
- **Status:** partial. ATA PIO read of the disk image, polled 16550 serial, VGA
  text, PS/2 keyboard through IRQ 1.
- **Missing:** no write path to the disk, no DMA, no interrupts from ATA, no
  serial interrupt (the line is only drained when a program reads), no
  framebuffer, no USB.
- **Next step:** drain the serial line from the timer interrupt and size the
  line buffer like Linux (`N_TTY_BUF_SIZE` 4096,
  `drivers/tty/n_tty.c:59`). Done = the `symlink` session survives 10 rounds of
  4 parallel runs with 0 failures (bug 95).
- **Depends on:** arch-CPU, memory.

## 6. VFS and filesystem

- **Linux:** `fs/` 2,354 files, 98 folders.
- **Ours:** `fs/mod.rs`, `fs/superblock.rs`, `fs/inode.rs`, `fs/file.rs`,
  `fs/select.rs`, `fs/ioctl.rs`, `fs/fs_struct.rs`, `fs/exec.rs`,
  `fs/binfmt_elf.rs`.
- **Status:** partial. One read-mostly filesystem built into the image:
  lookup, directories, symlinks, `stat`, `getdents64`, `mkdir`, `rmdir`,
  `unlink`, `rename`, pipes and the terminal as files.
- **Missing:** nothing is written back to the disk (writes live in RAM), no
  permissions, no file locking, no inotify, no mount, no page cache, no
  journal.
- **Next step:** make the image writable: a block layer with a write path and a
  superblock that marks the disk dirty. Done = a boot session writes a file,
  reboots, and reads the same bytes back.
- **Depends on:** block drivers, memory.

## 7. Processes: fork, exec, exit, wait

- **Linux:** `kernel/fork.c`, `kernel/exit.c`, `fs/exec.c` (inside `kernel/`
  746 and `fs/` 2,354 files).
- **Ours:** `kernel/fork.rs`, `kernel/exit.rs`, `kernel/process.rs`,
  `fs/exec.rs`, `fs/binfmt_elf.rs`.
- **Status:** done (basic). A process table, fork copying the address space,
  execve building a fresh space and entering ring 3, exit with a status, wait
  reaping it.
- **Missing:** no copy-on-write, no threads (`clone`), no `vfork`, no zombies
  reparented to init, no `execve` shebang scripts, no process groups or
  sessions.
- **Next step:** process groups and sessions (`setpgid`, `setsid`) so a
  terminal can signal a job. Done = `^C` kills the whole pipeline, not just the
  first child.
- **Depends on:** memory, scheduling, arch-CPU.

## 8. Signals

- **Linux:** `kernel/signal.c` and the signal parts of `arch/x86/kernel/`.
- **Ours:** `kernel/signal.rs`.
- **Status:** partial. SIGINT from `^C` and SIGSTOP from `^Z` end or stop the
  program in front of the terminal; a fault kills with 139.
- **Missing:** no handlers in user space (`sigaction`), no `kill`, no masks, no
  `SIGCHLD`, no `sigreturn`, no job-control signals to a group.
- **Next step:** deliver `SIGCHLD` to the parent on exit and let a program
  install a handler. Done = a boot session where the child exits and the parent
  runs its handler.
- **Depends on:** process, scheduling.

## 9. IPC, basic: pipes, redirection, job control

- **Linux:** `fs/pipe.c`, `fs/fcntl.c`; job control in `kernel/exit.c` and the
  tty layer.
- **Ours:** `kernel/syscall.rs` (`pipe`, `pipe2`, `dup`, `dup2`), `fs/file.rs`.
- **Status:** partial. Pipes exist and `dup2` redirection works.
- **Missing:** no foreground/background jobs, no `tcsetpgrp`, no `&`, no
  `SIGTSTP`/`SIGCONT` pair for `fg`/`bg`.
- **Next step:** the terminal's foreground process group. Done = `sleepy &`
  then `fg` works in the boot test.
- **Depends on:** signals, process.

## 10. Userspace: BusyBox and the shell

- **Linux:** not a kernel directory; the programs are BusyBox and the shell.
- **Ours:** `user/` 30 programs (`hello`, `probe`, `chain`, `forker`, `sched`,
  `writer`, `dirs`, `big`, `ls`, `signals`, `plain`, `dup`, `tty`, `grow`,
  `sleepy`, `access`, `usercopy`, `writev`, `chmod`, `priority`, `waitq`,
  `stopkill`, `forkround`, `demand`, `cowfork`, `frames`, `guard`, `protect`,
  `stackalign`, `guardstack`), plus BusyBox `ash` from `scripts/fetch-busybox.py`.
- **Status:** partial. BusyBox `ash` runs as `/busybox`, and nine commands are
  reachable through `/bin/*` symlinks: `ls`, `cat`, `echo`, `mkdir`, `rmdir`,
  `rm`, `mv`, `wc`, `ln`.
- **Missing:** no libc, no `PATH` completeness, no `fork`+`exec` pipelines that
  survive load (bug 95), no `vi`, `sed`, `awk` beyond BusyBox basics.
- **Next step:** keep the shell usable under load: bug 95 first, then a session
  that runs a three-stage pipeline. Done = `cat /motd.txt | wc -c` prints 59
  with 0 failures over 10 rounds.
- **Depends on:** process, signals, IPC basic, syscalls completeness.

## 11. Panic and the fault path

- **Linux:** `kernel/panic.c`, `arch/x86/kernel/dumpstack.c`.
- **Ours:** `kernel/panic.rs`, `arch/x86/kernel/interrupts.rs`.
- **Status:** done (basic). A panic prints the message, the last syscall, the
  open files and the registers, then halts.
- **Missing:** no backtrace (no unwind tables), no `BUG()`/`WARN()` split, no
  kexec or crash dump.
- **Next step:** a stack walk from `rbp` in the fault dump. Done = a page fault
  prints the call chain, not just the last call number.
- **Depends on:** arch-CPU.

## 12. Build and CI

- **Linux:** `Makefile`, `scripts/` 722 files, `Kconfig`.
- **Ours:** `x` (build/run/check), `scripts/mkimage.py`,
  `scripts/fetch-busybox.py`, `scripts/boot-test.py`,
  `scripts/tree-check.py`, `scripts/repro-fork.py`,
  `.github/workflows/verify.yml`, `.github/workflows/repro-fork.yml`.
- **Status:** done (basic). One command builds the kernel and the image, the
  boot test drives QEMU over the serial line, CI runs it on every push.
- **Missing:** no test sharding (the suite is serial and slow) and no coverage.
  Serial logs are uploaded: `./x test` writes `artifacts/<session>-serial.log`
  and `verify.yml` uploads `artifacts/` with `if: always()`, so a red run has
  its logs attached. A rerun replaces the previous attempt's logs, so a red
  job's serial has to be saved before the rerun, not after it.
- **Repeated runs (2026-12-23):** `./x test --repeat N` runs each chosen session
  N times, and `--only a,b,c` chooses them. Every push runs the seven sessions
  that have been flaky or that measure timing (`protect`, `priority`,
  `forkround`, `waitq`, `stopkill`, `sched`, `sleepy`) three times, which costs
  about two minutes; `nightly.yml` runs the whole suite three times, about
  thirteen minutes. A session that fails one run in ten passes a suite that
  runs once, which is how `protect` failed on main twice while passing 75 runs
  in a row locally.
- **Next step:** shard the suite, which is serial and slow.
- **Depends on:** nothing (cross-cutting).

## 13. Memory: allocator, paging, faults, mmap/brk

- **Linux:** `mm/` 206 files, 7 folders, `arch/x86/mm/` 44 files.
- **Ours:** `mm/page_alloc.rs`, `mm/mmap.rs`, `arch/x86/mm/paging.rs`,
  `kernel/syscall.rs` (`brk`, `mmap`, `munmap`).
- **Status:** partial. A frame allocator with a count of owners per frame,
  per-process page tables built at exec, pages of a program's window mapped
  when the program touches them (the fault path maps the page and runs the
  instruction again), a fork that shares its parent's pages until one of them
  writes (the writer gets a copy, and the last owner gets the page back), a
  heap that grows with `brk`, a bump region for `mmap`, a frame per page taken
  when the page is first touched (so a copy of a process costs its page tables
  and nothing else, proven by the `frames` session), and `mprotect` over a
  range, with the protection a page carries through a fork and a copy (proven
  by the `protect` session), and a guard page below the stack, so a stack that
  grows without end faults at its own edge (proven by the `guardstack` session).
- **Missing:** no swap, no page cache, no accounting, no `PROT_NONE` (a
  protection the kernel cannot honour is refused rather than pretended). A
  write past the end of the window is already refused, because the memory above
  it is the kernel's and carries no user bit (proven by the `guard` session).
- **Fixed 2026-12-23: the stack had no floor.** The stack starts at `0x7FF000`
  and grows down; the program's text is at `0x400000`, and every page between
  them was mapped on first touch, so an endless recursion wrote the whole 4 MiB
  over the program's own code and only then died, running what the stack had
  left there (`rsp 0x400010`, faulting address `0x26` - a number the stack
  wrote). The heap was never the risk it was written up as: it starts at
  `0x800000`, above the stack, so the two grow apart. One page at `0x5FF000` is
  now never mapped (`arch/x86/mm/paging.rs`, `STACK_GUARD`), so the stack meets
  a fault at the edge of its own space; the `guardstack` session proves it -
  fault at `0x5ffff8`, `PROCESS: 2 ended with 139`, and the fault dump reads a
  zero for the page instead of faulting a second time inside the kernel.
- **Next step:** deliver `SIGCHLD` to the parent on exit, so a shell can be told
  about a child without waiting for it (area 8's neighbour on the exit path).
- **Depends on:** arch-CPU, boot/entry.

## 14. Scheduling

- **Linux:** `kernel/sched/` 54 files, 30 folders.
- **Ours:** `kernel/sched/core.rs`, `kernel/sched/mod.rs`.
- **Status:** partial. Fair scheduling over the process table: every process has
  a nice value and a weight, the time it uses is charged to a running total by
  weight (`calc_delta_fair`), and the runnable process with the smallest total
  runs next. The timer preempts a ring-3 program, `wake_due` ends sleeps, and
  `nice`/`getpriority`/`setpriority` (34, 140, 141) change a priority.
- **Missing:** no per-CPU run queues, no load balancing, no real-time classes,
  no idle task accounting. There is a wait queue now (`kernel/sched/wait.rs`):
  a pipe write wakes one reader, the one that has been waiting longest, and a
  signal wakes every waiter.
- **Next step:** a per-CPU run queue, so the choice of who runs next does not
  walk one table of four slots. Done = a session where two processors each run
  their own process without the other's slot being considered.
- **Depends on:** process, timer.

## 15. System-call completeness

- **Linux:** 423 entries in `arch/x86/entry/syscalls/syscall_64.tbl`.
- **Ours:** 57 dispatch arms in `kernel/syscall.rs`.
- **Status:** partial, 57 of 423 (13%).
- **Missing:** the calls BusyBox and coreutils still need: `statfs`, `splice`,
  `utimensat`, `readlinkat` corner cases,
  `getdents` variants, `waitid`, `prlimit64`, `arch_prctl` beyond `FS`.
- **Next step:** add the calls the next BusyBox applet fails on, one applet at
  a time, each with a boot-test line. Done = `busybox --list` runs every applet
  we claim without `ENOSYS`.
- **Depends on:** VFS/FS, memory, process.

## 16. Permissions: chmod, uid/gid

- **Linux:** `fs/open.c`, `fs/stat.c`, `kernel/sys.c`, `fs/namei.c`.
- **Ours:** `fs/inode.rs` (`may`, `set_mode`, `set_owner`), the mode and owner
  on every entry, and `chmod`/`chown` and their relatives in
  `kernel/syscall.rs`.
- **Status:** done for the modes this filesystem holds. Every entry carries a
  mode and an owner, `open`/`execve`/`access` check them the way
  `generic_permission` does, and `chmod`/`fchmod`/`fchmodat`,
  `chown`/`fchown`/`fchownat` change them. Proven by the `chmod` boot session.
- **Missing:** no ACLs, no setuid/setgid bits taking effect, no capability
  model beyond "uid 0 is root".
- **Next step:** the setuid bit on exec, so a program can run as its owner.
  Done = a boot session where a setuid program reports the owner's uid.
- **Depends on:** VFS/FS, process.

## 17. Networking

- **Linux:** `net/` 1,907 files, `drivers/net/` 6,900 files.
- **Ours:** none.
- **Status:** not started.
- **Missing:** everything: no NIC driver, no `sk_buff` equivalent, no sockets,
  no loopback, no TCP/IP.
- **Next step:** loopback and `socket(AF_INET, SOCK_STREAM)` that returns
  `EAFNOSUPPORT` cleanly first, then a real `127.0.0.1` connect. Done = two
  processes talk over loopback in a boot session.
- **Depends on:** IPC basic, memory, syscalls completeness.

## 18. IPC, advanced: shared memory, message queues, futex

- **Linux:** `ipc/` 13 files, `kernel/futex/`.
- **Ours:** none.
- **Status:** not started.
- **Missing:** `shmget`/`shmat`, `msgget`, POSIX mq, `futex`, `eventfd`,
  `signalfd`, `epoll`.
- **Next step:** `futex` wait/wake, because every threading library needs it.
  Done = two processes hand a lock back and forth in a boot session.
- **Depends on:** scheduling, memory, IPC basic.

## 19. init and services

- **Linux:** `init/` 17 files (`main.c`, `init_task.c`, `do_mounts.c`).
- **Ours:** `init/mod.rs` is kernel startup, not a userspace init.
- **Status:** not started. The kernel runs `/busybox` itself and that is the
  whole userland.
- **Missing:** no PID 1, no `init` process, no reaping of orphans, no service
  manager, no runlevels, no `/etc/inittab`.
- **Next step:** the kernel starts `/init` as PID 1 and only that process
  decides what else runs. Done = a boot session where PID 1 forks a service and
  reaps it.
- **Depends on:** process, signals, VFS/FS.

## 20. ACPI and power

- **Linux:** `drivers/acpi/` 358 files, `kernel/power/` 21 files.
- **Ours:** none.
- **Status:** not started.
- **Missing:** no ACPI table parsing, no `\_S5` shutdown, no reboot, no CPU
  idle states, no suspend.
- **Next step:** parse the RSDP and FADT and implement `reboot(2)` through the
  reset register. Done = a boot session that reboots on command instead of
  hanging.
- **Depends on:** boot/entry, arch-CPU.

## 21. SMP

- **Linux:** `arch/x86/kernel/` SMP files, `kernel/smp.c`.
- **Ours:** none. The kernel runs on one CPU with interrupts disabled inside
  the kernel.
- **Status:** not started.
- **Missing:** AP bring-up (INIT/SIPI), per-CPU data, spinlocks, atomics with
  real memory barriers, IPIs, per-CPU run queues.
- **Next step:** nothing until the single-CPU kernel is safe under load; then
  AP bring-up in `arch/x86/kernel/`. Done = two CPUs print their APIC ids.
- **Depends on:** arch-CPU, scheduling, memory.

## 22. Dynamic linking

- **Linux:** `fs/binfmt_elf.c` (`PT_INTERP`, `load_elf_interp`), `fs/exec.c`.
- **Ours:** `fs/binfmt_elf.rs` loads a static ELF only.
- **Status:** not started. No `PT_INTERP`, no `ld.so`, no shared objects.
- **Missing:** an ELF interpreter, relocations, a PLT/GOT, `mmap` of a file (we
  only map anonymous memory), `dlopen`.
- **Next step:** map a file and honour `PT_INTERP`. Done = a dynamically linked
  hello-world runs in a boot session.
- **Depends on:** VFS/FS, memory, syscalls completeness.

## 23. Debugging and tracing

- **Linux:** `kernel/trace/` 176 files, `kernel/ptrace.c`,
  `arch/x86/kernel/ptrace.c`.
- **Ours:** the fault dump in `arch/x86/kernel/interrupts.rs`, the `LAST`
  syscall record in `kernel/syscall.rs`, and `scripts/boot-test.py` capturing
  the serial line.
- **Status:** partial.
- **Missing:** no `ptrace`, no ftrace or perf, no `printk` levels, no lockdep,
  no serial console log levels, no kernel self-tests beyond the boot sessions.
- **Next step:** a `printk` with levels and a `dmesg` ring buffer readable from
  user space. Done = `dmesg` prints the boot log from inside the guest.
- **Depends on:** arch-CPU, VFS/FS (a file for `dmesg`).

---

## Dependency order

1. boot/entry
2. arch-CPU (GDT, IDT, interrupts, exceptions)
3. timer and timekeeping
4. memory: paging, allocator, faults
5. syscall entry
6. process: fork, exec, exit, wait
7. scheduling
8. block and character drivers
9. VFS and filesystem
10. signals
11. IPC, basic: pipes, redirection, job control
12. userspace: BusyBox and the shell
13. syscall completeness
14. permissions: chmod, uid/gid
15. IPC, advanced: shm, mq, futex
16. dynamic linking
17. init and services
18. networking
19. ACPI and power
20. SMP
21. debugging and tracing

Build and CI is not in the order: it runs beside every step above.
