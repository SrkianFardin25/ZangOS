//! The system calls a program can make, with the Linux numbers and the Linux
//! return convention: the result in rax, and a negative value for an error.

use crate::drivers::ata::disk;
use crate::fs;

// The numbers a call comes in as, and the registers its arguments
// arrive in, are the machine's: they come from the arch layer.
pub use crate::arch::abi::*;
use crate::fs::exec::execve;
use crate::fs::file::{close, dup2, fcntl, is_open, is_terminal, is_terminal_name};
pub(crate) use crate::fs::file::{dump_fds, OpenFile, CLOSED, CONSOLE_FILE, MAX_FDS};
use crate::fs::ioctl::{get_word64, ioctl, put_bytes};
use crate::fs::select::poll;

pub const SYS_WAIT4: u64 = 61;

pub(crate) const ENOENT: i64 = -2;
pub(crate) const ENOEXEC: i64 = -8;
pub(crate) const EIO: i64 = -5;
pub(crate) const ENAMETOOLONG: i64 = -36;
/// access(2) and its two relatives, and the permissions a program can ask about.
pub(crate) const SYS_ACCESS: u64 = 21;
/// chmod and chown, each with the pair Linux gives them: the call that names a
/// path and the one that names an open file, and the `at` forms a shell uses
/// when it has a directory descriptor.
/// The priority calls: `nice` changes the caller's own value, and
/// `getpriority`/`setpriority` name a process and use the encoded value Linux
/// uses, where 20 is nice 0 (linux-7.3.10/kernel/sched/core.c:629 names
/// `set_user_nice` as where a task's priority and weight change).
pub(crate) const SYS_NICE: u64 = 34;
pub(crate) const SYS_GETPRIORITY: u64 = 140;
pub(crate) const SYS_SETPRIORITY: u64 = 141;
/// The encoded value a priority call carries is the nice value plus this.
pub(crate) const PRIO_OFFSET: i64 = 20;
pub(crate) const SYS_CHMOD: u64 = 90;
pub(crate) const SYS_FCHMOD: u64 = 91;
pub(crate) const SYS_CHOWN: u64 = 92;
pub(crate) const SYS_FCHOWN: u64 = 93;
pub(crate) const SYS_FCHOWNAT: u64 = 260;
pub(crate) const SYS_FCHMODAT: u64 = 268;
pub(crate) const SYS_FACCESSAT: u64 = 269;
pub(crate) const SYS_FACCESSAT2: u64 = 439;
pub(crate) const EACCES: i64 = -13;
pub(crate) const EEXIST: i64 = -17;
pub(crate) const ENOTEMPTY: i64 = -39;
pub(crate) const EBUSY: i64 = -16;
pub(crate) const EBADF: i64 = -9;
pub(crate) const ENOMEM: i64 = -12;
pub(crate) const ENOSYS: i64 = -38;
/// The answer Linux gives when a buffer a program named is not memory the
/// program owns (linux-7.3.10/fs/read_write.c:564 for a read, :677 for a write).
pub(crate) const EFAULT: i64 = -14;
pub(crate) const EPERM: i64 = -1;

/// The one user this machine has, and its group. Not zero: a program that asks
/// who it is and is told root will skip the checks it would make for a person.
pub(crate) const USER_ID: u64 = 1000;
pub(crate) const GROUP_ID: u64 = 1000;
pub(crate) const EAGAIN: i64 = -11;
pub(crate) const EINVAL: i64 = -22;
pub(crate) const EINTR: i64 = -4;
/// No such process: what a group or pid that is not there answers.
pub(crate) const ESRCH: i64 = -3;
pub(crate) const ECHILD: i64 = -10;
pub(crate) const ENOTTY: i64 = -25;
pub(crate) const ENOTDIR: i64 = -20;

/// The program's heap: a bump allocator over one 2 MiB page.
pub const HEAP_START: u64 = 0x80_0000;
pub(crate) const HEAP_END: u64 = 0xA0_0000;

/// The last call a program made, so a fault can say what it was doing.
pub static mut LAST: u64 = u64::MAX;

/// The calls leading up to a fault, oldest first.
static mut RECENT: [u64; 8] = [u64::MAX; 8];
static mut RECENT_AT: usize = 0;

pub(crate) fn remember(number: u64) {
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
    crate::drivers::tty::n_tty::stop_now(context);
    crate::drivers::tty::n_tty::interrupt_now(context);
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
        // A shell that believes it is in the background stops itself before
        // every read, so the answer here decides whether a prompt ever comes
        // back. The group is recorded, not ignored: the terminal sends its
        // interrupt to a group (drivers/tty/n_tty.c:1044, `__isig`).
        SYS_SETPGID => {
            if crate::kernel::process::set_pgid(first, second) {
                0
            } else {
                ESRCH as u64
            }
        }
        // A program that finds it is not root drops to its own user, which is
        // the one it already is. Any other identity is not one this machine
        // has, and the answer is that it may not.
        SYS_SETUID | SYS_SETEUID => {
            if crate::kernel::process::set_uid(first as u32) {
                0
            } else {
                EPERM as u64
            }
        }
        SYS_SETGID | SYS_SETEGID => {
            if crate::kernel::process::set_gid(first as u32) {
                0
            } else {
                EPERM as u64
            }
        }
        SYS_GETPGRP | SYS_GETPGID => crate::kernel::process::pgid(),
        SYS_GETSID => crate::kernel::process::current(),
        // The pid a program gives `kill` names a process, its own group or a
        // group, the way Linux reads it. A continue is the one signal this
        // kernel acts on: it gives a stopped process the machine back. The
        // others are accepted and not delivered yet, and a pid that names
        // nothing says so instead of pretending it worked.
        SYS_KILL => {
            let mask = crate::kernel::process::targets(first as i64);
            let mut found = false;
            for (index, hit) in mask.iter().enumerate() {
                if !hit {
                    continue;
                }
                found = true;
                // A stop is the one other signal this kernel acts on: Linux
                // stops the task from the signal path (`do_signal_stop`,
                // linux-7.3.10/kernel/signal.c), and SIGSTOP is the signal that
                // cannot be caught or ignored, so a program that sends it means
                // it.
                if second == crate::kernel::process::SIGSTOP {
                    crate::kernel::process::stop_at(
                        index,
                        ((crate::kernel::process::SIGSTOP as i64) << 8) | 0x7f,
                    );
                }
                if second == 18 {
                    crate::kernel::process::continue_process(crate::kernel::process::pid_at(index));
                }
            }
            if found {
                0
            } else {
                ESRCH as u64
            }
        }
        SYS_CLOSE => close(first) as u64,
        SYS_FSTAT => fstat(first, second as *mut u8) as u64,
        SYS_MMAP => mmap(first, second as usize, third, fourth, fifth, sixth) as u64,
        SYS_BRK => brk(first),
        SYS_MPROTECT => mprotect(first, second as usize, third) as u64,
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
        SYS_NICE => set_nice_of(first as i64) as u64,
        SYS_GETPRIORITY => get_priority() as u64,
        SYS_SETPRIORITY => set_priority(first, third as i64) as u64,
        SYS_CHMOD => chmod(first as *const u8, second) as u64,
        SYS_FCHMOD => fchmod(first, second) as u64,
        SYS_FCHMODAT => chmod(second as *const u8, third) as u64,
        SYS_CHOWN => chown(first as *const u8, second, third) as u64,
        SYS_FCHOWN => fchown(first, second, third) as u64,
        SYS_FCHOWNAT => chown(second as *const u8, third, fourth) as u64,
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
            let pid = crate::kernel::exit::wait(context, first as i64, second, third);
            crate::kernel::exit::check_answer(pid, first as i64, second, third);
            if pid == crate::kernel::process::NO_CHILD {
                ECHILD as u64
            } else {
                pid
            }
        }
        SYS_FORK => match crate::kernel::fork::fork(context) {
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
        SYS_GETUID | SYS_GETEUID => crate::kernel::process::uid() as u64,
        SYS_GETGID | SYS_GETEGID => crate::kernel::process::gid() as u64,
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
            crate::kernel::exit::exit(first as i64)
        }
        SYS_EXIT => {
            crate::lib::print_line(&format_args!("SYSCALL: exit({}) from ring 3", first));
            crate::kernel::exit::exit(first as i64)
        }
        _ => {
            crate::lib::print_line(&format_args!("SYSCALL: unknown number {}", number));
            (-38i64) as u64 // ENOSYS
        }
    }
}

/// The terminal requests a C library makes. A program asks for the terminal's
/// settings to find out whether it is talking to a terminal at all, and a shell
/// asks before it decides to prompt and to edit a line.
pub(crate) const TCGETS: u64 = 0x5401;
pub(crate) const TCSETS: u64 = 0x5402;
pub(crate) const TCSETSW: u64 = 0x5403;
pub(crate) const TCSETSF: u64 = 0x5404;
pub(crate) const TIOCGPGRP: u64 = 0x540f;
pub(crate) const TIOCSPGRP: u64 = 0x5410;
pub(crate) const TIOCGWINSZ: u64 = 0x5413;

// The bits of a terminal's settings that matter here.
pub(crate) const ISIG: u32 = 0x1;
pub(crate) const ICANON: u32 = 0x2;
pub(crate) const ECHO: u32 = 0x8;
pub(crate) const ICANON_AT: usize = 12; // where the local flags start in struct termios

pub(crate) fn write(
    context: &mut crate::arch::Context,
    fd: u64,
    buffer: *const u8,
    count: usize,
) -> i64 {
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

/// Writes into an open file at its offset.
pub(crate) fn write_file(fd: u64, buffer: *const u8, count: usize) -> i64 {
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
pub(crate) const STAT_SIZE: usize = 144;
/// The flag that asks a path lookup not to follow a link at the end of it.
pub(crate) const AT_SYMLINK_NOFOLLOW: u64 = 0x100;

/// Fills in the description of a file that a program asks for by path.
pub(crate) fn stat(path: *const u8, length: usize, out: *mut u8, follow: bool) -> i64 {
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
    let size = file.map(|file| file.size as u64).unwrap_or(0);
    unsafe {
        let out = core::slice::from_raw_parts_mut(out, STAT_SIZE);
        for byte in out.iter_mut() {
            *byte = 0;
        }
        put(out, 8, index as u64 + 1); // st_ino
        put(out, 16, 1); // st_nlink
                         // What the entry actually carries: the mode says what kind of thing it
                         // is and what may be done with it, and the two identities say who owns
                         // it. The top of the disk has no entry of its own, so it answers as a
                         // directory owned by root, which is what it is.
        let (mode, uid, gid) = match file {
            Some(file) => (file.mode, file.uid, file.gid),
            None => (0o040755, 0, 0),
        };
        put(out, 24, mode as u64); // st_mode
        put(out, 28, uid as u64); // st_uid
        put(out, 32, gid as u64); // st_gid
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
pub(crate) fn access(path: *const u8, mode: u64) -> i64 {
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
    if fs::get(index).is_none() {
        return ENOENT;
    }
    // The same question Linux asks: the owner, group or everyone bits for what
    // the program named, and running something needs the execute bit that says
    // it may be run (linux-7.3.10/fs/namei.c:521, `generic_permission`). Asking
    // about a directory's execute bit is asking whether it can be searched,
    // which is the same bit on a directory.
    let want = (mode & 7) as u32;
    if fs::may(
        index,
        want,
        crate::kernel::process::uid(),
        crate::kernel::process::gid(),
    ) {
        0
    } else {
        EACCES
    }
}

/// `nice`: moves the caller's own priority by `increment` and answers with the
/// value it now has. A process may always lower its own priority, and raising it
/// (a smaller nice value) needs to be root, which is what Linux asks for
/// (linux-7.3.10/kernel/sched/core.c:629, `set_user_nice`).
fn set_nice_of(increment: i64) -> i64 {
    let wanted = (crate::kernel::process::nice() as i64 + increment).clamp(-20, 19);
    if wanted < crate::kernel::process::nice() as i64 && crate::kernel::process::uid() != 0 {
        return EPERM;
    }
    crate::kernel::process::set_nice(wanted as i32);
    crate::kernel::process::nice() as i64
}

/// `getpriority`: the caller's priority, in the encoded value Linux reports,
/// which is the nice value plus 20 (so 20 is the ordinary one).
fn get_priority() -> i64 {
    crate::kernel::process::nice() as i64 + PRIO_OFFSET
}

/// `setpriority`: the same, for the encoded value a caller passes. Anything
/// outside the range a priority can have is not a value at all.
fn set_priority(_which: u64, encoded: i64) -> i64 {
    let wanted = encoded - PRIO_OFFSET;
    if !(-20..=19).contains(&wanted) {
        return EINVAL;
    }
    if wanted < crate::kernel::process::nice() as i64 && crate::kernel::process::uid() != 0 {
        return EPERM;
    }
    crate::kernel::process::set_nice(wanted as i32);
    0
}

/// Whether the running process may change what this entry says about itself:
/// its mode or its owner. Linux asks that the caller owns the file or is root
/// (linux-7.3.10/fs/attr.c:201, `setattr_prepare`: `inode_owner_or_capable`).
fn owns(index: usize) -> bool {
    let Some(entry) = fs::get(index) else {
        return false;
    };
    let uid = crate::kernel::process::uid();
    uid == 0 || entry.uid == uid
}

/// The file a descriptor names, so the calls that take a descriptor instead of
/// a path can find the same entry a path would have found.
fn open_index(fd: u64) -> Option<usize> {
    let slot = fd as usize;
    if slot >= MAX_FDS {
        return None;
    }
    unsafe {
        let entry = &*crate::kernel::process::fds().add(slot);
        if !entry.open || entry.file == CONSOLE_FILE {
            return None;
        }
        Some(entry.file)
    }
}

/// `chmod`: the new mode for a file the caller owns
/// (linux-7.3.10/fs/open.c:667, `chmod_common`).
pub(crate) fn chmod(path: *const u8, mode: u64) -> i64 {
    let name = c_string(path).0;
    let name = core::str::from_utf8(name).unwrap_or("");
    let Some(index) = resolve_path(name) else {
        return ENOENT;
    };
    set_mode_of(index, mode)
}

fn set_mode_of(index: usize, mode: u64) -> i64 {
    if fs::get(index).is_none() {
        return ENOENT;
    }
    if !owns(index) {
        return EPERM;
    }
    if fs::set_mode(index, mode as u32) {
        0
    } else {
        EIO
    }
}

/// `fchmod`: the same, for a descriptor the program already has
/// (linux-7.3.10/fs/open.c:702, `vfs_fchmod`).
pub(crate) fn fchmod(fd: u64, mode: u64) -> i64 {
    match open_index(fd) {
        Some(index) => set_mode_of(index, mode),
        None => EBADF,
    }
}

/// `chown`: who owns a file. Only root may give a file to another identity; the
/// owner may keep the owner it has and set the group to one it is in
/// (linux-7.3.10/fs/attr.c:94, `chown_ok`, and `chgrp_ok` below it). The value
/// `(uid_t)-1` means "leave this one alone", which is how `chown` changes only
/// the group (linux-7.3.10/fs/open.c:788, `chown_common`).
pub(crate) fn chown(path: *const u8, uid: u64, gid: u64) -> i64 {
    let name = c_string(path).0;
    let name = core::str::from_utf8(name).unwrap_or("");
    let Some(index) = resolve_path(name) else {
        return ENOENT;
    };
    set_owner_of(index, uid, gid)
}

fn set_owner_of(index: usize, uid: u64, gid: u64) -> i64 {
    let Some(entry) = fs::get(index) else {
        return ENOENT;
    };
    let me = crate::kernel::process::uid();
    let my_group = crate::kernel::process::gid();
    let root = me == 0;
    let owner = entry.uid == me;
    let new_uid = if uid == u64::MAX {
        entry.uid
    } else {
        uid as u32
    };
    let new_gid = if gid == u64::MAX {
        entry.gid
    } else {
        gid as u32
    };
    // A file only changes hands as root; an owner may pass on the group, but
    // only to a group it is itself in.
    if new_uid != entry.uid && !root {
        return EPERM;
    }
    if new_gid != entry.gid && !root && !(owner && new_gid == my_group) {
        return EPERM;
    }
    if fs::set_owner(index, new_uid, new_gid) {
        0
    } else {
        EIO
    }
}

/// `fchown`: the same, for a descriptor (linux-7.3.10/fs/open.c:842,
/// `vfs_fchown`).
pub(crate) fn fchown(fd: u64, uid: u64, gid: u64) -> i64 {
    match open_index(fd) {
        Some(index) => set_owner_of(index, uid, gid),
        None => EBADF,
    }
}

/// Where the program is: there is one directory it can be in, the top.
pub(crate) fn getcwd(buffer: *mut u8, size: usize) -> u64 {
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
pub(crate) fn chdir(path: *const u8) -> i64 {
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
pub(crate) fn make_directory(path: *const u8) -> i64 {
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
pub(crate) fn entry_at(path: &str) -> Option<usize> {
    let (where_, leaf) = split_path(path);
    let parent = resolve_path(where_)?;
    let parent = if parent == fs::ROOT_INDEX {
        fs::ROOT_ID
    } else {
        parent as u32
    };
    fs::find_in(leaf, parent)
}

pub(crate) fn make_symlink(target: *const u8, path: *const u8) -> i64 {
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

pub(crate) fn read_link(path: *const u8, buffer: *mut u8, size: usize) -> i64 {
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

pub(crate) fn rename_path(old: *const u8, new: *const u8) -> i64 {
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

pub(crate) fn remove_entry(path: *const u8) -> i64 {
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
pub(crate) fn split_path(name: &str) -> (&str, &str) {
    match name.rfind('/') {
        Some(0) => ("/", &name[1..]),
        Some(at) => (&name[..at], &name[at + 1..]),
        None => (".", name),
    }
}

/// Resolves a path from where the program is working, unless it starts at the
/// top.
pub(crate) fn resolve_path(name: &str) -> Option<usize> {
    if name.starts_with('/') {
        fs::resolve(name)
    } else {
        fs::resolve_in(name, crate::kernel::process::cwd())
    }
}

/// Fills a buffer with the entries of an open directory, in the shape Linux
/// uses: inode, offset, record length, type, then the name and its terminator.
pub(crate) fn getdents64(fd: u64, buffer: *mut u8, count: usize) -> i64 {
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
pub(crate) fn c_string(at: *const u8) -> (&'static [u8], usize) {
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
pub(crate) const IOV_MAX: usize = 1024;

pub(crate) fn writev(
    context: &mut crate::arch::Context,
    fd: u64,
    vectors: *const u8,
    count: usize,
) -> i64 {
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
pub(crate) fn sendfile(
    context: &mut crate::arch::Context,
    out_fd: u64,
    in_fd: u64,
    count: usize,
) -> i64 {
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
pub(crate) fn pending_state(me: usize) -> (u16, u16) {
    unsafe {
        let process = crate::kernel::process::entry(me);
        ((*process).pending_len, (*process).pending_off)
    }
}

pub(crate) fn set_pending(me: usize, len: u16, off: u16) {
    unsafe {
        let process = crate::kernel::process::entry(me);
        (*process).pending_len = len;
        (*process).pending_off = off;
    }
}

pub(crate) fn pending_buffer(me: usize) -> *mut u8 {
    unsafe {
        let process = crate::kernel::process::entry(me);
        core::ptr::addr_of_mut!((*process).pending) as *mut u8
    }
}

pub(crate) const O_CREAT: u64 = 0o100;
pub(crate) const O_TRUNC: u64 = 0o1000;
pub(crate) const O_WRONLY: u64 = 0o1;
pub(crate) const O_RDWR: u64 = 0o2;

pub(crate) fn open(path: *const u8, flags: u64) -> i64 {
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
                // Whether this program may use the file at all, before anything
                // is done to it: opening for reading needs the read bit, and
                // opening for writing (or to empty it) needs the write bit.
                let want = if flags & (O_WRONLY | O_RDWR | O_TRUNC) != 0 {
                    fs::MAY_WRITE
                } else {
                    fs::MAY_READ
                };
                if !fs::may(
                    index,
                    want,
                    crate::kernel::process::uid(),
                    crate::kernel::process::gid(),
                ) {
                    return EACCES;
                }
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
                    Ok(index) => {
                        // The program that made the file owns it, the way Linux
                        // fills in the new inode's owner from the caller
                        // (linux-7.3.10/fs/inode.c, `inode_init_owner`).
                        fs::set_owner(
                            index,
                            crate::kernel::process::uid(),
                            crate::kernel::process::gid(),
                        );
                        index
                    }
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
pub(crate) fn sigaction(signal: u64, action: *const u8) -> i64 {
    if action.is_null() {
        return 0;
    }
    let handler = get_word64(action, 0);
    let restorer = get_word64(action, 16);
    if !crate::kernel::signal::set_handler(signal, handler, restorer) {
        // A signal this kernel cannot hold: saying it was installed would tell
        // the program its handler is in place when nothing would ever call it.
        return EINVAL;
    }
    0
}

/// Blocks, unblocks or replaces the set of signals this process has blocked.
/// The set is kept: a program that blocks a signal means it.
pub(crate) fn sigprocmask(how: u64, set: *const u8, out: *mut u8) -> i64 {
    const BLOCK: u64 = 0;
    const UNBLOCK: u64 = 1;
    const SETMASK: u64 = 2;
    let current = crate::kernel::signal::sigmask();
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
    crate::kernel::signal::set_sigmask(mask);
    0
}

/// Returns from a signal handler to where the program was when it was called.
/// Which frame that is, is the process's; putting it back is the machine's.
pub(crate) fn return_to_interrupted(context: &mut crate::arch::Context) -> u64 {
    let Some((mut interrupted, call)) = crate::kernel::signal::interrupted() else {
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

pub(crate) fn read(
    context: &mut crate::arch::Context,
    fd: u64,
    buffer: *mut u8,
    count: usize,
) -> i64 {
    // A program that reads descriptor 0 without having opened anything on it is
    // reading the keyboard, and so is a program that opened the terminal.
    if fd == 0 && !is_open(0) {
        return crate::drivers::tty::n_tty::read(context, buffer, count);
    }
    if is_terminal(fd) {
        return crate::drivers::tty::n_tty::read(context, buffer, count);
    }
    if pipe_of(fd).is_some() {
        return pipe_read(context, fd, buffer, count);
    }
    read_file(fd, buffer, count)
}

/// Reads from an open file.
pub(crate) fn read_file(fd: u64, buffer: *mut u8, count: usize) -> i64 {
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

/// The `struct stat` Linux programs expect: 144 bytes, this field order.
pub(crate) fn fstat(fd: u64, buffer: *mut u8) -> i64 {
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
                          // The mode and owner the file actually carries, so a program that asks
                          // learns what the file is and who holds it rather than a guess.
        put(stat, 24, file.mode as u64); // st_mode
        put(stat, 28, file.uid as u64); // st_uid
        put(stat, 32, file.gid as u64); // st_gid
        put(stat, 48, size); // st_size
        put(stat, 56, disk::SECTOR_SIZE as u64); // st_blksize
        put(stat, 64, size.div_ceil(disk::SECTOR_SIZE as u64)); // st_blocks
    }
    0
}

/// Moves the read position of an open file.
pub(crate) fn lseek(fd: u64, offset: i64, whence: u64) -> u64 {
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
pub(crate) const PIPE_COUNT: usize = 8;
pub(crate) const PIPE_SIZE: usize = 4096;

/// The block a copy from a file hands to a pipe at a time.
pub const SENDFILE_BLOCK: usize = 512;

pub(crate) struct Pipe {
    used: bool,
    buffer: [u8; PIPE_SIZE],
    head: usize,
    tail: usize,
    readers: usize,
    writers: usize,
}

pub(crate) const FREE_PIPE: Pipe = Pipe {
    used: false,
    buffer: [0; PIPE_SIZE],
    head: 0,
    tail: 0,
    readers: 0,
    writers: 0,
};

pub(crate) static mut PIPES: [Pipe; PIPE_COUNT] = [FREE_PIPE; PIPE_COUNT];

pub(crate) fn pipes() -> *mut Pipe {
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
        // Everyone waiting on this pipe has to hear that an end is gone: a
        // reader that was waiting learns there is no more to come, and a writer
        // with nobody to read is told so.
        crate::kernel::sched::wake_all(crate::kernel::sched::wait::pipe_token(entry.pipe));
    }
}

/// Makes a pipe and puts the two ends in the program's table: the reader first,
/// then the writer, the way every system hands them back.
pub(crate) fn pipe(fds: *mut u8) -> i64 {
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
pub(crate) fn pipe_of(fd: u64) -> Option<(usize, bool)> {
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

pub(crate) fn pipe_read(
    context: &mut crate::arch::Context,
    fd: u64,
    buffer: *mut u8,
    count: usize,
) -> i64 {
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
        crate::kernel::sched::wake_one(crate::kernel::sched::wait::pipe_token(which));
        return copied as i64;
    }
    // Nothing in it and nobody left to write: the end of the data.
    if pipe.writers == 0 {
        return 0;
    }
    // Someone is still writing: wait on this pipe's own token, and start this
    // call again when there is something to read. Waiting on the pipe and not on
    // "anything" is what keeps one byte for one reader: a write wakes one
    // waiter, the one that has been waiting longest.
    context.rip -= 2;
    crate::kernel::sched::block_on(context, crate::kernel::sched::wait::pipe_token(which))
}

pub(crate) fn pipe_write(
    context: &mut crate::arch::Context,
    fd: u64,
    buffer: *const u8,
    count: usize,
) -> i64 {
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
    // One byte for one reader: the wakeup takes the reader that has been
    // waiting longest, and the others stay asleep until there is more.
    crate::kernel::sched::wake_one(crate::kernel::sched::wait::pipe_token(which));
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
pub(crate) const F_DUPFD: u64 = 0;
pub(crate) const F_GETFD: u64 = 1;
pub(crate) const F_SETFD: u64 = 2;
pub(crate) const F_GETFL: u64 = 3;
pub(crate) const F_DUPFD_CLOEXEC: u64 = 1030;

/// Fills the structure uname reports: six 65-byte fields.
pub(crate) fn uname(buffer: *mut u8) -> u64 {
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

pub(crate) fn put(stat: &mut [u8], at: usize, value: u64) {
    stat[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

/// Anonymous memory for the program, from a bump region above the heap.
pub const MMAP_START: u64 = 0xA0_0000;
/// Where the pool a program maps ends. The window a program lives in ends at
/// 0xC0_0000 and the mapping at that address is the kernel's own, so the pool
/// stops one page short: a program that touches the page after the last one it
/// was given touches its own window instead of the kernel's memory.
pub(crate) const MMAP_END: u64 = 0xBF_F000;

/// A mapping of memory. This kernel can give a program anonymous memory and
/// nothing else: a mapping of a file's contents, a shared mapping, or a
/// mapping at an address the program chose is not something it can do, and
/// answering with anonymous memory instead would hand the program the wrong
/// bytes with no error to say so.
pub(crate) fn mmap(
    address: u64,
    length: usize,
    prot: u64,
    flags: u64,
    fd: u64,
    offset: u64,
) -> i64 {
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
pub(crate) fn munmap(address: u64, length: usize) -> i64 {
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
    // Every page in the range goes back to being unmapped: the next touch faults
    // it in again, and a page is wiped as it is taken out, so the mapping that
    // lands there never starts out holding what this one wrote.
    let space = crate::kernel::process::space();
    let mut at = address;
    while at < end {
        crate::arch::paging::unmap(&space, at);
        at += 4096;
    }
    if end == top {
        crate::kernel::process::set_mmap_top(address);
    }
    0
}

/// Says which of a program's pages it may write. Linux takes a protection for
/// a whole range and rounds it out to the pages it covers
/// (linux-7.3.10/mm/mprotect.c, `do_mprotect_pkey`); this kernel knows read and
/// write, and refuses a protection it cannot honour rather than pretending.
pub(crate) fn mprotect(address: u64, length: usize, prot: u64) -> i64 {
    const PROT_READ: u64 = 1;
    const PROT_WRITE: u64 = 2;
    if prot & !(PROT_READ | PROT_WRITE) != 0 {
        return EINVAL;
    }
    if length == 0 {
        return EINVAL;
    }
    if !address.is_multiple_of(4096) || !(length as u64).is_multiple_of(4096) {
        return EINVAL;
    }
    if !crate::arch::paging::access_ok(address, length as u64) {
        return ENOMEM;
    }
    let space = crate::kernel::process::space();
    let end = address + length as u64;
    let mut at = address;
    while at < end {
        if !crate::arch::paging::protect(&space, at, prot & PROT_WRITE != 0) {
            return ENOMEM;
        }
        at += 4096;
    }
    0
}

pub(crate) fn brk(address: u64) -> u64 {
    if address != 0 {
        if !(HEAP_START..=HEAP_END).contains(&address) {
            return ENOMEM as u64;
        }
        crate::kernel::process::set_heap_top(address);
    }
    crate::kernel::process::heap_top()
}
