# Part I: Getting oriented {.part}

# What ZangOS is

ZangOS is an operating system kernel written from scratch in Rust. It boots on a 64-bit PC, runs programs in user mode, and aims at one thing in particular: **a real Linux program should run on it without being rebuilt**. Linux 7.3.10 is the reference for behaviour. None of its code is used.

Three ideas explain most of the decisions in the code:

1. **Linux is the specification, not the source.** System call numbers, structure layouts and error codes match Linux, because programs depend on them. The implementation is our own.
2. **Nothing counts until a test shows it.** `./x test` boots the system in QEMU, presses keys and reads what the kernel prints. A feature without a boot session is not finished.
3. **Simple first.** Many parts are the smallest version that works: four processes, a flat file table, one fixed block of memory per program. This makes the kernel readable, and it also sets the limits you will run into.

## What works today

| Area | State |
| --- | --- |
| Boot | BIOS, from a raw disk image, into 64-bit long mode |
| Programs | static 64-bit Linux ELF binaries, including busybox and its shell |
| Processes | `fork`, `execve`, `wait4`, preemption at 100 Hz, four at a time |
| Files | a small writable filesystem with directories, symlinks and rename |
| Terminal | 80x25 text, line editing, Ctrl-C, Ctrl-Z and `fg` |
| Pipes and signals | shell pipelines, interrupt and stop, program-installed handlers |

## What does not exist yet

Dynamic linking, networking, graphics, file permissions, UEFI boot, more than one CPU, and any architecture other than x86-64. Part IV describes how each could be built.

> **How to read this manual.** Parts I to III describe code that exists, read at commit `d43bf4f` on 2026-12-22. Part IV is design: chapters there are marked PLANNED, and nothing in them is in the repository yet. The project moves quickly, so when this manual and the code disagree, trust the code.

# Quick start

## Tools

| Tool | Why |
| --- | --- |
| `rustup` with stable Rust | the kernel builds for `x86_64-unknown-none`, which distribution packages of Rust often leave out |
| `qemu-system-x86_64` | runs the system |
| `python3` | builds the disk image and runs the tests |

```sh
sudo apt install rustup qemu-system-x86
rustup toolchain install stable --target x86_64-unknown-none \
    --component rustfmt,clippy
```

On Debian and Kali, installing `rustup` removes the packaged `rustc` and `cargo`; rustup supplies both commands instead.

## Build and boot

```sh
cd ~/ZangOs
./x run
```

The first build downloads a pinned busybox binary and checks its SHA-256. A QEMU window opens, and the serial log appears in your terminal. Wait for `ZANGOS-READY`, click in the QEMU window, and press **q** for a shell:

```sh
ls /
cat /docs/readme.txt
echo hello > /note.txt
cat /note.txt | wc
```

> **One program per boot.** The key menu starts a program and never comes back. When that program ends, and nothing else can run, the kernel halts. Start QEMU again to try another key. In practice, use the shell and run everything from there.

## The x script

| Command | What it does |
| --- | --- |
| `./x build` | compiles the kernel only |
| `./x image` | kernel, test programs, busybox, then `zangos.img` |
| `./x run` | builds the image and opens QEMU |
| `./x test` | builds the image and runs every boot session |
| `./x fmt` | formats the code; add `--check` to only check |
| `./x clippy` | lints, with warnings as errors |
| `./x clean` | removes build output, the image and `artifacts/` |

# The source tree

Folders carry the names Linux uses, so knowledge of one tree helps in the other. Many top-level folders (`net/`, `ipc/`, `security/`, `sound/` and others) hold only a `.gitkeep`: they mark where code will go.

| Path | What lives there |
| --- | --- |
| `main.rs` | the crate root; it only declares the modules |
| `init/mod.rs` | `kmain`, the first Rust code, and the key menu |
| `arch/x86_64/boot/boot.s` | boot sector, second stage, entry to long mode |
| `arch/x86_64/entry/` | entering and leaving user mode, the `syscall` instruction |
| `arch/x86_64/include/` | system call numbers and the saved register `Context` |
| `arch/x86_64/kernel/` | GDT, interrupts, interrupt controller, timer, keyboard, initial stack |
| `arch/x86_64/mm/paging.rs` | address spaces and the frame allocator |
| `kernel/syscall.rs` | every system call; the largest file, about 1,700 lines |
| `kernel/process.rs` | the process table, `fork`, `wait`, `exit` |
| `kernel/sched/core.rs` | who runs next, blocking, sleeping, waking |
| `kernel/time/` | `nanosleep` and the clock |
| `fs/mod.rs`, `fs/binfmt_elf.rs` | the filesystem and the program loader |
| `drivers/` | ATA disk, serial port, text screen, terminal |
| `user/` | our own test programs, built as Linux binaries |
| `scripts/` | image builder, boot test, busybox download, tree check |

**The rule about `arch/`:** assembly and machine registers belong there. Drivers reach hardware ports through `arch::port::Port`. If generic code needs something from the machine, add a function to `arch/` and call it. `Documentation/arch-porting.md` lists that whole interface.

## Where to start reading

Read in this order: `init/mod.rs`, then `dispatch` in `kernel/syscall.rs`, then `kernel/process.rs`, then `kernel/sched/core.rs`. After those four you can follow almost anything else.

# Project rules

`AGENTS.md` is the contract, and `CONTRIBUTING.md` is the practical guide to sending a change. The parts that affect you every day:

- **Our own code only.** No vendored code, and nothing pasted from a blog, a textbook or another kernel. Read Linux to learn what an interface does; do not translate its C into Rust.
- **No GPL dependencies.** The project is MIT licensed, and the kernel has no dependencies at all today. A new one needs a reason in the commit message.
- **Every claim is proved by `./x test`.** A change in behaviour comes with a check that fails without it, and the pull request shows the failing run.
- **Changes reach `main` through a branch and a pull request** with a green `verify` check.
- **One piece of work per commit.** The message says what changed and why. For a bug, it says what was wrong. No tool names and no co-author lines.
- **Honest status.** `README.md` says what works, `PROGRESS.md` says what each milestone proved, `ROADMAP.md` says what is next.

> **Before you start:** `CONTRIBUTING.md` lists what is open to work on and what is not, because someone is already changing it. For anything else, open an issue first. You commit as yourself, from your own account.
