# Part IV: Where it is going {.part}

# The road ahead

@@PLANNED@@

Everything in this part is design. It says what to build, in what order, how to prove it, and which hardware facts you will need. Code in this part is a sketch and has not been compiled.

@@ROAD@@

The order matters more than the dates. Memory management is in the middle because almost everything after it needs pages that can be mapped one at a time:

| Feature | Needs from memory management |
| --- | --- |
| Dynamic linking | mapping files at chosen addresses with their own protections |
| Networking | mapping the card's registers, which sit far above the memory mapped today |
| Graphics | mapping the framebuffer, and sharing pixel buffers between programs |
| Security | read-only and non-executable pages |

`ROADMAP.md` puts networking and graphics under "Later", and `README.md` lists a GUI as a non-goal for now. The chapters on them show what they would take; they are not a promise that they are next. Open an issue before starting on any of this.

# Room to grow, and a kernel that survives

@@PLANNED@@

## Room to grow

1. Raise the kernel limit to 1,024 sectors ("Common tasks").
2. Move to a second filesystem format, `ZFS2`: names of at least 64 bytes and at least 256 entries. The dynamic linker's name, `ld-musl-x86_64.so.1`, is 19 characters and does not fit today.
3. Teach `mkimage.py` to write `/lib`, and to create nested directories.

An alternative to step 2 is read support for ext2. It is documented, and Linux tools can create and inspect the images. It is more work, but it ends the format changes.

**Prove it:** a session reads a file with a 19-character name from `/lib`, on an image whose kernel is larger than 102,400 bytes.

## A kernel that survives its programs

1. **Check pointers.** Add `user_slice(address, length)` that returns `EFAULT` unless the whole range is inside the program's memory, and use it in every call that takes a pointer. Watch for `address + length` overflowing.
2. **Check ELF files completely before loading.** Validate every segment first; copy second. Return `ENOEXEC` for a bad file.
3. **Kill the program, not the machine.** In `fault_dispatch`, when `frame.cs & 3 == 3`, end the process as if by signal 11 and run something else. A fault in the kernel itself should still halt.
4. **Save floating-point state.** Give each process a 512-byte, 16-byte-aligned area. Use `fxsave64` when it stops running and `fxrstor64` when it starts, and give new processes a clean state.

**Prove it:** one program passes bad pointers to a dozen calls and gets `EFAULT`; another dereferences null and the shell prompt comes back; two programs do floating-point work at the same time and both get the right answer.

# Real memory management

@@PLANNED@@

This is the largest piece. Today a process is one 8 MiB block. The goal is what Linux programs expect: a large, sparse address space where each 4 KiB page has its own permissions and memory is used only where it is needed.

## The three layers

@@MM@@

**Layer 1: physical frames.** Replace the run list in `paging.rs` with an allocator of single 4 KiB frames that keeps a **reference count** for each. A 128 MiB machine has 32,768 frames, so two bytes each costs 64 KiB. Learn how much memory exists from the BIOS memory map (`int 0x15`, `eax = 0xE820`), collected in the second stage before leaving real mode, and never hand out reserved ranges.

**Layer 2: page tables.** Three functions that everything else uses:

```rust
fn map(space: &Space, address: u64, frame: u64, flags: u64) -> Result<(), ()>;
fn unmap(space: &Space, address: u64) -> Option<u64>;   // the frame it held
fn translate(space: &Space, address: u64) -> Option<(u64, u64)>;
```

An address splits into four 9-bit indexes and a 12-bit offset:

| Bits | 47-39 | 38-30 | 29-21 | 20-12 | 11-0 |
| --- | --- | --- | --- | --- | --- |
| Index into | PML4 | PDPT | PD | PT | byte in page |

| Flag | Bit | Meaning |
| --- | --- | --- |
| Present | 0 | the entry is valid |
| Writable | 1 | writes allowed |
| User | 2 | ring 3 may use it; needed at all four levels |
| Accessed, Dirty | 5, 6 | set by the CPU |
| Available | 9 to 11 | ours to use, for example to mark copy-on-write |
| No-execute | 63 | needs `EFER.NXE` (bit 11) turned on first |

After changing an entry in the active space, run `invlpg` on that address, or the CPU may keep using the old one.

**Layer 3: regions.** The page tables say what is mapped *now*. A list of regions per process says what *should* be there:

```rust
struct Region {
    start: u64,        // page aligned
    end: u64,          // exclusive
    protection: u32,   // PROT_READ | PROT_WRITE | PROT_EXEC
    flags: u32,        // MAP_PRIVATE, MAP_SHARED, MAP_ANONYMOUS
    file: Option<FileRange>, // which file, and from what offset
}
```

`mmap` adds a region, `munmap` removes or splits one, `mprotect` splits and changes one. The kernel has no heap, so begin with a fixed array of about 64 regions per process.

## The page fault handler

Vector 14 becomes the heart of the system. `cr2` holds the address:

1. No region covers it: the program gets `SIGSEGV`.
2. The region does not allow this kind of access: `SIGSEGV`.
3. A write to a page marked copy-on-write: if the frame has one owner, make it writable; otherwise copy it, map the copy, and drop one reference.
4. Nothing is mapped yet: take a zeroed frame, fill it from the file if there is one, and map it.

With this in place `fork` becomes cheap. Share every frame, mark writable private pages read-only and copy-on-write in both processes, and raise the counts. Today `fork` copies 8 MiB every time.

> **Two traps.** The kernel ignores read-only pages unless `CR0.WP` (bit 16) is set, and the boot code does not set it. Without it, a system call that writes to a copy-on-write page silently changes both processes. Also, the pointer check must fault pages in, or a valid pointer to an untouched page will look bad.

## Where things should go

Keep the kernel and its direct map where they are, and use the empty space above. The lowest 512 GiB is one PML4 entry; everything above it is free today.

| Range | Use |
| --- | --- |
| `0x400000` upward | fixed-address programs, as now |
| `0x555555554000` area | position-independent programs |
| below `0x7F0000000000` | `mmap` and shared libraries |
| near `0x7FFFFFFFF000` | stack, growing on demand, with a guard page |

One limit remains: a fixed-address program larger than 8 MiB would run into kernel data at 12 MiB. The complete answer is to move the kernel to the top half of the address space, as Linux does. Make that its own milestone, because it touches the boot code, the linker script, and every place that treats a physical address as a pointer.

## Order of work

| Step | Change | Proof |
| --- | --- | --- |
| 1 | frame allocator with counts and the BIOS memory map | allocate everything, free it, and count again |
| 2 | `map`, `unmap`, `translate` | a self-test at boot |
| 3 | regions, with loader, stack, `brk` and `mmap` using them | all existing sessions still pass |
| 4 | fault handler, demand paging, `SIGSEGV` | a program maps 64 MiB, touches one page, and uses one frame |
| 5 | real `munmap` and `mprotect` | map and unmap in a loop for more than all memory |
| 6 | private file mappings | a program maps a file and reads it |
| 7 | copy-on-write `fork` | parent and child write the same page and see their own values |
| 8 | remove the window | `physical()`, `copy_window` and `WINDOW` are gone |

`paging::physical` is called by the loader, the stack builder, the built-in program, and `stop` and `exit` in `process.rs`. It assumes one continuous block, so every caller must change to walk pages before step 8.

# Dynamic linking

@@PLANNED@@

A dynamic program names an *interpreter* in a `PT_INTERP` segment. The kernel loads both files and starts the interpreter, which loads the libraries and then jumps to the program.

## First, start programs properly

Pass the environment through `execve`, allow longer argument lists, return `E2BIG` past the limit, and put real random bytes at `AT_RANDOM`. The `rdrand` instruction works where the CPU has it; check `cpuid` first.

## Then the loader

1. Accept `ET_DYN`, and add a base address to every segment address and to the entry point.
2. Map each `PT_LOAD` with its own protection from `p_flags`.
3. If there is a `PT_INTERP`, load that file at a second base.
4. Start at the interpreter's entry point.

| Auxiliary entry | Must describe |
| --- | --- |
| `AT_PHDR`, `AT_PHNUM`, `AT_ENTRY` | the program |
| `AT_BASE` | the interpreter's load address |

Swapping these two is the classic mistake, and it usually shows up as a crash in the interpreter before any output.

## musl first, then glibc

musl's dynamic linker and C library are one file, so there is less to go wrong. Expect it to need `mmap` with `MAP_FIXED`, `mprotect`, and reads at an offset. glibc then adds a separate `libc.so.6` and more calls. Run the same binary under `strace` on Linux to see the calls in order, and compare that with the `unknown number` lines on ZangOS.

**Prove it:** a dynamic musl `hello` prints its line, then a dynamic glibc one.

# Networking

@@PLANNED@@

The aim: a program on ZangOS opens a TCP connection and fetches a web page, using ordinary Linux socket calls.

@@NET@@

## Step 1: find the card

QEMU's default PC gives you an Intel **e1000** card (vendor `8086`, device `100E`). It is well documented by Intel and also offered by VirtualBox and VMware.

Devices are found over PCI. Write an address to port `0xCF8` and read the answer from `0xCFC`:

```rust
let address = 0x8000_0000 | bus << 16 | device << 11 | function << 8 | offset;
```

Both ports are 32 bits wide, so `arch/x86_64/lib/port.rs` needs `inl` and `outl` first. Scan bus 0, then read BAR0 for the register address and offset `0x3C` for the interrupt line. Set bit 2 of the command register (bus master), or the card cannot reach memory.

The registers appear high in the 32-bit range, far above the 120 MiB that a process's page tables map. They need a mapping, with caching disabled, in every address space.

## Step 2: move frames

The card and the kernel share two rings of 16-byte descriptors, one for receiving and one for sending. Each descriptor points to a buffer. The *head* is where the card is working; the *tail* is where the driver stops.

| Register | Offset | Register | Offset |
| --- | --- | --- | --- |
| `CTRL` | `0x0000` | `RDBAL` / `RDLEN` | `0x2800` / `0x2808` |
| `STATUS` | `0x0008` | `RDH` / `RDT` | `0x2810` / `0x2818` |
| `ICR` (interrupt cause) | `0x00C0` | `TDBAL` / `TDLEN` | `0x3800` / `0x3808` |
| `IMS` (interrupt mask) | `0x00D0` | `TDH` / `TDT` | `0x3810` / `0x3818` |
| `RCTL`, `TCTL` | `0x0100`, `0x0400` | `RAL0` / `RAH0` (address) | `0x5400` / `0x5404` |

Begin by polling. Add the interrupt once frames move, and remember the cascade line described in "Add a driver".

## Step 3: the protocols, smallest first

| Layer | Build | Notes |
| --- | --- | --- |
| Ethernet | parse and build the 14-byte header | network byte order is big-endian |
| ARP | answer requests, keep a small table | nothing else works without it |
| IPv4 | header, checksum, one default route | skip fragmentation at first |
| ICMP | echo request and reply | your first `ping` |
| UDP | ports and datagrams | enough for DHCP and DNS |
| TCP | the state machine | larger than all the others together |

Build TCP in this order: connect, in-order data, close, retransmission by timer, receive window, listen and accept, then congestion control. Test with packets dropped on purpose; a stack that works only on a perfect network is not finished.

## Step 4: sockets

| Call | Number | Call | Number |
| --- | --- | --- | --- |
| `socket` | 41 | `bind` | 49 |
| `connect` | 42 | `listen` | 50 |
| `accept` | 43 | `getsockname` | 51 |
| `sendto` | 44 | `setsockopt` | 54 |
| `recvfrom` | 45 | `getsockopt` | 55 |
| `shutdown` | 48 | `accept4` | 288 |

A socket is a file descriptor, so `read`, `write`, `close` and `poll` must work on it. `OpenFile` already covers files, pipes and the terminal with special values. Before adding a fourth kind, turn it into an enum.

**Two changes to the core come first.** `poll` treats any open descriptor above 2 as always readable, which is wrong for a socket. And `block` with nothing specific to wait for wakes everyone, which gets slow as waiters multiply; add wait queues, or at least a reason to wait.

## Testing it

QEMU's user network needs no setup and no root access. The guest is `10.0.2.15`, the gateway and host are `10.0.2.2`, and DNS is `10.0.2.3`.

```sh
qemu-system-x86_64 -m 128M -drive format=raw,file=zangos.img,if=ide \
    -serial stdio \
    -netdev user,id=n0,hostfwd=tcp::8080-:80 \
    -device e1000,netdev=n0 \
    -object filter-dump,id=d0,netdev=n0,file=net.pcap
```

Open `net.pcap` in Wireshark to see every frame, including the ones you built wrongly. In a boot session, let the test script run a small server on the host and have ZangOS connect to `10.0.2.2`, so the test never depends on the internet.

**Milestones:** the card's address is printed; ARP is answered; `ping 10.0.2.2` works; busybox `nslookup` works; busybox `wget` fetches a page from the host.

> Fix pointer checks and ELF validation before this. Networking means input from strangers.

# A graphical interface

@@PLANNED@@

@@GUI@@

## Step 1: a framebuffer

Ask the BIOS for a graphics mode in the second stage, while still in real mode: `int 0x10` with `ax = 0x4F01` describes a mode, and `ax = 0x4F02` sets one. Request the linear framebuffer (bit 14 of the mode number). Save the address, width, height, **pitch** and colour depth where the kernel can find them.

This also works on VirtualBox and VMware. QEMU's own display has a simpler interface at ports `0x1CE` and `0x1CF`, but only a few emulators share it.

A pixel is at `y * pitch + x * 4`. Always use the pitch: rows can be longer than the visible width. At 1024x768 with 32-bit colour, one screen is 3 MiB. Take the off-screen copy from the frame allocator, not from a `static`, because the kernel has less than 4 MiB of room there.

Text mode stops working once graphics start, so the console needs a font first. An 8x16 bitmap font for the printable characters is about 1.5 KiB. The project's rules mean you draw it yourself. It is a pleasant afternoon with a grid.

**Keep text mode as the default.** Choose graphics with a build option or a boot key, so every existing test still works.

## Step 2: input

Add the PS/2 mouse beside the keyboard. Send `0xA8` to port `0x64` to enable it, set the interrupt bit in the controller's configuration, then send `0xF4` to the mouse, with `0xD4` written to port `0x64` first. It interrupts on line 12, through the second controller, and sends three-byte packets: buttons and signs, x movement, y movement.

Offer both devices the way Linux does, as `/dev/input/event0` and `event1` with 24-byte `input_event` records. The filesystem has no device files yet: `/dev/tty` is a special case in `open`. A small table of device names with read, write, `ioctl` and `mmap` functions is worth building here.

## Step 3: give programs the screen

Provide `/dev/fb0` with the calls Linux programs use:

| Call | Purpose |
| --- | --- |
| `ioctl(FBIOGET_VSCREENINFO)`, `0x4600` | width, height, colour layout |
| `ioctl(FBIOGET_FSCREENINFO)`, `0x4602` | memory size and pitch |
| `mmap` | draw directly |

At this point a single full-screen program works, and existing Linux framebuffer programs can be tried. **This is a good place to stop and enjoy it.**

## Step 4: windows

Put the window system in a user program, the *compositor*, not in the kernel. It owns the screen and the input devices.

1. A program connects over a Unix socket and asks for a window.
2. It gets shared memory for the pixels and draws there.
3. It says which rectangle changed.
4. The compositor draws all windows, back to front, into an off-screen buffer, then copies the changed parts to the screen.
5. Input goes to the window that has focus.

The kernel must supply Unix sockets (`AF_UNIX`), passing descriptors between processes, shared memory (`memfd_create`, number 319, with `MAP_SHARED`), `epoll`, and more than four processes with more than 16 descriptors.

**Your own protocol or Wayland?** Start with a small protocol of your own; five message types are enough to learn what matters. Wayland is what gives you existing Linux programs, and it depends on dynamic linking and all of the calls above. Design your own protocol around shared buffers and damage rectangles, as Wayland does, and the move later is easier.

**A first toolkit** needs a rectangle, a line, text, an image, a button and a text field. A terminal window is the best first program, because it makes the system useful at once. It needs pseudo-terminals (`/dev/ptmx`).

## Testing it

The boot test already saves a screenshot from every session. Draw a known pattern, take the screenshot, and compare the pixels. Use the monitor's `mouse_move` and `mouse_button` for input. Compare a few chosen points rather than whole images, so a small design change does not break every test.

**Milestones:** a coloured rectangle; text on the framebuffer console; a moving cursor; one full-screen program; two overlapping windows; a terminal in a window.

# Other milestones

@@PLANNED@@

## File permissions

Files need a mode, an owner and a group, and processes need user and group ids. Check them on open, exec, create, remove and rename. Pull request #53 is open for this, so follow that instead of starting again.

## UEFI boot

Many modern PCs no longer boot from a BIOS disk. UEFI loads a PE file from a FAT partition and starts it already in 64-bit mode. Rust can build one with the `x86_64-unknown-uefi` target. Keep the BIOS path, and have both fill in the same boot information: memory map, framebuffer, and where the kernel is. Most new machines also lack an IDE disk, so real hardware needs an AHCI or NVMe driver and a USB keyboard as well.

## More than one CPU

Today's code depends on one CPU with interrupts off in every system call. Nearly every `static mut` relies on that. Before starting a second CPU you need:

1. system calls that run on each process's own kernel stack, replacing the restart trick; the stacks exist, but only interrupts use them;
2. locks around the process table, files, pipes, frames and console;
3. per-CPU data, reached through `gs`, for the running process;
4. the local APIC and its timer in place of the 8259 and PIT;
5. a way to tell other CPUs to drop stale page-table entries.

The first two are useful on one CPU too. Networking and graphics both become simpler once a system call can wait on its own stack.

## Measured against Linux

Boot both systems in the same virtual machine with the same settings, and compare time to the first user program and the cost of `getpid`, a pipe round trip, `fork` and `execve`. Use the same static binary on both. Publish the script and every raw number, and report the median and the spread, not the best run. Timer ticks are 10 ms apart, too coarse for this, so read the CPU's time-stamp counter.
