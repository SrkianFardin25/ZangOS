# Roadmap

Each milestone has an exit condition that can be checked by running a command, so "done" means
something a person can watch happen. PROGRESS.md records what each one actually proved.

## M0 — Foundation — done

The Rust workspace, the `x` runner (`build`, `image`, `run`, `test`, `fmt`, `clippy`), CI on every
push, and the boot test.

**Exit:** `./x test` is green in CI on a clean clone. **Reached 2026-12-20.**

## M1 — Boot and a key — done

A bootable image: the BIOS loads sector 0, that sector loads the kernel, the second stage enters
64-bit long mode with identity page tables, and the kernel writes its name to the screen and the
serial port and reads a key from the PS/2 keyboard.

**Exit:** `./x test` boots the image in QEMU, sees the banner, types a key, and sees the kernel
report it. **Reached 2026-12-20.**

## M2 — Interrupts and our own clock — done

The IDT, the 8259 PIC remapped, a timer interrupt on the PIT, and a keyboard interrupt instead of
polling. Fault handlers that report a fault instead of triple-faulting the machine.

**Exit:** the kernel ticks, the boot test sees the tick counter advance, and a deliberate fault is
reported with its vector and error code. **Reached 2026-12-20.**

## M3 — A filesystem and an ELF loader — done

A virtio-blk or ATA driver, a read-only filesystem, an ELF64 loader, and an initramfs.

**Exit:** the kernel loads a program image from disk and jumps to it. **Reached 2026-12-20.** No
initramfs was needed: the filesystem on the disk holds the programs.

## M4 — User mode and the first Linux binary — done

The ring 3 transition, a system-call entry path, and the core system calls a small program needs
(`write`, `exit`, `mmap`, `brk`, `read`, `openat` and their close relatives).

**Exit:** a statically linked Linux `hello` program runs in ring 3 and its output reaches the
console. **Reached 2026-12-20.**

## M5 — Processes and a shell — done

Scheduling, `fork`/`exec`/`wait`, signals, pipes, and enough of a filesystem for a shell and a
handful of coreutils.

**Exit:** a shell runs from disk, in separate processes, over pipes. **Reached 2026-12-21.** The
signals in this milestone are the two the keyboard raises; a handler in a program is not delivered
yet, and README.md says so.

## M6 — Dynamic binaries

A dynamic linker, shared library loading, and enough of the system-call surface for glibc.

**Exit:** an unmodified, dynamically linked Linux program runs.

## M7 — Measured against Linux

A benchmark harness that boots both systems on the same machine and publishes boot time and
system-call latency side by side, with the method and the raw numbers in the repository.

**Exit:** published numbers, reproducible from a clean clone.

## Where the work stands area by area

`Documentation/os-map.md` holds the current state of every area: what Linux keeps
there, what we have there, what is missing, the next step and what it depends on,
with the dependency order to work in. This file says what a milestone promises;
the map says what is left inside each one.

## Later

UEFI boot on real hardware, networking, SMP, and anything GUI-shaped.

## Rules we hold ourselves to

- The README and PROGRESS.md say what is true today, including what is broken.
- Every claim about the system is backed by a command someone else can run.
- No Linux source code is copied, translated or linked into this repository.
