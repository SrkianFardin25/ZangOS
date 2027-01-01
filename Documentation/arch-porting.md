# Porting ZangOS to another architecture

The kernel is split in two: everything under `arch/x86/` is about
the machine, and everything else is about the system. A new architecture is a
new folder under `arch/`, chosen in `arch/mod.rs`, that
provides the items below. Nothing outside `arch/` contains assembly or writes to
a hardware port.

The folders follow Linux 7.3.10's `arch/x86/` layout, so a reader who knows that
tree knows where to look here:

| Folder | What lives there | Where it is in Linux 7.3.10 |
| --- | --- | --- |
| `boot/` | the boot sector, the second stage, the jump into Rust | `arch/x86/boot/` |
| `entry/` | the system-call entry, entering and resuming a program | `arch/x86/entry/` |
| `include/` | what the generic kernel sees: `Context`, the `abi` numbers | `arch/x86/include/` |
| `kernel/` | GDT and TSS, traps, the interrupt controller, the timer, the keyboard, the starting stack | `arch/x86/kernel/` |
| `lib/` | how a port is read and written | `arch/x86/lib/` |
| `mm/` | the address space, its page tables and the boot tables | `arch/x86/mm/` |

The layout was taken from the 7.3.10 tarball itself (24 directories and 10 files
at the top of `arch/x86/`, 1409 files in it). The directories Linux has for
subsystems this kernel does not have yet (`kvm/`, `xen/`, `hyperv/`, `um/` and
the rest) are not here, and neither are `math-emu/` or `ras/`, which 7.3.10 no
longer has.

## What a new architecture has to provide

The names are the interface `arch/mod.rs` re-exports; a port may
implement them however its machine works. `arch/mod.rs` is the one file that
names an architecture: it picks the folder and re-exports it, and it is the only
file in the kernel with a `target_arch` condition.

The boot page tables and the `PageTable` type are in `arch/x86/mm/paging.rs`,
because a page table is a shape the instruction set defines.

### `abi` - the system-call numbers and where the arguments arrive

- The `SYS_*` numbers the kernel dispatches on, and
  `arguments(&Context) -> [u64; 6]`: the register each argument arrives in, in
  order. `kernel/syscall.rs` holds no number and no register name of its
  own; it asks this module.

### `context` - the saved registers

- `Context`, a `#[repr(C)]`, `Copy` struct of the registers a program comes back
  to: the general registers, the instruction pointer, the stack pointer and the
  flags word. The kernel stores one per process, so the fields must be plain
  integers. On x86_64 the layout is the frame the system-call entry stub builds,
  so the assembly's offsets and the struct's fields are the same order.

### `gdt` - privilege and the kernel stack

- `init(kernel_stack_top: u64)`: whatever the machine needs before it can run
  user code and take an interrupt in kernel mode. On x86_64 that is the GDT, the
  TSS and the ring 0 stack in it. A machine with a different privilege model
  still has to make "a program runs unprivileged and a trap returns to the
  kernel on a kernel stack" true.

### `interrupts` - the trap table

- `init()`: install the table and route the machine's traps and device
  interrupts to the handlers.
- `enable()`, `halt()`, `wait_for_interrupt()`, `stop() -> !`, `breakpoint()`:
  the idle and debug primitives the rest of the kernel uses instead of inline
  assembly.
- `vector_name(vector: u64) -> &'static str`: the name a fault is reported by.
- The handlers themselves, which must call the generic kernel in the same three
  places: a timer tick goes to `process::preempt`, a system call goes to
  `syscall::dispatch` with the running `Context`, and a fault prints the report
  the boot test reads.

### `keyboard` - keys as they are pressed

- `push(scancode)`, `pop() -> Option<u8>`, `name(scancode) -> Name` and
  `Name::is(u8)`: the kernel's only keyboard is the one the boot test types on.
  A port needs to deliver a byte per key and say whether it is a letter.

### `stack` - the stack a program starts on

- `TOP`, `build(&Space, &Start, &[&str]) -> u64` and `Start`: the initial stack
  a program reads at its entry point (`argc`, `argv`, `envp`, the auxiliary
  vector with the program headers, page size and entry). The layout is the
  machine ABI's, so it lives with the machine.

### `paging` - one address space per process

- `Space` (what identifies an address space), `create() -> Option<Space>`,
  `enter(&Space)`, `destroy(Space)`, `physical(&Space, address) -> u64`.
- `WINDOW` and `WINDOW_BYTES`: the address a program is linked at and the size
  of the private window behind it (program, heap and mmap region). Every program
  is loaded at the same address into its own window; that is what makes two
  programs able to think they both live at 4 MiB.
- `destroy` must give the frames back: a session forks and execs dozens of times
  and the machine has to survive it.

### `pic` - the interrupt controller

- `init()` and `acknowledge(vector: u64)`: whatever has to happen for a device
  interrupt to arrive and for the next one to be delivered.

### `port` - the way a device is spoken to

- `inb`, `outb`, `inw`, `outw` (how a port is read and written), and `Port`, a
  device's register window with `read`, `write`, `read16` and `write16`. A
  driver names the port it means with a `Port` and never calls a bare port
  function: the functions themselves exist only in this module.

### `timer` - the clock the scheduler runs on

- `init()`, `tick()`, `ticks() -> u64`: a monotonic tick at a known rate (100 Hz
  today). The scheduler, `nanosleep` and the boot test's `TICKS:` lines all
  count on it.

### `usermode` - entering and leaving a program

- `enter(&Space) -> !`: start the first program.
- `enter_at(entry: u64, stack: u64) -> !`: start a program the loader has put in
  memory.
- `init_syscall()`: whatever the machine needs so a program can ask the kernel
  for something (on x86_64, the `syscall` instruction's entry point).
- `resume(&Context) -> !`: put a saved `Context` back and continue that program.
- `set_fs_base(u64)`, `fs_base() -> u64`: the thread pointer a program sets for
  itself. It is per process, and it must be reloaded whenever the machine
  changes hands, or a program resumes with another program's thread pointer.

### `syscall` - the machine's part of a system call

The dispatch is the kernel's (`kernel/syscall.rs` says which call is answered
where). What a port supplies here is only what its machine owns:

- `MACHINE: &str`: the machine name `uname` reports (`x86_64` today).
- `arch_prctl(code, address) -> Result<u64, ()>`: the call that reads and writes
  the thread pointer. On x86_64 that register is the FS segment base and the
  codes are 0x1002 to set it and 0x1001 to read it; a machine without the call
  answers `Err`, which the kernel reports as `EINVAL`.
- `return_through(&mut Context, &Context) -> !`: return from a signal handler by
  putting back the register frame the machine saved when the handler was
  entered.

## What is still x86_64 in the generic code

The split is honest about the machine, not about the ABI, and these are the
places a second architecture would have to look at:

- **The parts of a call the machine owns** are in
  `arch/x86/entry/syscall.rs`: the thread-pointer call (`arch_prctl`), the
  name `uname` reports, and the return from a signal handler through the frame
  the machine saved. The kernel decides what a call means and what an error is;
  it names no register and no machine-specific call of its own.
- **The system-call numbers are the machine's ABI**, and they come from the arch
  layer: `arch/x86/include/abi.rs` holds the numbers (`read` is 0, `write` is
  1, `mkdir` is 83) and `arguments(&Context)` says which register each argument
  arrives in. `kernel/syscall.rs` names neither. A machine that numbers its
  calls differently supplies its own `abi` module.
- **The initial stack layout in `arch/x86/kernel/stack.rs`** is the Linux process
  start: `argc`, `argv`, `envp`, `auxv` and the `AT_*` entries, with the pointer
  the ABI names in the registers. It is Linux-generic but not
  architecture-generic.
- **The ELF loader** asks the arch layer which class of file the machine runs
  (`arch::ELF_CLASS`) and how many bytes a pointer takes (`arch::POINTER_BYTES`),
  and refuses anything else. What is still assumed is that the rest of the
  kernel, and every structure it builds for a program, uses the same pointer
  width.
- **The device drivers in `drivers/`** (the ATA disk, the COM1 serial
  port and the 0xB8000 text buffer) are the only code outside `arch/` that
  touches a device, and they reach it through `crate::arch::port::Port`. They are not in
  `arch/` because a disk and a screen are devices rather than the instruction
  set, but a machine without port-mapped I/O would have to provide different
  drivers behind the same functions (`disk::read_sector`, `serial::write_byte`,
  `vgacon::write_byte`).
- **`Context` is `#[repr(C)]` with x86_64's register names.** It is in `arch/`,
  but the generic scheduler stores it, copies it and hands it back, so a port
  has to supply a `Context` that the generic code can copy and that its own
  `resume` understands.
