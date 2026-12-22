//! Signals.
//!
//! Linux keeps this in `linux-7.3.10/kernel/signal.c`: `rt_sigaction`
//! (kernel/signal.c:4704) records the handler, and `set_current_blocked`
//! (kernel/signal.c:3281) sets what the process has blocked.

use crate::arch::Context;
use crate::kernel::process::{entry, running};

/// The handler and the return code a program installed for a signal, if any.
pub fn handler(signal: u64) -> Option<(u64, u64)> {
    if !(1..=64).contains(&signal) {
        return None;
    }
    unsafe {
        let process = &mut *entry(running());
        if process.handlers[signal as usize] == 0 {
            return None;
        }
        Some((
            process.handlers[signal as usize],
            process.restorers[signal as usize],
        ))
    }
}

/// The handler a process in a slot installed, for the callers that deliver a
/// signal to a process that is not the one running now.
pub fn handler_of(index: usize, signal: u64) -> Option<(u64, u64)> {
    if !(1..=64).contains(&signal) {
        return None;
    }
    let process = unsafe { &*entry(index) };
    if process.handlers[signal as usize] == 0 {
        return None;
    }
    Some((
        process.handlers[signal as usize],
        process.restorers[signal as usize],
    ))
}

/// Records the handler a program installed for a signal, the way Linux's
/// `do_sigaction` (kernel/signal.c) does: a signal number out of range, or one
/// that cannot be caught at all (SIGKILL, SIGSTOP), is refused with EINVAL.
pub fn set_handler(signal: u64, handler: u64, restorer: u64) -> bool {
    const SIGKILL: u64 = 9;
    const SIGSTOP: u64 = 19;
    if !(1..=64).contains(&signal) || signal == SIGKILL || signal == SIGSTOP {
        return false;
    }
    unsafe {
        let process = &mut *entry(running());
        process.handlers[signal as usize] = handler;
        process.restorers[signal as usize] = restorer;
    }
    true
}

/// The set of signals this process has blocked, as one bit per signal.
pub fn sigmask() -> u64 {
    unsafe { (*entry(running())).sigmask }
}

pub fn set_sigmask(mask: u64) {
    unsafe {
        (*entry(running())).sigmask = mask;
    }
}

/// Remembers where a program was, so a signal handler can return to it.
pub fn set_interrupted(context: Context) {
    unsafe {
        let process = &mut *entry(running());
        process.interrupted = context;
        process.interrupted_at = 1;
        process.interrupted_call = true;
    }
}

/// Where the program was when a handler was called, and whether the call it was
/// in the middle of has to be told that it was interrupted.
pub fn interrupted() -> Option<(Context, bool)> {
    unsafe {
        let process = &mut *entry(running());
        if process.interrupted_at == 0 {
            return None;
        }
        process.interrupted_at = 0;
        let call = process.interrupted_call;
        process.interrupted_call = false;
        Some((process.interrupted, call))
    }
}
