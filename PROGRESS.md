# Progress

Each entry says what was proven and the command that proves it. Anything not listed here does not
work yet.

## 2026-12-21 — what does not work, said plainly

A review of the code found three places where the kernel reports success and does not do the work,
and one test that was too easy to pass. They are listed here before they are fixed, because a claim
that is not true is worse than a gap that is written down.

- `sigaction` keeps a handler only for the first seven signals (`kernel/process.rs`, the `signal >=
  8` return) and still answers 0; `rt_sigprocmask` answers 0 and does nothing (`kernel/syscall.rs`);
  nothing raises a signal. Ctrl-C and Ctrl-Z with `fg` were claimed in the README and are not there.
- A pipe counts its ends when it is made (`pipe`) and when one is closed (`close`), but not when a
  child inherits one across `fork`, so the count reaches zero while an end is still open. `ls /docs
  | cat` runs both programs, prints nothing, and both exit 0.
- `mmap` uses the length and nothing else: the address, the protection, the flags, the descriptor and
  the offset are ignored, and the call reports success. The region it hands out is 2 MiB
  (0xA00000..0xC00000), and memory is never given back.
- The `interactive` session typed `ls /docs | cat` but only looked for `EXEC: bin/cat`, so the
  pipeline's output was never checked.

## 2026-12-21 — M6b, busybox applets run

Three of busybox's own applets run against this kernel: echo, ls and cat.

- A program is started with arguments, so busybox can be started as an applet and not only as
  itself.
- The calls those applets asked for are answered: `stat`/`lstat`/`fstatat`, `openat`, `getcwd`,
  `clock_gettime`, `gettimeofday`, `munmap` (nothing to do, memory is never given back yet),
  `sendfile`, `writev` and `fcntl`.
- A path is read as the C string it is, up to its zero byte. The dispatcher was reading the third
  argument as a length, which is the buffer for `stat` and the mode for `open`, so busybox asked
  about a path made of garbage; and `sendfile` takes its length in the fourth register, which was
  not read at all, so `cat` copied nothing and exited quietly.

Proven by: `./x test` (the `applet`, `applets` and `cat` sessions run busybox echo, ls /docs and cat
on a file in a directory; the log must show their output after the key was typed, and must not
contain a line saying a call was unknown or a file was missing).

Not built yet: a program cannot be given arguments through `execve`, so an applet cannot start
another one; `cat` on a file with no name to it does not read standard input; and nothing reads the
keyboard from a program yet, which is what a shell needs.

## 2026-12-21 — M6a, a real busybox runs

The first program here that is not ours: static busybox 1.35.0, built against musl, 1.1 MB, fetched
by `scripts/fetch-busybox.py` from a pinned URL and checked against its sha256 so a change upstream
fails the build instead of quietly changing the test.

- The loader's 4 MiB buffer and the 8 MiB window were the two things standing in the way; both are
  in place, and the binary's segments (0x400000 and 0x711fe0) fit inside the window.
- A program is now started with a real stack: argc, argv, an empty environment and the auxiliary
  vector a C library reads (AT_PHDR, AT_PHENT, AT_PHNUM, AT_PAGESZ, AT_ENTRY, AT_RANDOM, AT_EXECFN
  and the ids), with the stack pointer on a 16-byte boundary as the ABI says. Before this, argc was
  zero and argv was null, and busybox died on its first dereference.
- `arch_prctl` sets and reads the FS base, which is where a static musl program keeps its thread
  pointer. Answering it without doing anything sent the first thread-local access to address zero.
- A page fault now reports the address it was about, not only the instruction pointer.

Proven by: `./x test` (the `busybox` session types `y`; `/busybox` prints its version banner and the
list of applets it carries, then exits cleanly with `exit_group(0)`).

Not built yet: busybox runs with no arguments, so it prints its applet list rather than running an
applet; nothing passes arguments to a program yet.

## 2026-12-21 — M5b, listing a directory

A program can read a directory as a list, the way Linux does.

- `getdents64` (217) fills a buffer with records shaped like Linux's: inode, offset, record length,
  type and the name. The open file's offset is the cursor, so a second call carries on where the
  first stopped, and a record that does not fit in the space left is not consumed.
- Only a directory can be listed; a file gives `ENOTDIR`.

Proven by: `./x test` (the `ls` session types `l`; `/ls` opens `/docs`, lists one entry named
`readme.txt`, then lists `/` and counts its thirteen).

Not built yet: nothing creates or removes an entry, so the listing never changes; the inode number
is the entry's index and nothing else; and there is no `stat` on a directory yet.

## 2026-12-21 — M5a, room for a real program

A program the size of a static busybox can be loaded now.

- The loader's file buffer was 16 KiB. It is 4 MiB, which is well past a static busybox.
- A process window was 6 MiB at 0x400000 with the program in the first 2 MiB. It is 8 MiB: the
  program and its stack take 0x400000..0x800000, the heap 0x800000..0xA00000 and the mmap region
  0xA00000..0xC00000. Frames now start at 12 MiB, above the range a window occupies, so the kernel
  can still reach a window by its physical address.

Proven by: `./x test` (the `big` session types `b`; `/big` is a 256 KiB binary whose data has to
arrive intact, and the `syscalls` session still reports the moved heap and mmap addresses).

Not built yet: the loader still copies the whole file into the kernel before placing it, so a
program bigger than 4 MiB will not load, and a window is still fixed at 8 MiB.

## 2026-12-21 — M4b, directories

The filesystem has directories, and a path walks through them.

- A directory entry grows to 32 bytes: name, first sector, size, the directory it lives in
  (`0xFFFFFFFF` is the top) and its kind. The image builder writes a `/docs` directory holding
  `readme.txt`.
- `resolve` splits a path on `/` and walks one directory at a time, so `open("/docs/readme.txt")`
  finds a file that is not at the top. A name that is not in a directory is not found, rather than
  being looked for elsewhere.
- The kernel's own listing prints full paths and marks a directory as one.

Proven by: `./x test` (the `dirs` session types `d`; `/dirs` opens `/docs/readme.txt` by path,
prints what it read, and checks that `/docs/nothing.txt` is refused).

Not built yet: creating a directory or a file at run time, removing entries, and reading a
directory as a list from a program (`getdents`).

## 2026-12-21 — M3c, the timer takes the machine back

A program that never waits and never exits still gives up the machine.

- The timer interrupt now reaches the scheduler with the registers the program was interrupted at.
  On every tick that caught ring 3, the kernel saves that context into the process, picks the next
  slot that can run (in use, not ended, not waiting in `wait4`), switches address space and resumes
  it. A process that ends with nobody waiting for it hands the machine to the next runnable one
  instead of stopping the system.
- Nothing is preempted inside the kernel: system calls run with interrupts off, so a switch never
  happens halfway through one.

Proven by: `./x test` (the `sched` session types `s`; `/sched` forks a child that prints in a tight
loop and never yields, and a second child that prints once. The test requires both `sched: A` and
`sched: B`, so the second child can only have run because the timer took the machine from the
first).

Not built yet: priority or fairness beyond plain round robin, sleeping processes, and more than
four processes at once.

## 2026-12-21 — M3b, fork and wait

A program can copy itself and wait for the copy.

- The system-call entry stub now saves the whole register set in the layout the kernel keeps per
  process, and `resume_user` puts it back. `fork` (57) builds a new address space, copies the
  caller's 6 MiB window into it, copies the registers, and returns the new pid in the parent and
  zero in the child.
- `wait4` (61) writes the child's status into the parent's memory and returns its pid. The kernel
  switches between them: the parent gives the machine up in `wait4`, and the child gives it back
  when it exits. This is cooperative switching, not a scheduler yet.

Proven by: `./x test` (the `fork` session types `k` and requires `FORK: 1 forked 2`,
`child: running`, `SYSCALL: exit(7) from ring 3` and `parent: child exited with 7`).

Not built yet: preemption, `execve` in the child, per-process open files and heap.

## 2026-12-21 — M3a, an address space per process

Each process has its own page tables, so a program can run at the address it was linked at without
owning that address in the kernel.

- The kernel keeps the first 64 MiB mapped straight through. A process gets a 6 MiB window mapped
  at 0x400000, covering the program, its heap and its mmap region, so two programs can both think
  they live at 4 MiB.
- The ELF loader copies segments into the window's physical memory, and `execve` loads into the
  space the machine is already running in.
- The boot sector loads 200 sectors now and the filesystem starts at LBA 201, so the kernel has
  room to grow instead of being silently truncated.

Proven by: `./x test` (ring3, elf, syscalls, exec and fault sessions).

## 2026-12-20 — M0, foundation

The Rust workspace, the `x` runner, the CI workflow and the boot test are in place.

Proven by: `./x fmt --check`, `./x clippy`, `./x test` in CI on every push.

## 2026-12-20 — M2f, the ELF loader

The kernel loads a real 64-bit ELF executable off the disk, copies its segments to the addresses it
was linked at, and jumps to its entry point in ring 3. The program in `user/hello.rs` is built for
Linux with the Linux system-call ABI and no libc; the same file runs on Linux and on ZangOS.

- The boot test types `e`; the kernel loads `/hello` from the filesystem and enters ring 3 at its
  entry point. The program's line comes out through the `write` system call.

Proven by: `./x test` (requires `ELF: loaded /hello`, `hello from a Linux binary` and
`SYSCALL: exit(0) from ring 3`).

## 2026-12-20 — M2e, ring 3

Our own GDT with a task state segment, a user-accessible region at 4 MiB, and a program running in
ring 3 that calls the kernel through `int 0x80` with the Linux system-call numbers (`write` is 1,
`exit` is 60).

- The boot test types `u`; the kernel enters ring 3, the program prints its line through the
  `write` system call, and `exit` ends it. The fault check moved to a second boot session, because
  each of the two ends the machine differently.

Proven by: `./x test` (requires `hello from ring 3` and `SYSCALL: exit(0) from ring 3`, and in the
second session `FAULT: breakpoint (vector 3`).

## 2026-12-20 — M2d, a filesystem

A read-only filesystem on the disk: one superblock sector (`ZFS1`, a file count, then a 24-byte
entry per file) followed by the file data. The image builder writes it; the kernel mounts it and
reads the files with the ATA driver.

- On boot the kernel lists the files and prints the contents of each one.

Proven by: `./x test` (requires `FS: 2 files on the disk` and
`FS: hello.txt 18 bytes: hello from ZangOS`).

## 2026-12-20 — M2c, the disk

The primary ATA drive answers identify and reads a sector by LBA through programmed I/O.

- On boot the kernel prints the drive's model string and reads sector 0, the boot sector, back from
  the disk: the signature at offset 510 has to be 55aa and the first bytes have to be the ones the
  boot sector starts with.

Proven by: `./x test` (requires `DISK: sector 0 read, signature 55aa at 510`).

## 2026-12-20 — M2b, the timer and hardware interrupts

The two 8259 controllers are remapped to vectors 32..47, the PIT ticks 100 times a second, and the
keyboard arrives as an interrupt instead of being polled. The kernel idles with `hlt` and wakes on
the timer or a key.

- The boot test waits for `TICKS: 200`, then types `z` (the kernel reports the key) and `f` (the
  kernel raises a breakpoint and the fault path reports it).

Proven by: `./x test` (requires `TICKS: 200`, `KEY: z`, `FAULT: breakpoint (vector 3`).

## 2026-12-20 — M2a, the IDT and the fault path

Every exception vector has its own stub and one common handler, so a fault is reported instead of
triple-faulting the machine. The table holds 32 exception vectors; the hardware interrupt vectors
come with the timer.

- The boot test types `f` after `z`. The kernel answers with `int3`, and the fault path prints the
  vector, the error code and the faulting instruction pointer before halting.

Proven by: `./x test` (requires `FAULT: breakpoint (vector 3` on the serial port).

## 2026-12-20 — M1, boot and a key

The kernel boots on the bare machine and reads the keyboard.

- The BIOS loads sector 0 at 0x7C00. That sector loads the rest of the image to 0x7E00 and jumps
  there.
- The second stage opens the A20 gate, loads our own GDT, enters 32-bit protected mode, builds
  identity page tables for the first 1 GiB with 2 MiB pages, and enters 64-bit long mode.
- The kernel prints `ZangOS 0.1` and two more lines to the VGA text buffer and to COM1, then polls
  the PS/2 keyboard and reports each key it reads.
- The boot test types `z` through the QEMU monitor and requires `KEY: z (scancode 0x2c)` on the
  serial port before it passes.

Proven by: `./x test`.

Not built yet: UEFI boot, interrupts, the disk driver, the filesystem, the ELF loader, user mode,
system calls, processes.
