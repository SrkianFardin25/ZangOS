//! The system calls a program can make, with the Linux numbers and the Linux
//! return convention: the result in rax, and a negative value for an error.

use crate::drivers::ata::disk;
use crate::fs;

// The numbers a call comes in as, and the registers its arguments
// arrive in, are the machine's: they come from the arch layer.
pub use crate::arch::abi::*;
pub const SYS_WAIT4: u64 = 61;

const ENOENT: i64 = -2;
const ENOEXEC: i64 = -8;
const EIO: i64 = -5;
const ENAMETOOLONG: i64 = -36;
/// access(2) and its two relatives, and the permissions a program can ask about.
const SYS_ACCESS: u64 = 21;
const SYS_FACCESSAT: u64 = 269;
const SYS_FACCESSAT2: u64 = 439;
const X_OK: u64 = 1;
const EACCES: i64 = -13;
const EEXIST: i64 = -17;
const ENOTEMPTY: i64 = -39;
const EBUSY: i64 = -16;
const EBADF: i64 = -9;
const ENOMEM: i64 = -12;
const ENOSYS: i64 = -38;
/// The answer Linux gives when a buffer a program named is not memory the
/// program owns (linux-7.3.10/fs/read_write.c:564 for a read, :677 for a write).
const EFAULT: i64 = -14;
const EPERM: i64 = -1;

/// The one user this machine has, and its group. Not zero: a program that asks
/// who it is and is told root will skip the checks it would make for a person.
const USER_ID: u64 = 1000;
const GROUP_ID: u64 = 1000;
const EAGAIN: i64 = -11;
const EINVAL: i64 = -22;
const EINTR: i64 = -4;
const ECHILD: i64 = -10;
const ENOTTY: i64 = -25;
const ENOTDIR: i64 = -20;

pub const MAX_FDS: usize = 16;

#[derive(Clone, Copy)]
pub struct OpenFile {
    pub file: usize,
    pub offset: usize,
    pub open: bool,
    /// Which pipe this descriptor is an end of, when it is one.
    pub pipe: usize,
    /// Whether it is the end a program writes into.
    pub writing: bool,
}

/// The file number a descriptor that is the terminal carries: it is not a file
/// on the disk, so it has no index in the filesystem.
const CONSOLE_FILE: usize = usize::MAX;

pub const CLOSED: OpenFile = OpenFile {
    file: 0,
    offset: 0,
    open: false,
    pipe: usize::MAX,
    writing: false,
};

/// The program's heap: a bump allocator over one 2 MiB page.
pub const HEAP_START: u64 = 0x80_0000;
const HEAP_END: u64 = 0xA0_0000;

/// The last call a program made, so a fault can say what it was doing.
pub static mut LAST: u64 = u64::MAX;

/// The calls leading up to a fault, oldest first.
static mut RECENT: [u64; 8] = [u64::MAX; 8];
static mut RECENT_AT: usize = 0;

fn remember(number: u64) {
    unsafe {
        let at = core::ptr::addr_of_mut!(RECENT) as *mut u64;
        at.add(RECENT_AT).write(number);
        RECENT_AT = (RECENT_AT + 1) % 8;
    }
}

/// Prints the calls a program made before it faulted.
pub fn dump_recent() {
    let at = core::ptr::addr_of!(RECENT) as *const u64;
    let start = unsafe { RECENT_AT };
    let mut line = [0u64; 8];
    for (index, slot) in line.iter_mut().enumerate() {
        *slot = unsafe { *at.add((start + index) % 8) };
    }
    crate::lib::print_line(&format_args!(
        "CALLS: {} {} {} {} {} {} {} {}",
        line[0], line[1], line[2], line[3], line[4], line[5], line[6], line[7]
    ));
}

/// Handles one call. The arguments are the program's registers, in the Linux
/// order: rdi, rsi, rdx, r10, r8, r9.
pub fn dispatch(number: u64, context: &mut crate::arch::Context) -> u64 {
    // A stop or an interrupt typed at the terminal, delivered to the program in
    // front of it, whether it was waiting for a key or running.
    crate::drivers::tty::vt::console::stop_now(context);
    crate::drivers::tty::vt::console::interrupt_now(context);
    unsafe {
        core::ptr::write(core::ptr::addr_of_mut!(LAST), number);
    }
    remember(number);
    // The thread pointer is a register of the machine, and a program that has
    // just been given the machine may be carrying another program's. Setting it
    // from the process that is running now makes that impossible to inherit.
    crate::arch::usermode::set_fs_base(crate::kernel::process::fs_base());
    let arguments = crate::arch::abi::arguments(context);
    let (first, second, third, fourth) = (arguments[0], arguments[1], arguments[2], arguments[3]);
    let (fifth, sixth) = (arguments[4], arguments[5]);
    match number {
        SYS_WRITE => {
            if !crate::arch::paging::access_ok(second, third) {
                EFAULT as u64
            } else {
                write(context, first, second as *const u8, third as usize) as u64
            }
        }
        // The buffer has to be the program's own memory before a byte is
        // moved: without the check a program could name the kernel's memory as
        // its buffer and have the kernel write into it, or read it out.
        SYS_READ => {
            if !crate::arch::paging::access_ok(second, third) {
                EFAULT as u64
            } else {
                read(context, first, second as *mut u8, third as usize) as u64
            }
        }
        SYS_OPEN => open(first as *const u8, second) as u64,
        SYS_OPENAT => open(second as *const u8, third) as u64,
        SYS_SENDFILE => sendfile(context, first, second, fourth as usize) as u64,
        SYS_WRITEV => {
            // The array of vectors is a program buffer too, and it is read
            // before any of the vectors in it is looked at.
            if !crate::arch::paging::access_ok(second, third.saturating_mul(16)) {
                EFAULT as u64
            } else {
                writev(context, first, second as *const u8, third as usize) as u64
            }
        }
        SYS_FCNTL => fcntl(first, second, third) as u64,
        SYS_GETPPID => crate::kernel::process::parent_pid(),
        // One process group, the one this process is in. A shell that believes
        // it is in the background stops itself before every read, so the answer
        // here decides whether a prompt ever comes back.
        SYS_SETPGID => 0,
        // A program that finds it is not root drops to its own user, which is
        // the one it already is. Any other identity is not one this machine
        // has, and the answer is that it may not.
        SYS_SETUID | SYS_SETEUID => {
            if first == USER_ID {
                0
            } else {
                EPERM as u64
            }
        }
        SYS_SETGID | SYS_SETEGID => {
            if first == GROUP_ID {
                0
            } else {
                EPERM as u64
            }
        }
        SYS_GETPGRP | SYS_GETPGID | SYS_GETSID => crate::kernel::process::current(),
        // Signals are not delivered yet; a program that sends one to itself is
        // not stopped by it.
        // A continue is the one signal that does something: it gives a stopped
        // process the machine back.
        SYS_KILL => {
            if second == 18 {
                crate::kernel::process::continue_process(if first as i64 > 0 { first } else { 0 });
            }
            0
        }
        SYS_CLOSE => close(first) as u64,
        SYS_FSTAT => fstat(first, second as *mut u8) as u64,
        SYS_MMAP => mmap(first, second as usize, third, fourth, fifth, sixth) as u64,
        SYS_BRK => brk(first),
        SYS_GETPID => crate::kernel::process::current(),
        SYS_STAT => stat(
            first as *const u8,
            c_string(first as *const u8).1,
            second as *mut u8,
            true,
        ) as u64,
        // A description of the entry itself, not of what a link at the end of the
        // path points at: a program that asks about a link has to be told the
        // link is there even when its target is not.
        SYS_LSTAT => stat(
            first as *const u8,
            c_string(first as *const u8).1,
            second as *mut u8,
            false,
        ) as u64,
        SYS_NEWFSTATAT => {
            let length = c_string(second as *const u8).1;
            if length == 0 {
                fstat(first, third as *mut u8) as u64
            } else {
                // AT_SYMLINK_NOFOLLOW is the flag that asks for the entry itself.
                stat(
                    second as *const u8,
                    length,
                    third as *mut u8,
                    fourth & AT_SYMLINK_NOFOLLOW == 0,
                ) as u64
            }
        }
        SYS_ACCESS => access(first as *const u8, second) as u64,
        SYS_FACCESSAT | SYS_FACCESSAT2 => access(second as *const u8, third) as u64,
        SYS_MUNMAP => munmap(first, second as usize) as u64,
        SYS_GETCWD => getcwd(first as *mut u8, second as usize),
        SYS_CHDIR => chdir(first as *const u8) as u64,
        SYS_MKDIR => make_directory(first as *const u8) as u64,
        SYS_RMDIR | SYS_UNLINK => remove_entry(first as *const u8) as u64,
        SYS_RENAME => rename_path(first as *const u8, second as *const u8) as u64,
        SYS_RENAMEAT | SYS_RENAMEAT2 => {
            rename_path(second as *const u8, fourth as *const u8) as u64
        }
        SYS_MKDIRAT => make_directory(second as *const u8) as u64,
        SYS_UNLINKAT => remove_entry(second as *const u8) as u64,
        SYS_SYMLINK => make_symlink(first as *const u8, second as *const u8) as u64,
        SYS_READLINK => read_link(first as *const u8, second as *mut u8, third as usize) as u64,
        SYS_GETTIMEOFDAY => crate::kernel::time::timekeeping::gettimeofday(first as *mut u8),
        SYS_CLOCK_GETTIME => crate::kernel::time::timekeeping::clock_gettime(second as *mut u8),
        SYS_GETDENTS64 => getdents64(first, second as *mut u8, third as usize) as u64,
        SYS_POLL => poll(first as *mut u8, second, third as i32) as u64,
        SYS_PIPE | SYS_PIPE2 => pipe(first as *mut u8) as u64,
        SYS_NANOSLEEP => {
            // The request is a `struct timespec`: seconds, then nanoseconds.
            let seconds = get_word64(first as *const u8, 0) as i64;
            let nanoseconds = get_word64(first as *const u8, 8) as i64;
            match crate::kernel::time::nanosleep::sleep(seconds, nanoseconds, context) {
                Ok(value) => value,
                Err(()) => EINVAL as u64,
            }
        }
        SYS_EXECVE => execve(first as *const u8, c_string(first as *const u8).1, second),
        SYS_WAIT4 => {
            let pid = crate::kernel::process::wait(context, first as i64, second, third);
            if pid == crate::kernel::process::NO_CHILD {
                ECHILD as u64
            } else {
                pid
            }
        }
        SYS_FORK => match crate::kernel::process::fork(context) {
            Ok(pid) => {
                crate::lib::print_line(&format_args!(
                    "FORK: {} forked {}",
                    crate::kernel::process::current(),
                    pid
                ));
                pid
            }
            Err(()) => EAGAIN as u64,
        },
        SYS_LSEEK => lseek(first, second as i64, third),
        SYS_DUP2 => dup2(first, second),
        SYS_UNAME => uname(first as *mut u8),
        SYS_IOCTL => ioctl(first, second, third as *mut u8) as u64,
        // There is one user on this machine, and it is not the root user:
        // answering zero told every program it could do anything.
        SYS_GETUID | SYS_GETEUID => USER_ID,
        SYS_GETGID | SYS_GETEGID => GROUP_ID,
        SYS_GETTID | SYS_SET_TID_ADDRESS => crate::kernel::process::current(),
        // arch_prctl is x86_64's own call; what it does to the machine is the
        // arch layer's, and a code it does not know is EINVAL.
        SYS_ARCH_PRCTL => match crate::arch::arch_prctl(first, second) {
            Ok(value) => value,
            Err(()) => EINVAL as u64,
        },
        SYS_RT_SIGACTION => sigaction(first, second as *const u8) as u64,
        SYS_RT_SIGPROCMASK => sigprocmask(first, second as *const u8, third as *mut u8) as u64,
        SYS_SET_ROBUST_LIST => 0,
        SYS_RT_SIGRETURN => return_to_interrupted(context),
        SYS_EXIT_GROUP => {
            crate::lib::print_line(&format_args!("SYSCALL: exit_group({}) from ring 3", first));
            crate::kernel::process::exit(first as i64)
        }
        SYS_EXIT => {
            crate::lib::print_line(&format_args!("SYSCALL: exit({}) from ring 3", first));
            crate::kernel::process::exit(first as i64)
        }
        _ => {
            crate::lib::print_line(&format_args!("SYSCALL: unknown number {}", number));
            (-38i64) as u64 // ENOSYS
        }
    }
}

/// Replaces the running program with the one at `path`, and enters it. This
/// does not return: the old program is gone.
fn execve(path: *const u8, length: usize, argv: u64) -> u64 {
    // The name lives in the program's memory, which the new program overwrites,
    // so it is copied out before the load.
    let mut buffer = [0u8; 64];
    let length = length.min(63);
    unsafe {
        core::ptr::copy_nonoverlapping(path, buffer.as_mut_ptr(), length);
    }
    let name = core::str::from_utf8(&buffer[..length]).unwrap_or("");
    let full = name;
    let name = name.strip_prefix('/').unwrap_or(name);
    // The arguments live in the same memory, so they are copied out first too.
    let mut arguments = [[0u8; 64]; 8];
    let mut count = 0;
    while count < arguments.len() && argv != 0 {
        let pointer =
            unsafe { core::ptr::read_unaligned((argv + (count as u64) * 8) as *const u64) };
        if pointer == 0 {
            break;
        }
        let (bytes, length) = c_string(pointer as *const u8);
        let take = length.min(63);
        arguments[count][..take].copy_from_slice(&bytes[..take]);
        count += 1;
    }
    let Some(index) = resolve_path(full) else {
        crate::lib::print_line(&format_args!("EXEC: no program called {}", full));
        return ENOENT as u64;
    };
    let mut list: [&str; 8] = [""; 8];
    for (slot, argument) in arguments.iter().take(count).enumerate() {
        list[slot] = core::str::from_utf8(argument).unwrap_or("");
    }
    let args: &[&str] = &list[..count.max(1)];
    // The new image is built in a space of its own: if anything goes wrong the
    // program that called execve keeps the memory it had, instead of running on
    // in a half-written window.
    let Some(fresh) = crate::arch::paging::create() else {
        return ENOMEM as u64;
    };
    match crate::fs::binfmt_elf::load(index, &fresh) {
        Ok(loaded) => {
            let old = crate::kernel::process::replace_space(fresh);
            crate::arch::paging::enter(&fresh);
            crate::arch::paging::destroy(old);
            reset();
            // The old program's thread pointer points into memory the new
            // program has just overwritten. A new program starts with none and
            // sets its own, which is what a fresh start looks like.
            crate::arch::usermode::set_fs_base(0);
            let space = crate::kernel::process::space();
            let stack = crate::arch::stack::build(
                Some(&space),
                &crate::arch::stack::Start {
                    entry: loaded.entry,
                    phdr: loaded.phdr,
                    phentsize: loaded.phentsize,
                    phnum: loaded.phnum,
                    name,
                },
                args,
            );
            crate::lib::print_line(&format_args!(
                "EXEC: {} at entry 0x{:x}, stack 0x{:x}, {} argument(s)",
                name, loaded.entry, stack, count
            ));
            crate::arch::usermode::enter_at(loaded.entry, stack)
        }
        Err(reason) => {
            crate::arch::paging::destroy(fresh);
            crate::lib::print_line(&format_args!("EXEC: {}", reason));
            // The reason decides what the caller is told: a file that is not a
            // program is not the same as a disk that could not be read, and
            // neither of them is "not found".
            let code = match reason {
                "no such file" => ENOENT,
                "a read past the end of the file" => EIO,
                _ => ENOEXEC,
            };
            code as u64
        }
    }
}

/// What the descriptor table holds, for a fault that has to be explained.
pub fn dump_fds() {
    let table = crate::kernel::process::fds() as *const OpenFile;
    for slot in 0..MAX_FDS {
        let entry = unsafe { *table.add(slot) };
        if entry.open {
            crate::lib::print_line(&format_args!(
                "FD: {} is file {} at {}",
                slot, entry.file, entry.offset
            ));
        }
    }
}

/// A new program starts with an empty heap and no memory it asked for. Its
/// open files stay open across the exec, the way they do on Linux: a shell that
/// opens a file and puts it on descriptor 1 before running a command expects
/// the command to write into that file, not into the terminal.
fn reset() {
    crate::kernel::process::set_heap_top(HEAP_START);
    crate::kernel::process::set_mmap_top(MMAP_START);
    // A program is promised that the memory it asks for is zero. The heap and
    // the mmap region were the old program's, and it wrote in them, so they are
    // cleared before the new program can ask.
    let space = crate::kernel::process::space();
    let heap = crate::arch::paging::physical(&space, HEAP_START) as *mut u8;
    unsafe {
        core::ptr::write_bytes(heap, 0, (MMAP_END - HEAP_START) as usize);
    }
}

/// What a program can read from each descriptor it asked about. A shell's line
/// editor asks this before every read, so the answer for the keyboard is
/// "nothing yet" until a key is actually pressed, and then it waits here rather
/// than spinning.
const POLLIN: i16 = 0x1;

fn poll(fds: *mut u8, count: u64, timeout: i32) -> i64 {
    let start = crate::arch::timer::ticks();
    loop {
        let mut ready = 0i64;
        for index in 0..count as usize {
            let at = unsafe { fds.add(index * 8) };
            let fd = get_signed(at);
            let events = get_short(at, 4);
            let mut revents = 0i16;
            if fd >= 0 {
                if fd <= 2 {
                    if crate::drivers::tty::vt::console::available() && events & POLLIN != 0 {
                        revents |= POLLIN;
                    }
                } else if let Some(entry) = open_file(fd as usize) {
                    if entry && events & POLLIN != 0 {
                        revents |= POLLIN;
                    }
                }
            }
            put_short(at, 6, revents);
            if revents != 0 {
                ready += 1;
            }
        }
        if ready > 0 || timeout == 0 {
            return ready;
        }
        if timeout > 0 {
            // A hundred ticks a second, so a millisecond is a hundredth of one.
            let elapsed = crate::arch::timer::ticks().wrapping_sub(start);
            if elapsed * 10 >= timeout as u64 {
                return 0;
            }
        }
        // Nothing yet: the keyboard interrupt is the only thing that can change
        // the answer, and a halted processor with interrupts off never sees it.
        crate::arch::interrupts::wait_for_interrupt();
    }
}

fn open_file(slot: usize) -> Option<bool> {
    if slot >= MAX_FDS {
        return None;
    }
    unsafe {
        let table = crate::kernel::process::fds() as *const OpenFile;
        Some((*table.add(slot)).open)
    }
}

fn get_signed(at: *const u8) -> i32 {
    let mut bytes = [0u8; 4];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = unsafe { core::ptr::read_volatile(at.add(index)) };
    }
    i32::from_le_bytes(bytes)
}

fn get_short(at: *const u8, offset: usize) -> i16 {
    let mut bytes = [0u8; 2];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = unsafe { core::ptr::read_volatile(at.add(offset + index)) };
    }
    i16::from_le_bytes(bytes)
}

fn put_short(at: *mut u8, offset: usize, value: i16) {
    let bytes = value.to_le_bytes();
    for (index, byte) in bytes.iter().enumerate() {
        unsafe { core::ptr::write_volatile(at.add(offset + index), *byte) };
    }
}

/// The terminal requests a C library makes. A program asks for the terminal's
/// settings to find out whether it is talking to a terminal at all, and a shell
/// asks before it decides to prompt and to edit a line.
const TCGETS: u64 = 0x5401;
const TCSETS: u64 = 0x5402;
const TCSETSW: u64 = 0x5403;
const TCSETSF: u64 = 0x5404;
const TIOCGPGRP: u64 = 0x540f;
const TIOCSPGRP: u64 = 0x5410;
const TIOCGWINSZ: u64 = 0x5413;

// The bits of a terminal's settings that matter here.
const ISIG: u32 = 0x1;
const ICANON: u32 = 0x2;
const ECHO: u32 = 0x8;
const ICANON_AT: usize = 12; // where the local flags start in struct termios

fn ioctl(fd: u64, request: u64, argument: *mut u8) -> i64 {
    if fd > 2 && !is_terminal(fd) {
        return ENOTTY;
    }
    match request {
        TCGETS => {
            // struct termios, as a 64-bit Linux has it: four flag words, a line
            // discipline byte, 32 control characters, then two speeds.
            let flags = [0x500u32, 0x5, 0xbf, ISIG | ICANON | ECHO | 0x8000];
            for (index, value) in flags.iter().enumerate() {
                put_bytes(argument, index * 4, &value.to_le_bytes());
            }
            put_bytes(argument, 16, &[0u8]);
            let mut controls = [0u8; 32];
            controls[0] = 0x03; // interrupt
            controls[1] = 0x1c; // quit
            controls[2] = 0x7f; // erase
            controls[3] = 0x15; // kill
            controls[4] = 0x04; // end of file
            controls[5] = 0; // how long to wait
            controls[6] = 1; // how many bytes are enough
            put_bytes(argument, 17, &controls);
            put_bytes(argument, 52, &0xfu32.to_le_bytes()); // input speed
            put_bytes(argument, 56, &0xfu32.to_le_bytes()); // output speed
            0
        }
        TCSETS | TCSETSW | TCSETSF => {
            // A program that sets the terminal's mode gets what it asked for, as
            // far as a line at a time and echoing go: a line editor turns both
            // off and does the editing itself.
            let local = get_word(argument, ICANON_AT);
            crate::drivers::tty::vt::console::set_mode(local & ICANON != 0, local & ECHO != 0);
            0
        }
        TIOCGPGRP => {
            put_bytes(
                argument,
                0,
                &(crate::kernel::process::current() as u32).to_le_bytes(),
            );
            0
        }
        TIOCSPGRP => 0,
        TIOCGWINSZ => {
            // 24 rows of 80 columns, in characters and in pixels.
            for (index, value) in [24u16, 80, 640, 480].iter().enumerate() {
                put_bytes(argument, index * 2, &value.to_le_bytes());
            }
            0
        }
        _ => ENOTTY,
    }
}

fn put_bytes(at: *mut u8, offset: usize, bytes: &[u8]) {
    for (index, byte) in bytes.iter().enumerate() {
        unsafe { core::ptr::write_volatile(at.add(offset + index), *byte) };
    }
}

fn get_word(at: *const u8, offset: usize) -> u32 {
    let mut bytes = [0u8; 4];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = unsafe { core::ptr::read_volatile(at.add(offset + index)) };
    }
    u32::from_le_bytes(bytes)
}

fn write(context: &mut crate::arch::Context, fd: u64, buffer: *const u8, count: usize) -> i64 {
    if pipe_of(fd).is_some() {
        return pipe_write(context, fd, buffer, count);
    }
    // A program that has put a file on descriptor 1 writes into that file: the
    // terminal is only what those descriptors mean when nothing is open on
    // them. This is what makes a redirection work at all.
    if !is_terminal(fd) && is_open(fd) {
        return write_file(fd, buffer, count);
    }
    if fd != 1 && fd != 2 && !is_terminal(fd) {
        return EBADF;
    }
    for index in 0..count {
        let byte = unsafe { core::ptr::read_volatile(buffer.add(index)) };
        // The console is the terminal: it carries out what the program asks of
        // it and draws the rest, on the screen and on the serial port.
        crate::drivers::tty::vt::console::write_byte(byte);
    }
    count as i64
}

/// Reads one word of a program's structure, which is how the arguments of a
/// call that names a structure arrive.
fn get_word64(at: *const u8, offset: usize) -> u64 {
    let mut bytes = [0u8; 8];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = unsafe { core::ptr::read_volatile(at.add(offset + index)) };
    }
    u64::from_le_bytes(bytes)
}

/// Writes into an open file at its offset.
fn write_file(fd: u64, buffer: *const u8, count: usize) -> i64 {
    let slot = fd as usize;
    if slot >= MAX_FDS {
        return EBADF;
    }
    unsafe {
        let table = crate::kernel::process::fds();
        let entry = &mut *table.add(slot);
        if !entry.open {
            return EBADF;
        }
        let bytes = core::slice::from_raw_parts(buffer, count);
        match crate::fs::write(entry.file, entry.offset, bytes) {
            Ok(written) => {
                entry.offset += written;
                written as i64
            }
            Err(_) => EINVAL,
        }
    }
}

/// The size of the `struct stat` a 64-bit Linux program is given.
const STAT_SIZE: usize = 144;
const S_IFDIR: u32 = 0o040000;
const S_IFREG: u32 = 0o100000;
const MODE_FILE: u32 = S_IFREG | 0o644;
const MODE_DIRECTORY: u32 = S_IFDIR | 0o755;
const S_IFLNK: u32 = 0o120000;
const MODE_LINK: u32 = S_IFLNK | 0o777;
/// The flag that asks a path lookup not to follow a link at the end of it.
const AT_SYMLINK_NOFOLLOW: u64 = 0x100;

/// Fills in the description of a file that a program asks for by path.
fn stat(path: *const u8, length: usize, out: *mut u8, follow: bool) -> i64 {
    let name = unsafe { core::slice::from_raw_parts(path, length.min(64)) };
    let name = core::str::from_utf8(name).unwrap_or("");
    let found = if follow {
        resolve_path(name)
    } else {
        entry_at(name)
    };
    let Some(index) = found else {
        return ENOENT;
    };
    let root = index == fs::ROOT_INDEX;
    let file = if root { None } else { fs::get(index) };
    if !root && file.is_none() {
        return ENOENT;
    }
    let directory = root || file.is_some_and(|file| file.is_dir());
    let link = file.is_some_and(|file| file.is_link());
    let size = file.map(|file| file.size as u64).unwrap_or(0);
    unsafe {
        let out = core::slice::from_raw_parts_mut(out, STAT_SIZE);
        for byte in out.iter_mut() {
            *byte = 0;
        }
        put(out, 8, index as u64 + 1); // st_ino
        put(out, 16, 1); // st_nlink
        let mode = if directory {
            MODE_DIRECTORY
        } else if link {
            MODE_LINK
        } else {
            MODE_FILE
        };
        put(out, 24, mode as u64); // st_mode
        put(out, 48, size); // st_size
        put(out, 56, 4096); // st_blksize
        put(out, 64, size.div_ceil(512)); // st_blocks
    }
    0
}

/// Whether a program may use a file, which is what a shell asks before it runs a
/// name it was given. There is no mode and no owner on this filesystem yet, so
/// what can be answered is whether the file is there: every file here can be
/// read and written, and whether a file can be run is the loader's question, not
/// this one's. A name that runs through something that is not a directory comes
/// back as not found, which is where this differs from Linux's ENOTDIR.
fn access(path: *const u8, mode: u64) -> i64 {
    let name = c_string(path).0;
    let name = core::str::from_utf8(name).unwrap_or("");
    // One part at a time, so a name whose way is blocked by a file answers
    // ENOTDIR and a name that is simply not there answers ENOENT, which is what
    // Linux tells apart.
    let mut prefix = [0u8; 128];
    let mut used = 0;
    if name.starts_with('/') {
        prefix[0] = b'/';
        used = 1;
    }
    let total = name
        .split('/')
        .filter(|part| !part.is_empty() && *part != ".")
        .count();
    let mut seen = 0;
    let mut index = fs::ROOT_INDEX;
    for part in name.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        seen += 1;
        let last = seen == total;
        if used > 0 && prefix[used - 1] != b'/' {
            prefix[used] = b'/';
            used += 1;
        }
        let bytes = part.as_bytes();
        if used + bytes.len() >= prefix.len() {
            return ENAMETOOLONG;
        }
        prefix[used..used + bytes.len()].copy_from_slice(bytes);
        used += bytes.len();
        let text = core::str::from_utf8(&prefix[..used]).unwrap_or("");
        let Some(found) = resolve_path(text) else {
            return ENOENT;
        };
        index = found;
        if !last && index != fs::ROOT_INDEX && !fs::get(index).is_some_and(|entry| entry.is_dir()) {
            return ENOTDIR;
        }
    }
    if index == fs::ROOT_INDEX {
        return 0;
    }
    let Some(entry) = fs::get(index) else {
        return ENOENT;
    };
    // Asking whether a directory can be searched is asking that it is a
    // directory; asking whether a file can be run is asking that it has
    // something in it to run.
    if mode & X_OK != 0 && !entry.is_dir() && entry.size == 0 {
        return EACCES;
    }
    0
}

/// Where the program is: there is one directory it can be in, the top.
fn getcwd(buffer: *mut u8, size: usize) -> u64 {
    if size < 2 {
        return EINVAL as u64;
    }
    let mut path = [0u8; 256];
    let current = crate::kernel::process::cwd();
    let length = if current == crate::fs::ROOT_ID {
        path[0] = b'/';
        1
    } else {
        // The working directory is named by the id its children carry, which is
        // the index of the directory's own entry.
        let index = current as usize;
        if index >= fs::count() {
            return ENOENT as u64;
        }
        if index == usize::MAX {
            return ENOENT as u64;
        }
        match fs::path_of(index, &mut path) {
            Some(length) => length,
            None => return EINVAL as u64,
        }
    };
    if length + 1 > size {
        return EINVAL as u64;
    }
    for (offset, byte) in path[..length].iter().enumerate() {
        unsafe { core::ptr::write_volatile(buffer.add(offset), *byte) };
    }
    unsafe { core::ptr::write_volatile(buffer.add(length), 0) };
    buffer as u64
}

/// Changes the directory a program works in. The path may be absolute or
/// relative to where the program already is.
fn chdir(path: *const u8) -> i64 {
    let name = c_string(path).0;
    let name = core::str::from_utf8(name).unwrap_or("");
    let Some(index) = resolve_path(name) else {
        return ENOENT;
    };
    if index == fs::ROOT_INDEX {
        crate::kernel::process::set_cwd(crate::fs::ROOT_ID);
        return 0;
    }
    let Some(entry) = fs::get(index) else {
        return ENOENT;
    };
    if !entry.is_dir() {
        return ENOTDIR;
    }
    crate::kernel::process::set_cwd(index as u32);
    0
}

/// Makes a directory, in the directory its name points into.
fn make_directory(path: *const u8) -> i64 {
    let name = c_string(path).0;
    let name = core::str::from_utf8(name).unwrap_or("");
    let (where_, leaf) = split_path(name);
    let Some(parent) = resolve_path(where_) else {
        return ENOENT;
    };
    let parent = if parent == fs::ROOT_INDEX {
        crate::fs::ROOT_ID
    } else {
        parent as u32
    };
    match fs::create(leaf, parent, fs::KIND_DIRECTORY) {
        Ok(_) => 0,
        Err(reason) => {
            if reason == "the name is taken" {
                EEXIST
            } else {
                EACCES
            }
        }
    }
}

/// Removes a file or an empty directory.
/// The entry a path names, without following a link at the end of it.
fn entry_at(path: &str) -> Option<usize> {
    let (where_, leaf) = split_path(path);
    let parent = resolve_path(where_)?;
    let parent = if parent == fs::ROOT_INDEX {
        fs::ROOT_ID
    } else {
        parent as u32
    };
    fs::find_in(leaf, parent)
}

fn make_symlink(target: *const u8, path: *const u8) -> i64 {
    let target = c_string(target).0;
    let target = core::str::from_utf8(target).unwrap_or("");
    let name = c_string(path).0;
    let name = core::str::from_utf8(name).unwrap_or("");
    let (where_, leaf) = split_path(name);
    let Some(parent) = resolve_path(where_) else {
        return ENOENT;
    };
    let parent = if parent == fs::ROOT_INDEX {
        fs::ROOT_ID
    } else {
        parent as u32
    };
    match fs::symlink(target, leaf, parent) {
        Ok(_) => 0,
        Err("the name is taken") => EEXIST,
        Err(_) => EACCES,
    }
}

fn read_link(path: *const u8, buffer: *mut u8, size: usize) -> i64 {
    let name = c_string(path).0;
    let name = core::str::from_utf8(name).unwrap_or("");
    let Some(index) = entry_at(name) else {
        return ENOENT;
    };
    let Some(file) = fs::get(index) else {
        return ENOENT;
    };
    if !file.is_link() {
        return EINVAL;
    }
    let Ok(target) = fs::read_all(file) else {
        return ENOENT;
    };
    let take = target.len().min(size);
    unsafe {
        core::ptr::copy_nonoverlapping(target.as_ptr(), buffer, take);
    }
    take as i64
}

fn rename_path(old: *const u8, new: *const u8) -> i64 {
    let old = c_string(old).0;
    let old = core::str::from_utf8(old).unwrap_or("");
    let new = c_string(new).0;
    let new = core::str::from_utf8(new).unwrap_or("");
    let Some(index) = resolve_path(old) else {
        return ENOENT;
    };
    if index == fs::ROOT_INDEX {
        return EBUSY;
    }
    let (where_, leaf) = split_path(new);
    let Some(parent) = resolve_path(where_) else {
        return ENOENT;
    };
    let parent = if parent == fs::ROOT_INDEX {
        fs::ROOT_ID
    } else {
        parent as u32
    };
    match fs::rename(index, leaf, parent) {
        Ok(()) => 0,
        Err(reason) => match reason {
            "the name is taken" => EEXIST,
            "a directory cannot go inside itself" => EINVAL,
            _ => ENOENT,
        },
    }
}

fn remove_entry(path: *const u8) -> i64 {
    let name = c_string(path).0;
    let name = core::str::from_utf8(name).unwrap_or("");
    // The entry a path names, not what a link at the end of it points at: taking
    // a link off the directory must leave the file it names alone, and a link
    // that points at nothing must still come off.
    let Some(index) = entry_at(name) else {
        return ENOENT;
    };
    if index == fs::ROOT_INDEX {
        return EBUSY;
    }
    match fs::remove(index) {
        Ok(()) => 0,
        Err(reason) => {
            if reason == "the directory is not empty" {
                ENOTEMPTY
            } else {
                ENOENT
            }
        }
    }
}

/// Splits a path into the directory part and the name in it.
fn split_path(name: &str) -> (&str, &str) {
    match name.rfind('/') {
        Some(0) => ("/", &name[1..]),
        Some(at) => (&name[..at], &name[at + 1..]),
        None => (".", name),
    }
}

/// Resolves a path from where the program is working, unless it starts at the
/// top.
fn resolve_path(name: &str) -> Option<usize> {
    if name.starts_with('/') {
        fs::resolve(name)
    } else {
        fs::resolve_in(name, crate::kernel::process::cwd())
    }
}

/// Fills a buffer with the entries of an open directory, in the shape Linux
/// uses: inode, offset, record length, type, then the name and its terminator.
fn getdents64(fd: u64, buffer: *mut u8, count: usize) -> i64 {
    let slot = fd as usize;
    if slot >= MAX_FDS {
        return EBADF;
    }
    unsafe {
        let table = crate::kernel::process::fds();
        let entry = &mut *table.add(slot);
        if !entry.open {
            return EBADF;
        }
        let parent = if entry.file == fs::ROOT_INDEX {
            fs::ROOT_ID
        } else {
            let Some(directory) = fs::get(entry.file) else {
                return EBADF;
            };
            if !directory.is_dir() {
                return ENOTDIR;
            }
            entry.file as u32
        };
        let mut written = 0;
        let mut at = entry.offset;
        while at < fs::count() {
            let index = at;
            let Some(child) = fs::get(index) else { break };
            if child.parent != parent {
                at += 1;
                continue;
            }
            let name = child.name().as_bytes();
            let length = (19 + name.len() + 1).div_ceil(8) * 8;
            if written + length > count {
                break;
            }
            let out = buffer.add(written);
            core::ptr::write_unaligned(out as *mut u64, index as u64 + 1);
            core::ptr::write_unaligned(out.add(8) as *mut i64, (at + 1) as i64);
            core::ptr::write_unaligned(out.add(16) as *mut u16, length as u16);
            core::ptr::write_unaligned(out.add(18), if child.is_dir() { 4u8 } else { 8u8 });
            for (offset, byte) in name.iter().enumerate() {
                core::ptr::write_unaligned(out.add(19 + offset), *byte);
            }
            for offset in 19 + name.len()..length {
                core::ptr::write_unaligned(out.add(offset), 0u8);
            }
            written += length;
            at += 1;
        }
        entry.offset = at;
        written as i64
    }
}

/// Reads a C string from a program's memory: up to the byte that ends it.
fn c_string(at: *const u8) -> (&'static [u8], usize) {
    let mut length = 0;
    while length < 64 {
        let byte = unsafe { core::ptr::read_volatile(at.add(length)) };
        if byte == 0 {
            break;
        }
        length += 1;
    }
    (unsafe { core::slice::from_raw_parts(at, length) }, length)
}

/// Writes several pieces of memory in one call, which is how an applet
/// prints a line made of parts.
/// How many pieces one call may write. Linux says 1024, and a program that
/// hands over more has made a mistake: answering a short count would hide it
/// and lose the output.
const IOV_MAX: usize = 1024;

fn writev(context: &mut crate::arch::Context, fd: u64, vectors: *const u8, count: usize) -> i64 {
    if count > IOV_MAX {
        return EINVAL;
    }
    // Every vector is read before anything is written, the way Linux imports
    // them all first and refuses the whole call when one of them is not the
    // program's memory (linux-7.3.10/fs/read_write.c:1046, `import_iovec`).
    // Checking as each vector is reached would put the first vectors on the
    // terminal and then answer EFAULT.
    for index in 0..count {
        let base = unsafe { core::ptr::read_unaligned(vectors.add(index * 16) as *const u64) };
        let length =
            unsafe { core::ptr::read_unaligned(vectors.add(index * 16 + 8) as *const u64) };
        if !crate::arch::paging::access_ok(base, length) {
            return EFAULT;
        }
    }
    let mut total = 0i64;
    for index in 0..count {
        let base = unsafe { core::ptr::read_unaligned(vectors.add(index * 16) as *const u64) };
        let length = unsafe { core::ptr::read_unaligned(vectors.add(index * 16 + 8) as *const u64) }
            as usize;
        // A write that takes less than the whole vector leaves the rest to be
        // written, which is what Linux's `do_loop_readv_writev` does: it loops
        // while the iterator still has bytes (fs/read_write.c:846).
        let mut done = 0usize;
        while done < length {
            let at = unsafe { (base as *const u8).add(done) };
            let wrote = write(context, fd, at, length - done);
            if wrote < 0 {
                return if total > 0 { total } else { wrote };
            }
            if wrote == 0 {
                break;
            }
            done += wrote as usize;
            total += wrote;
        }
    }
    total
}

/// Copies from one open file to another, which is how `cat` writes what it read.
fn sendfile(context: &mut crate::arch::Context, out_fd: u64, in_fd: u64, count: usize) -> i64 {
    // A copy out of something that is not a file on the disk - a pipe, the
    // keyboard - is not what this call is for, and Linux refuses it. Answering
    // "copied nothing" instead told busybox's `cat` that it had copied the whole
    // of a pipe, so `ls | cat` printed nothing at all.
    let slot = in_fd as usize;
    if slot >= MAX_FDS {
        return EBADF;
    }
    let table = crate::kernel::process::fds() as *const OpenFile;
    let source = unsafe { *table.add(slot) };
    if !source.open {
        return EBADF;
    }
    if source.pipe != usize::MAX || source.file == CONSOLE_FILE {
        return EINVAL;
    }
    let me = crate::kernel::process::running();
    let mut total = 0usize;
    loop {
        // What the last call could not hand on goes first, from where it
        // stopped. A pipe that is full stops the call, and it starts again
        // here: the block is neither read a second time nor lost.
        let (len, off) = pending_state(me);
        if (off as usize) < (len as usize) {
            let wrote = write(
                context,
                out_fd,
                unsafe { pending_buffer(me).add(off as usize) },
                len as usize - off as usize,
            );
            if wrote <= 0 {
                return total as i64 + wrote;
            }
            total += wrote as usize;
            set_pending(me, len, off + wrote as u16);
            continue;
        }
        set_pending(me, 0, 0);
        if total >= count {
            break;
        }
        let want = (count - total).min(SENDFILE_BLOCK);
        let got = read_file(in_fd, pending_buffer(me), want);
        if got <= 0 {
            break;
        }
        set_pending(me, got as u16, 0);
    }
    total as i64
}

/// The block a process is in the middle of copying, and how far it has got.
fn pending_state(me: usize) -> (u16, u16) {
    unsafe {
        let process = crate::kernel::process::entry(me);
        ((*process).pending_len, (*process).pending_off)
    }
}

fn set_pending(me: usize, len: u16, off: u16) {
    unsafe {
        let process = crate::kernel::process::entry(me);
        (*process).pending_len = len;
        (*process).pending_off = off;
    }
}

fn pending_buffer(me: usize) -> *mut u8 {
    unsafe {
        let process = crate::kernel::process::entry(me);
        core::ptr::addr_of_mut!((*process).pending) as *mut u8
    }
}

const O_CREAT: u64 = 0o100;
const O_TRUNC: u64 = 0o1000;

fn open(path: *const u8, flags: u64) -> i64 {
    let name = c_string(path).0;
    let name = core::str::from_utf8(name).unwrap_or("");
    // The path is resolved as the program wrote it: a leading slash means the
    // top of the disk, and without one it means from where the program is.
    let plain = name.strip_prefix('/').unwrap_or(name);
    // The terminal is a file a program can open, the way every other system
    // offers one: a shell opens it to take charge of the terminal it runs on.
    let index = if is_terminal_name(plain) {
        CONSOLE_FILE
    } else {
        match resolve_path(name) {
            Some(index) => {
                // Opening a file to write it again starts it empty.
                if flags & O_TRUNC != 0 && fs::truncate(index).is_err() {
                    return EINVAL;
                }
                index
            }
            None => {
                // A program that asked for the file to be created gets one, in
                // the directory the name points into.
                if flags & O_CREAT == 0 {
                    return ENOENT;
                }
                let (where_, leaf) = split_path(name);
                let Some(parent) = resolve_path(where_) else {
                    return ENOENT;
                };
                let parent = if parent == fs::ROOT_INDEX {
                    crate::fs::ROOT_ID
                } else {
                    parent as u32
                };
                match fs::create(leaf, parent, 0) {
                    Ok(index) => index,
                    Err(reason) => {
                        crate::lib::print_line(&format_args!(
                            "FS: cannot create {}: {}",
                            leaf, reason
                        ));
                        return EACCES;
                    }
                }
            }
        }
    };
    // Descriptors 0, 1 and 2 belong to the terminal and are never handed out
    // for a file: a program that opened a file on 0 would take the keyboard
    // away from itself, and the shell that read it next would see the end of
    // that file instead of the next command.
    for slot in 3..MAX_FDS {
        unsafe {
            let table = crate::kernel::process::fds();
            let entry = table.add(slot);
            if !(*entry).open {
                entry.write(OpenFile {
                    file: index,
                    offset: 0,
                    open: true,
                    pipe: usize::MAX,
                    writing: false,
                });
                return slot as i64;
            }
        }
    }
    EBADF
}

/// Installs a program's own handler for a signal. The structure is the Linux
/// one: the handler, its flags, the code to return through, and the mask.
fn sigaction(signal: u64, action: *const u8) -> i64 {
    if action.is_null() {
        return 0;
    }
    let handler = get_word64(action, 0);
    let restorer = get_word64(action, 16);
    if !crate::kernel::process::set_handler(signal, handler, restorer) {
        // A signal this kernel cannot hold: saying it was installed would tell
        // the program its handler is in place when nothing would ever call it.
        return EINVAL;
    }
    0
}

/// Blocks, unblocks or replaces the set of signals this process has blocked.
/// The set is kept: a program that blocks a signal means it.
fn sigprocmask(how: u64, set: *const u8, out: *mut u8) -> i64 {
    const BLOCK: u64 = 0;
    const UNBLOCK: u64 = 1;
    const SETMASK: u64 = 2;
    let current = crate::kernel::process::sigmask();
    if !out.is_null() {
        unsafe { core::ptr::write_volatile(out as *mut u64, current) };
    }
    if set.is_null() {
        return 0;
    }
    let wanted = get_word64(set, 0);
    let mask = match how {
        BLOCK => current | wanted,
        UNBLOCK => current & !wanted,
        SETMASK => wanted,
        _ => return EINVAL,
    };
    crate::kernel::process::set_sigmask(mask);
    0
}

/// Returns from a signal handler to where the program was when it was called.
/// Which frame that is, is the process's; putting it back is the machine's.
fn return_to_interrupted(context: &mut crate::arch::Context) -> u64 {
    let Some((mut interrupted, call)) = crate::kernel::process::interrupted() else {
        return EINVAL as u64;
    };
    // The call the handler interrupted never finished, and its frame still holds
    // the number of the call in the register a result comes back in. Returning
    // through it would tell the program that call succeeded: read(2) answering 0
    // is end of file, write(2) answering 1 is one byte written. Neither is true,
    // so the program is told what did happen - it was interrupted.
    if call {
        interrupted.rax = EINTR as u64;
    }
    crate::arch::return_through(context, &interrupted)
}

fn read(context: &mut crate::arch::Context, fd: u64, buffer: *mut u8, count: usize) -> i64 {
    // A program that reads descriptor 0 without having opened anything on it is
    // reading the keyboard, and so is a program that opened the terminal.
    if fd == 0 && !is_open(0) {
        return crate::drivers::tty::vt::console::read(context, buffer, count);
    }
    if is_terminal(fd) {
        return crate::drivers::tty::vt::console::read(context, buffer, count);
    }
    if pipe_of(fd).is_some() {
        return pipe_read(context, fd, buffer, count);
    }
    read_file(fd, buffer, count)
}

/// Whether a descriptor is open.
fn is_open(fd: u64) -> bool {
    let slot = fd as usize;
    if slot >= MAX_FDS {
        return false;
    }
    let table = crate::kernel::process::fds() as *const OpenFile;
    unsafe { (*table.add(slot)).open }
}

/// Whether a descriptor is the terminal rather than a file on the disk.
fn is_terminal(fd: u64) -> bool {
    let slot = fd as usize;
    if slot >= MAX_FDS {
        return false;
    }
    let table = crate::kernel::process::fds() as *const OpenFile;
    let entry = unsafe { *table.add(slot) };
    // A pipe end carries the same file number as the terminal, so the pipe has
    // to be ruled out: a program reading a pipe is not reading the keyboard.
    entry.open && entry.file == CONSOLE_FILE && entry.pipe == usize::MAX
}

/// The names a program gives the terminal it is attached to.
fn is_terminal_name(name: &str) -> bool {
    matches!(
        name,
        "dev/tty" | "dev/console" | "dev/stdin" | "dev/stdout" | "dev/stderr"
    )
}

/// Reads from an open file.
fn read_file(fd: u64, buffer: *mut u8, count: usize) -> i64 {
    let slot = fd as usize;
    if slot >= MAX_FDS {
        return EBADF;
    }
    unsafe {
        let table = crate::kernel::process::fds();
        let entry = &mut *table.add(slot);
        if !entry.open {
            return EBADF;
        }
        let Some(file) = fs::get(entry.file) else {
            return EBADF;
        };
        let size = file.size as usize;
        if entry.offset >= size {
            return 0;
        }
        let take = count.min(size - entry.offset);
        let mut copied = 0;
        while copied < take {
            let position = entry.offset + copied;
            let sector = position / disk::SECTOR_SIZE;
            let within = position % disk::SECTOR_SIZE;
            let Ok(data) = disk::read_sector(file.lba + sector as u32) else {
                return EINVAL;
            };
            let chunk = take.min(disk::SECTOR_SIZE - within);
            core::ptr::copy_nonoverlapping(data[within..].as_ptr(), buffer.add(copied), chunk);
            copied += chunk;
        }
        entry.offset += take;
        take as i64
    }
}

fn close(fd: u64) -> i64 {
    let slot = fd as usize;
    if slot >= MAX_FDS {
        return EBADF;
    }
    unsafe {
        let table = crate::kernel::process::fds();
        let entry = &mut *table.add(slot);
        if !entry.open {
            return EBADF;
        }
        // A closed end of a pipe is gone: a reader that was waiting for data
        // learns there is no more, and a writer with nobody to read is told so.
        pipe_drop(entry);
        entry.open = false;
        0
    }
}

/// The `struct stat` Linux programs expect: 144 bytes, this field order.
fn fstat(fd: u64, buffer: *mut u8) -> i64 {
    // The terminal is a character device, and a program that asks what its
    // input is deserves a real answer: a program that cannot ask about its
    // standard input treats it as something it cannot use.
    if (fd <= 2 && !is_open(fd)) || is_terminal(fd) {
        let stat = unsafe { core::slice::from_raw_parts_mut(buffer, 144) };
        for byte in stat.iter_mut() {
            *byte = 0;
        }
        put(stat, 16, 1); // st_nlink
        put(stat, 24, 0o020620); // st_mode: a character device, readable and writable
        put(stat, 56, 1024); // st_blksize
        return 0;
    }
    let slot = fd as usize;
    if slot >= MAX_FDS {
        return EBADF;
    }
    unsafe {
        let table = crate::kernel::process::fds();
        let entry = &*table.add(slot);
        if !entry.open {
            return EBADF;
        }
        let Some(file) = fs::get(entry.file) else {
            return EBADF;
        };
        let stat = core::slice::from_raw_parts_mut(buffer, 144);
        for byte in stat.iter_mut() {
            *byte = 0;
        }
        let size = file.size as u64;
        put(stat, 8, entry.file as u64); // st_ino
        put(stat, 16, 1); // st_nlink
        put(stat, 24, 0o100644); // st_mode: a regular file, readable
        put(stat, 48, size); // st_size
        put(stat, 56, disk::SECTOR_SIZE as u64); // st_blksize
        put(stat, 64, size.div_ceil(disk::SECTOR_SIZE as u64)); // st_blocks
    }
    0
}

/// Moves the read position of an open file.
fn lseek(fd: u64, offset: i64, whence: u64) -> u64 {
    let slot = fd as usize;
    if slot >= MAX_FDS {
        return EBADF as u64;
    }
    unsafe {
        let table = crate::kernel::process::fds();
        let entry = &mut *table.add(slot);
        if !entry.open {
            return EBADF as u64;
        }
        let Some(file) = fs::get(entry.file) else {
            return EBADF as u64;
        };
        let size = file.size as i64;
        let base = match whence {
            0 => 0,
            1 => entry.offset as i64,
            2 => size,
            _ => return EINVAL as u64,
        };
        let next = base + offset;
        if next < 0 || next > size {
            return EINVAL as u64;
        }
        entry.offset = next as usize;
        next as u64
    }
}

/// Copies one descriptor onto another.
/// Pipes. A pipe is a buffer between two programs, and both ends of it wait:
/// a reader with nothing to read waits for a writer, and a writer with no room
/// waits for a reader. That waiting is why a pipeline needs the scheduler and
/// not just a buffer.
const PIPE_COUNT: usize = 8;
const PIPE_SIZE: usize = 4096;

/// The block a copy from a file hands to a pipe at a time.
pub const SENDFILE_BLOCK: usize = 512;

struct Pipe {
    used: bool,
    buffer: [u8; PIPE_SIZE],
    head: usize,
    tail: usize,
    readers: usize,
    writers: usize,
}

const FREE_PIPE: Pipe = Pipe {
    used: false,
    buffer: [0; PIPE_SIZE],
    head: 0,
    tail: 0,
    readers: 0,
    writers: 0,
};

static mut PIPES: [Pipe; PIPE_COUNT] = [FREE_PIPE; PIPE_COUNT];

fn pipes() -> *mut Pipe {
    core::ptr::addr_of_mut!(PIPES) as *mut Pipe
}

/// One more descriptor holding a pipe end open.
pub fn pipe_hold(entry: &OpenFile) {
    if entry.pipe == usize::MAX || !entry.open {
        return;
    }
    unsafe {
        let pipe = &mut *pipes().add(entry.pipe);
        if entry.writing {
            pipe.writers += 1;
        } else {
            pipe.readers += 1;
        }
    }
}

/// One fewer descriptor holding a pipe end open. When the last end goes the pipe
/// is free again, and whoever was waiting on it is woken: a reader that was
/// waiting learns there is no more to come, and a writer with nobody to read is
/// told so.
pub fn pipe_drop(entry: &OpenFile) {
    if entry.pipe == usize::MAX || !entry.open {
        return;
    }
    unsafe {
        let pipe = &mut *pipes().add(entry.pipe);
        if entry.writing {
            pipe.writers = pipe.writers.saturating_sub(1);
        } else {
            pipe.readers = pipe.readers.saturating_sub(1);
        }
        if pipe.readers == 0 && pipe.writers == 0 {
            pipe.used = false;
        }
    }
    crate::kernel::sched::wake_waiters();
}

/// Makes a pipe and puts the two ends in the program's table: the reader first,
/// then the writer, the way every system hands them back.
fn pipe(fds: *mut u8) -> i64 {
    let at = pipes();
    let mut which = usize::MAX;
    for index in 0..PIPE_COUNT {
        let pipe = unsafe { &mut *at.add(index) };
        if !pipe.used {
            *pipe = FREE_PIPE;
            pipe.used = true;
            which = index;
            break;
        }
    }
    if which == usize::MAX {
        return EBADF;
    }
    let table = crate::kernel::process::fds();
    let mut ends = [usize::MAX; 2];
    for slot in 3..MAX_FDS {
        let entry = unsafe { &mut *table.add(slot) };
        if !entry.open {
            if ends[0] == usize::MAX {
                ends[0] = slot;
            } else {
                ends[1] = slot;
                break;
            }
        }
    }
    if ends[1] == usize::MAX {
        unsafe { (*at.add(which)).used = false };
        return EBADF;
    }
    for (index, slot) in ends.iter().enumerate() {
        let writing = index == 1;
        unsafe {
            table.add(*slot).write(OpenFile {
                file: usize::MAX,
                offset: 0,
                open: true,
                pipe: which,
                writing,
            });
            let pipe = &mut *at.add(which);
            if writing {
                pipe.writers += 1;
            } else {
                pipe.readers += 1;
            }
        }
        put_bytes(fds, index * 4, &(*slot as u32).to_le_bytes());
    }
    0
}

/// The pipe a descriptor is an end of, if it is one.
fn pipe_of(fd: u64) -> Option<(usize, bool)> {
    let slot = fd as usize;
    if slot >= MAX_FDS {
        return None;
    }
    let table = crate::kernel::process::fds() as *const OpenFile;
    let entry = unsafe { *table.add(slot) };
    if !entry.open || entry.pipe == usize::MAX {
        return None;
    }
    Some((entry.pipe, entry.writing))
}

fn pipe_read(context: &mut crate::arch::Context, fd: u64, buffer: *mut u8, count: usize) -> i64 {
    let Some((which, _)) = pipe_of(fd) else {
        return EBADF;
    };
    let at = pipes();
    let pipe = unsafe { &mut *at.add(which) };
    if pipe.head != pipe.tail {
        let mut copied = 0;
        while copied < count && pipe.head != pipe.tail {
            let byte = pipe.buffer[pipe.tail];
            unsafe { core::ptr::write_volatile(buffer.add(copied), byte) };
            pipe.tail = (pipe.tail + 1) % PIPE_SIZE;
            copied += 1;
        }
        crate::kernel::sched::wake_waiters();
        return copied as i64;
    }
    // Nothing in it and nobody left to write: the end of the data.
    if pipe.writers == 0 {
        return 0;
    }
    // Someone is still writing: wait, and start this call again when there is
    // something to read.
    context.rip -= 2;
    crate::kernel::sched::block(context)
}

fn pipe_write(context: &mut crate::arch::Context, fd: u64, buffer: *const u8, count: usize) -> i64 {
    let Some((which, _)) = pipe_of(fd) else {
        return EBADF;
    };
    let at = pipes();
    let pipe = unsafe { &mut *at.add(which) };
    if pipe.readers == 0 {
        return EBADF;
    }
    let mut written = 0;
    while written < count && (pipe.head + 1) % PIPE_SIZE != pipe.tail {
        let byte = unsafe { core::ptr::read_volatile(buffer.add(written)) };
        pipe.buffer[pipe.head] = byte;
        pipe.head = (pipe.head + 1) % PIPE_SIZE;
        written += 1;
    }
    crate::kernel::sched::wake_waiters();
    if written < count {
        if written > 0 {
            // Part of it went in: answer with that, the way Linux answers for a
            // pipe. Starting the whole call again would write those bytes a
            // second time, and the caller cannot see that it happened.
            return written as i64;
        }
        // No room at all: let the reader run, and come back to this call when
        // there is.
        context.rip -= 2;
        crate::kernel::sched::block(context)
    }
    written as i64
}

/// The descriptor calls a shell makes around a command: it asks for a copy of a
/// descriptor to save it, and puts it back afterwards. Answering zero to every
/// request handed back descriptor 0 as if it were a copy.
const F_DUPFD: u64 = 0;
const F_GETFD: u64 = 1;
const F_SETFD: u64 = 2;
const F_GETFL: u64 = 3;
const F_DUPFD_CLOEXEC: u64 = 1030;

fn fcntl(fd: u64, request: u64, argument: u64) -> i64 {
    match request {
        F_DUPFD | F_DUPFD_CLOEXEC => {
            let slot = fd as usize;
            if slot >= MAX_FDS {
                return EBADF;
            }
            let table = crate::kernel::process::fds();
            unsafe {
                if !(*table.add(slot)).open {
                    return EBADF;
                }
                let source = *table.add(slot);
                for at in (argument as usize).max(3)..MAX_FDS {
                    if !(*table.add(at)).open {
                        table.add(at).write(source);
                        return at as i64;
                    }
                }
            }
            EBADF
        }
        F_GETFD | F_SETFD => 0,
        F_GETFL => 0, // every file on this disk is read-only
        _ => EINVAL,
    }
}

fn dup2(from: u64, to: u64) -> u64 {
    let (from, to) = (from as usize, to as usize);
    if from >= MAX_FDS || to >= MAX_FDS {
        return EBADF as u64;
    }
    unsafe {
        let table = crate::kernel::process::fds();
        if !(*table.add(from)).open {
            return EBADF as u64;
        }
        let source = *table.add(from);
        // The descriptor being overwritten stops being an end of whatever it was
        // an end of, and the copy counts as one more.
        let replaced = *table.add(to);
        pipe_drop(&replaced);
        core::ptr::write(table.add(to), source);
        pipe_hold(&source);
        to as u64
    }
}

/// Fills the structure uname reports: six 65-byte fields.
fn uname(buffer: *mut u8) -> u64 {
    let fields = [
        ("Linux", 0usize),
        ("zangos", 1),
        ("0.1.0", 2),
        ("", 3),
        (crate::arch::MACHINE, 4),
        ("", 5),
    ];
    for (text, index) in fields {
        let at = unsafe { buffer.add(index * 65) };
        for (offset, byte) in text.bytes().enumerate() {
            unsafe {
                core::ptr::write_volatile(at.add(offset), byte);
            }
        }
    }
    0
}

fn put(stat: &mut [u8], at: usize, value: u64) {
    stat[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

/// Anonymous memory for the program, from a bump region above the heap.
pub const MMAP_START: u64 = 0xA0_0000;
/// Where the pool a program maps ends. The window a program lives in ends at
/// 0xC0_0000 and the mapping at that address is the kernel's own, so the pool
/// stops one page short: a program that touches the page after the last one it
/// was given touches its own window instead of the kernel's memory.
const MMAP_END: u64 = 0xBF_F000;

/// A mapping of memory. This kernel can give a program anonymous memory and
/// nothing else: a mapping of a file's contents, a shared mapping, or a
/// mapping at an address the program chose is not something it can do, and
/// answering with anonymous memory instead would hand the program the wrong
/// bytes with no error to say so.
fn mmap(address: u64, length: usize, prot: u64, flags: u64, fd: u64, offset: u64) -> i64 {
    const MAP_SHARED: u64 = 0x01;
    const MAP_FIXED: u64 = 0x10;
    const MAP_ANONYMOUS: u64 = 0x20;
    let _ = (address, prot);
    if flags & MAP_ANONYMOUS == 0 || flags & (MAP_SHARED | MAP_FIXED) != 0 {
        return ENOSYS;
    }
    if fd != u64::MAX && fd != 0 {
        return ENOSYS;
    }
    if offset != 0 {
        return EINVAL;
    }
    let rounded = (length as u64).div_ceil(4096) * 4096;
    let start = crate::kernel::process::mmap_top();
    if start + rounded > MMAP_END {
        return ENOMEM;
    }
    crate::kernel::process::set_mmap_top(start + rounded);
    start as i64
}

/// Gives back memory a program mapped. The pages come out of what the program
/// has, and they are left clean: a later mapping may land on the same pages,
/// and a mapping must never start out holding bytes from before.
fn munmap(address: u64, length: usize) -> i64 {
    let rounded = (length as u64).div_ceil(4096) * 4096;
    let top = crate::kernel::process::mmap_top();
    let end = address.checked_add(rounded);
    if !address.is_multiple_of(4096)
        || address < MMAP_START
        || end.is_none()
        || end.unwrap_or(0) > top
    {
        return EINVAL;
    }
    let end = end.unwrap_or(0);
    unsafe { core::ptr::write_bytes(address as *mut u8, 0, rounded as usize) };
    if end == top {
        crate::kernel::process::set_mmap_top(address);
    }
    0
}

fn brk(address: u64) -> u64 {
    if address != 0 {
        if !(HEAP_START..=HEAP_END).contains(&address) {
            return ENOMEM as u64;
        }
        crate::kernel::process::set_heap_top(address);
    }
    crate::kernel::process::heap_top()
}
