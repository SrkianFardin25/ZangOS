# Part II: How it works today {.part}

# Boot

@@BOOT@@

The whole path is in `arch/x86_64/boot/boot.s`.

**Sector 0** is loaded by the BIOS at `0x7C00` in 16-bit real mode. It reads the next 200 sectors, one at a time with BIOS call `int 0x13`, to `0x7E00`, retrying each up to three times, and jumps there.

**The second stage** opens the A20 gate, loads a temporary GDT and enters 32-bit protected mode. It then:

1. sets up the serial port and prints `P` (protected mode reached);
2. clears `.bss` and prints `B`;
3. builds page tables that map the first 1 GiB straight through with 2 MiB pages, and prints `M`;
4. turns on PAE, SSE support, long mode and paging, and jumps to 64-bit code.

**The 64-bit entry** sets the stack and calls `kmain`.

Those letters are your first debugging aid. If the serial log stops at `PB`, the failure is in the page tables. A healthy boot shows `PBMZangOS 0.1`.

`kmain` then starts each part in order: serial and screen, interrupt table, interrupt controller, timer, disk, filesystem, GDT and task state segment, and the `syscall` instruction. It prints `ZANGOS-READY`, turns interrupts on, and waits for keys.

> **The 200-sector limit.** The kernel image may be at most 102,400 bytes. It is 100,312 today, so **about 2 KB is left** and a modest change can use it up. Past the limit, `mkimage.py` refuses to build the image. The recipe in "Common tasks" raises it.

# Memory map

@@MEM@@

Three facts to keep in mind:

- **The kernel sees physical memory directly.** Addresses are mapped to themselves, so the kernel can use a physical address as a pointer.
- **Every program lives at the same address.** Each process has one private 8 MiB block, its *window*, that appears at `0x400000`. This is why two programs can both believe they start at 4 MiB.
- **Kernel zeroed data sits above the window, at 12 MiB.** In a process's address space, `0x400000` to `0xC00000` is the program, so the kernel must not keep anything there.

## Inside a program's window

| Range | Use |
| --- | --- |
| `0x400000` upward | code and data, where the ELF file asks to be |
| up to `0x7FF000` | stack, growing down |
| `0x800000` to `0xA00000` | heap, moved by `brk` |
| `0xA00000` to `0xC00000` | `mmap`, handed out from the bottom up |

There is no guard between the program's data and its stack. A large program with a deep stack can overwrite itself.

## The allocator

`paging::create()` builds an address space: three page-table frames and one 8 MiB window made of four 2 MiB pages. `paging::destroy()` gives them back. Freed runs go on a list, and that list is searched before fresh memory is taken. Physical memory for this runs from 24 MiB to 120 MiB, fixed in the source. The kernel does not ask the BIOS how much memory the machine has.

> **A trap for later.** The kernel's `.bss` and stack end at about `0x142E000`, and process memory starts at `0x1800000`. That leaves under 4 MiB. Nothing checks for overlap, so a large new `static` buffer could end up shared with a program's memory. Check with `nm` after adding one (see "Common tasks").

# Interrupts and faults

`arch/x86_64/kernel/interrupts.rs` fills the interrupt descriptor table:

| Vectors | Source | Goes to |
| --- | --- | --- |
| 0 to 31 | CPU exceptions | `fault_dispatch` |
| 32 | timer, 100 times a second | `irq_dispatch`: tick, wake sleepers, maybe switch process |
| 33 | PS/2 keyboard | `irq_dispatch`: queue the scancode |
| 128 | `int 0x80` | the small built-in program only |

Every stub pushes the same `Frame`, so Rust sees one layout whatever happened. The two 8259 interrupt controllers are remapped to vectors 32 to 47, and only the timer and keyboard are unmasked.

**A fault stops the machine.** `fault_dispatch` prints a report and halts, even when the fault came from a user program. Linux would send the program `SIGSEGV` and carry on. Until that is fixed, one bad pointer in any program ends the session.

# System calls

@@SYSCALL@@

A program puts the call number in `rax`, arguments in `rdi`, `rsi`, `rdx`, `r10`, `r8` and `r9`, and runs `syscall`. The result comes back in `rax`. A value from -4095 to -1 is an error code.

What the kernel does with it:

1. `syscall_entry` (assembly) switches to the kernel stack and saves every register as a `Context`.
2. `syscall_fast` calls `dispatch(number, context)` in `kernel/syscall.rs`.
3. `dispatch` first delivers a pending Ctrl-C or Ctrl-Z, then matches on the number.
4. The result goes into the saved `rax`, and `resume_user` returns to the program with `sysretq`.

An unknown number prints `SYSCALL: unknown number N` and returns `ENOSYS`. That line is how you find out what a new program needs.

## Blocking: the restart trick

Every `syscall` starts at the top of **one shared kernel stack**: `syscall_entry` loads `__stack_top`, whichever process is running. A call that has to wait cannot leave half-finished work on that stack, because the next process would overwrite it. So a pipe read with nothing to read does this:

```rust
context.rip -= 2;                    // back to the `syscall` instruction
crate::kernel::sched::block(context) // never returns here
```

The `syscall` instruction is two bytes long. When the process runs again, it makes the same call again from the start. The rule that follows: **a call that may block must not change any state before it blocks**, or the change happens twice. When part of the work is already done, return the short count, as a pipe write does, or keep the progress in the process table, as `sendfile` does with its `pending` block.

Each process also has a 16 KiB kernel stack of its own, in `KERNEL_STACKS`. `resume_at` puts its address in the task state segment, so the CPU uses it when an *interrupt* arrives in user mode. The `syscall` instruction does not look there, so system calls do not use it yet.

## Interrupts are off

The CPU clears the interrupt flag on entry, so system calls are not interrupted and need no locks. The price is that a long call freezes everything. A loop that waits for a device must use `interrupts::wait_for_interrupt()`, or the interrupt it is waiting for never arrives.

# Processes and scheduling

A process is one slot in a table of four (`MAX` in `kernel/process.rs`). The slot holds its pid and parent, address space, saved registers, thread pointer, working directory, 16 file descriptors, signal handlers, and heap and `mmap` positions.

@@STATES@@

There is no single state field. A process can run when it is `used` and is not `exited`, `waiting`, `stopped` or sleeping. `next_runnable` looks through the table from the current slot and takes the first that qualifies. That is round robin, with no priorities.

The machine changes hands in three ways:

- **The timer.** A tick that lands in user mode calls `preempt`, so a program that never makes a call still gives way.
- **Blocking.** `block` and `sleep` save the registers and run something else.
- **Waiting and exiting.** A parent in `wait4` hands the machine straight to its child. When the child exits, the parent gets it straight back.

**`fork`** builds a new address space and copies all 8 MiB of the window, used or not. The child gets the parent's registers with `rax` set to 0.

**`execve`** keeps the process and replaces its contents. It copies the path and arguments out first, because loading the new program overwrites the memory they are in.

# Loading and starting a program

`fs/binfmt_elf.rs` accepts 64-bit `ET_EXEC` files: static programs linked at a fixed address. It reads the headers first, then copies each `PT_LOAD` segment from the disk straight into the window, a sector at a time, zeroes the rest of the segment (`.bss`), and returns the entry point. No buffer is shared between processes. The program header table may be at most 2,048 bytes, which is 36 entries.

`arch/x86_64/kernel/stack.rs` then builds the stack a C library expects to find. From the stack pointer upward:

| Item | Today |
| --- | --- |
| `argc` | the argument count |
| `argv` pointers, then a null | up to 8 arguments of up to 63 bytes |
| `envp` pointers, then a null | always empty |
| auxiliary vector | `AT_PHDR`, `AT_PHENT`, `AT_PHNUM`, `AT_PAGESZ`, `AT_BASE` (0), `AT_ENTRY`, ids (all 0), `AT_RANDOM`, `AT_EXECFN` |
| strings and 16 "random" bytes | the bytes are a fixed pattern |

Finally `enter_at` clears the registers and uses `iretq` to drop to ring 3 at the entry point.

# The filesystem

ZFS1 is our own format, unrelated to Sun's ZFS. It is a flat table: every file and directory in the system is one 32-byte entry.

| Bytes | Field |
| --- | --- |
| 0 to 15 | name, at most 15 characters |
| 16 to 19 | first sector of the contents |
| 20 to 23 | size in bytes |
| 24 to 27 | parent directory, as an entry number; `0xFFFFFFFF` is the root |
| 28 to 31 | kind: 0 file, 1 directory, 2 symlink |

The table starts at sector 201 with the magic `ZFS1` and a count, and takes four sectors. File contents follow, each in one continuous run of sectors.

- **Finding a path** walks one component at a time, scanning the table for a name with the right parent. Symlinks are followed up to four times. `lstat` and `unlink` act on a link itself, not on what it names.
- **Growing a file** checks whether the next sectors are free. If not, the whole file is copied to a gap that fits.
- **Removing an entry** moves every later entry down by one and fixes the parent numbers. An open descriptor remembers an entry number, so removing a file can leave another program's descriptor pointing at the wrong file.
- **Every change** writes the table straight to disk. There is no cache and no journal.

Limits: 48 entries, 32 of them used by the standard image. The image has 64 spare sectors for new data.

# Drivers and the terminal

| Driver | How it works |
| --- | --- |
| `drivers/ata/disk.rs` | primary ATA drive, programmed I/O, one sector at a time; it polls, with no interrupts or DMA |
| `drivers/tty/serial.rs` | COM1; everything printed goes here too, which is what the tests read |
| `drivers/video/console/vga.rs` | the 80x25 text buffer at `0xB8000` |
| `drivers/tty/console.rs` | the terminal: turns scancodes into characters and carries out escape sequences |

The keyboard interrupt only queues scancodes (up to 127). `console.rs` turns them into characters when a program reads. It has two modes: *canonical*, which delivers a line on Enter and echoes keys, and *raw*, which delivers each key at once. Busybox's line editor switches between them with `ioctl(TCSETS)`.

The terminal understands the escape sequences a line editor uses: moving the cursor, erasing, and reporting the cursor position. Colours are read and ignored.

# Signals and job control

Signals are partly built. The terminal is their only real source.

- **Ctrl-C** ends the program in front with status 130, unless it installed a handler.
- **Ctrl-Z** stops it. The shell's `wait4` hears about the stop once, and `fg` continues it.
- **`rt_sigaction`** stores a handler for signals 1 to 7, and returns `EINVAL` for the rest.
- **`rt_sigreturn`** puts back the registers saved when the handler was called. The system call that was interrupted returns `EINTR`.
- **`kill`** acts only on `SIGCONT` (18). Any other signal returns success and does nothing.
- **`rt_sigprocmask`** keeps the set of blocked signals and reports it back, but nothing reads it when a signal is delivered: a blocked Ctrl-C still arrives.
