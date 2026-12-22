# ZangOS

[![verify](https://github.com/SrkianFardin25/ZangOS/actions/workflows/verify.yml/badge.svg)](https://github.com/SrkianFardin25/ZangOS/actions/workflows/verify.yml)

ZangOS is our own operating system, written from scratch in Rust. Its compatibility target is the
current Linux stable line, kernel 7.3.10 (released 2026-12-19, per kernel.org): the aim is that real
Linux programs run on ZangOS, and that we can compare it with Linux on boot time and syscall latency
instead of guessing.

(Zang, ज़ंग, is the word for rust. The name is the language, not a claim about the kernel.)

## What "the current Linux stable as the target" means here

- **Linux is the specification, not the source.** The system-call ABI, the userspace contract, the
  ELF and program-loading format, and the behaviour programs expect from a kernel are what we build
  against. The kernel itself is our own design and our own code.
- **No Linux code is copied, translated or linked.** Reading Linux to understand an interface is
  expected. Shipping its code, or a line-by-line Rust transliteration of it, is not what this
  repository is.
- **Compatibility is measured, not asserted.** The same binary behaves the same way, and the
  numbers sit next to Linux's on the same machine.

## Status

What works today, checked on every push by `./x test`:

- The BIOS loads sector 0 at 0x7C00; that sector loads the rest of the kernel image and jumps to it.
- The second stage opens the A20 gate, loads our own GDT, enters 32-bit protected mode, builds
  identity page tables for the first 1 GiB with 2 MiB pages, and enters 64-bit long mode.
- The kernel prints its name on the screen through the VGA text buffer and on the serial port, then
  reads a scancode from the PS/2 keyboard and reports which key it was.
- It installs its own interrupt descriptor table, remaps the 8259 controllers, and runs a 100 Hz
  timer and the keyboard as interrupts, idling with `hlt`.
- A fault (the boot test triggers a breakpoint on purpose) is reported with its vector, error code
  and instruction pointer instead of triple-faulting the machine.
- The primary ATA drive is driven by programmed I/O: the kernel asks it who it is and reads a sector
  by LBA, then checks the sector it gets back.
- A read-only filesystem on the disk (built by `scripts/mkimage.py`) is mounted and its files are
  listed and printed.
- An ELF64 loader reads a program off that filesystem, copies its segments into user memory and
  enters it in ring 3. The program is a real Linux executable, built for Linux with the Linux
  system-call ABI.

What works today, each proved by a boot session: 64 system calls; processes with fork, exec and a
scheduler; a filesystem that can be written (files that grow, directories, `unlink`, `rename`,
symlinks); a console that carries out a line editor's escape sequences; and busybox, whose applets
and `sh` run from the disk.

What is not built yet, and what the tests do not claim:

- **A signal from the keyboard reaches the program in front of the terminal, and nothing else
  does.** Ctrl-C ends it and Ctrl-Z stops it: the line discipline raises those two and the kernel
  acts on them (`drivers/tty/n_tty.rs`). `sigaction` keeps a handler and no signal is delivered to
  it, `rt_sigprocmask` does nothing, and there is no `kill`. There are no process groups or
  sessions either, so `fg`, `bg` and a Ctrl-C that reaches a whole pipeline are not there.
- **A pipeline carries its output, and job control does not exist.** A child counts the pipe ends
  it inherits (`kernel/fork.rs`), so a reader no longer decides the writer is gone too early and the
  `pipeline` session sees the bytes arrive. What is missing is the rest of a shell's job control:
  no process groups, no `tcsetpgrp`, no `&` followed by `fg`.
- **`mmap` reports success without doing what it was asked.** It takes a length and hands back a
  bump-allocated address inside a 2 MiB region (0xA00000..0xC00000). The address, the protection,
  the flags, the descriptor and the offset are ignored, so a program that asks for `MAP_FIXED` or
  for a file mapping is told it worked when it did not.
- UEFI boot, dynamic binaries (there is no `ld.so`), networking, permissions (a file has no mode and
  no owner yet), and any architecture other than x86-64.

## Verify it yourself

```sh
./x test
```

That builds the kernel, packs it into a bootable disk image, boots the image in QEMU, waits for the
banner on the serial port, waits for the timer to reach 200 ticks, types `z` (the kernel must report
the key) and `f` (the kernel must report the fault), and fails otherwise. The serial log and a
screenshot of the screen are left in `artifacts/`.

Needs `rustup` (the toolchain is pinned in `rust-toolchain.toml`) and `qemu-system-x86_64`.

## Run it on your own machine

Every green run of the verify workflow leaves the bootable disk image as a download. Open the
newest run under the Actions tab, scroll to the bottom of the run page, and download
`zangos-boot-image` from the Artifacts box. The zip holds one file, `zangos.img`, a raw disk image
that boots on a BIOS, so any virtual machine can start it.

VirtualBox: New, type "Other", version "Other/Unknown (64-bit)", then choose "Do not add a virtual
hard disk". Open Settings, Storage, add a hard disk under the IDE controller and pick
`zangos.img`. Start the machine.

VMware: create a custom virtual machine, choose "I will install the operating system later", then
edit the settings and add the image as an IDE hard disk.

QEMU: `qemu-system-x86_64 -drive format=raw,file=zangos.img`

What should come up, line by line: `ZangOS 0.1`, then `booted from the BIOS into 64-bit long mode`,
the interrupt table, the timer, the disk and its model, the files on the disk, the GDT line, and
`ZANGOS-READY`. After that a tick line every second.

Four keys do something:

| key | what happens |
| --- | --- |
| `z` | the kernel reports the key and its scancode |
| `u` | a program the kernel places itself runs in ring 3 and prints a line |
| `e` | the ELF loader reads `/hello` off the disk, a real Linux binary, and runs it in ring 3 |
| `f` | the kernel raises a breakpoint, so the fault path reports it and stops |

## Target

| | |
| --- | --- |
| Reference kernel | Linux 7.3.10, the current stable (per kernel.org at the time of writing); the tree under `arch/` follows its `arch/x86/` layout |
| Language | Rust, `no_std` |
| Architecture | x86-64 first. Other architectures are out of scope for now |
| Boot | BIOS from a disk image today; UEFI on real hardware is the next boot target |
| First proof | a statically linked Linux binary runs in ring 3 |

## Not goals, for now

- A GUI, display server or desktop toolkit
- Windows or Android applications
- Being a Linux distribution, or shipping Linux code
- Supporting more than one architecture

## Layout

- `main.rs` — the crate root: it declares the parts below, so `mod fs;` means the top-level `fs/`
- `init/` — the startup code: what runs first once the machine is in long mode
- `arch/` — the machine: boot assembly, tables and traps, page tables, the system-call entry
- `kernel/` — the processes and the system calls they make
- `fs/` — the filesystem on the disk and the programs loaded out of it
- `mm/` — memory as the system sees it
- `drivers/` — the terminal, the disk, the serial port and the text screen
- `lib/` — small helpers: printing a line, and what the parts share
- `include/` — declarations more than one part needs
- `kernel/linker.ld` — the layout: boot sector at 0x7C00, second stage at 0x7E00, kernel after it
- `scripts/mkimage.py` — turns the linked kernel into a bootable disk image
- `scripts/boot-test.py` — boots the image in QEMU and checks what it does
- `x` — `build`, `image`, `run`, `test`, `fmt`, `clippy`, `clean`
- `Documentation/` — notes that are not a milestone: `arch-porting.md` says what a second
  architecture has to implement, `where-code-goes.md` says where new code belongs,
  `os-map.md` maps every area of the system to where it stands and what is missing
- `PROGRESS.md` — what each milestone proved and how

## License

MIT. See [LICENSE](LICENSE).
