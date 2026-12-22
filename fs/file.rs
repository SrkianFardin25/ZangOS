//! The open files of a process.
//!
//! Linux keeps this in `linux-7.3.10/fs/file.c`: the table of open files, the
//! descriptor numbers that index it, and `close`, `dup2` and `fcntl` on top.

use crate::kernel::syscall::*;
#[allow(unused_imports)]
use crate::kernel::syscall::{pipe_drop, pipe_hold, pipe_of, PIPES};

#[derive(Clone, Copy)]
pub(crate) struct OpenFile {
    pub file: usize,
    pub offset: usize,
    pub open: bool,
    /// Which pipe this descriptor is an end of, when it is one.
    pub pipe: usize,
    /// Whether it is the end a program writes into.
    pub writing: bool,
}

pub(crate) const MAX_FDS: usize = 16;

/// The file number a descriptor that is the terminal carries: it is not a file
/// on the disk, so it has no index in the filesystem.
pub(crate) const CONSOLE_FILE: usize = usize::MAX;

pub(crate) const CLOSED: OpenFile = OpenFile {
    file: 0,
    offset: 0,
    open: false,
    pipe: usize::MAX,
    writing: false,
};

pub(crate) fn open_file(slot: usize) -> Option<bool> {
    if slot >= MAX_FDS {
        return None;
    }
    unsafe {
        let table = crate::kernel::process::fds() as *const OpenFile;
        Some((*table.add(slot)).open)
    }
}

/// Whether a descriptor is open.
pub(crate) fn is_open(fd: u64) -> bool {
    let slot = fd as usize;
    if slot >= MAX_FDS {
        return false;
    }
    let table = crate::kernel::process::fds() as *const OpenFile;
    unsafe { (*table.add(slot)).open }
}

/// Whether a descriptor is the terminal rather than a file on the disk.
pub(crate) fn is_terminal(fd: u64) -> bool {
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
pub(crate) fn is_terminal_name(name: &str) -> bool {
    matches!(
        name,
        "dev/tty" | "dev/console" | "dev/stdin" | "dev/stdout" | "dev/stderr"
    )
}

/// What the descriptor table holds, for a fault that has to be explained.
pub(crate) fn dump_fds() {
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

pub(crate) fn close(fd: u64) -> i64 {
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

pub(crate) fn dup2(from: u64, to: u64) -> u64 {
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

pub(crate) fn fcntl(fd: u64, request: u64, argument: u64) -> i64 {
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
