//! A queue of processes waiting for something, and a wakeup that picks one of
//! them.
//!
//! Linux keeps this in `linux-7.3.10/kernel/sched/wait.c`: a waiter is an entry
//! on a queue (`add_wait_queue` puts it at the tail, wait.c:19), and a wakeup
//! walks the queue from the head and wakes the entries in the order they
//! arrived (wait.c:93, `__wake_up_common`). That order is the point: a byte
//! written into a pipe wakes the reader that has been waiting longest, not every
//! reader there is.

use crate::kernel::process::{entry, MAX};

/// How many processes can be waiting at once. There are only `MAX` processes in
/// the table, so this can hold all of them.
pub(crate) const MAX_WAITERS: usize = MAX;

#[derive(Clone, Copy)]
struct Entry {
    used: bool,
    /// The process that is waiting.
    process: usize,
    /// What it is waiting for: a pipe, a child's pid.
    token: u64,
    /// When it joined the queue, so the oldest waiter can be found.
    seq: u64,
}

const EMPTY: Entry = Entry {
    used: false,
    process: 0,
    token: 0,
    seq: 0,
};

static mut ENTRIES: [Entry; MAX_WAITERS] = [EMPTY; MAX_WAITERS];
static mut NEXT_SEQ: u64 = 1;

/// The token a pipe's waiters share. Pids are small numbers, so a pipe's token
/// cannot be mistaken for one.
pub(crate) const fn pipe_token(which: usize) -> u64 {
    0x1000_0000 + which as u64
}

/// Puts a process on the queue, at the tail: the order the queue is walked in is
/// the order the processes asked.
pub fn add(process: usize, token: u64) {
    unsafe {
        let entries = core::ptr::addr_of_mut!(ENTRIES) as *mut Entry;
        for index in 0..MAX_WAITERS {
            let entry = &mut *entries.add(index);
            if entry.used {
                continue;
            }
            *entry = Entry {
                used: true,
                process,
                token,
                seq: NEXT_SEQ,
            };
            NEXT_SEQ += 1;
            return;
        }
    }
}

/// Takes a process off the queue, wherever it is on it.
pub fn remove(process: usize) {
    unsafe {
        let entries = core::ptr::addr_of_mut!(ENTRIES) as *mut Entry;
        for index in 0..MAX_WAITERS {
            let entry = &mut *entries.add(index);
            if entry.used && entry.process == process {
                entry.used = false;
                return;
            }
        }
    }
}

/// The process that has been waiting longest for this token.
pub fn oldest(token: u64) -> Option<usize> {
    let mut best: Option<Entry> = None;
    let entries = core::ptr::addr_of!(ENTRIES) as *const Entry;
    for index in 0..MAX_WAITERS {
        let entry = unsafe { *entries.add(index) };
        if !entry.used || entry.token != token {
            continue;
        }
        if best.is_none_or(|taken| entry.seq < taken.seq) {
            best = Some(entry);
        }
    }
    best.map(|entry| entry.process)
}

/// Wakes one process waiting for this token: the one that asked first. This is
/// the wakeup a pipe write makes, and what keeps one byte for one reader
/// (linux-7.3.10/kernel/sched/wait.c:93, `__wake_up_common` with one exclusive
/// waiter).
pub fn wake_one(token: u64) -> bool {
    let Some(process) = oldest(token) else {
        return false;
    };
    remove(process);
    unsafe {
        let waiting = entry(process);
        (*waiting).woken = 3;
        (*waiting).waiting = false;
        (*waiting).waiting_on = 0;
    }
    true
}

/// Wakes everything waiting for this token: what a pipe that nobody will write
/// into any more does, because every reader has to hear it.
pub fn wake_all(token: u64) -> usize {
    let mut woken = 0;
    while wake_one(token) {
        woken += 1;
    }
    woken
}

/// Wakes everything on the queue, whatever it is waiting for. This is what a
/// terminal interrupt does: the signal is for the group, not for one wait.
pub fn wake_everyone() -> usize {
    let mut woken = 0;
    unsafe {
        let entries = core::ptr::addr_of_mut!(ENTRIES) as *mut Entry;
        for index in 0..MAX_WAITERS {
            let entry = &mut *entries.add(index);
            if !entry.used {
                continue;
            }
            let waiting = crate::kernel::process::entry(entry.process);
            (*waiting).woken = 4;
            (*waiting).waiting = false;
            (*waiting).waiting_on = 0;
            entry.used = false;
            woken += 1;
        }
    }
    woken
}
