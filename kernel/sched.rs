//! Handing the machine from one process to another.
//!
//! What a process is, how it is made and how it ends is in `process`; this is
//! the part that decides which one runs, how it is given the machine and how it
//! is taken away. Linux keeps the same two ideas in `kernel/sched/` and
//! `kernel/fork.c`.

use crate::arch::paging::{self, Space};
use crate::arch::Context;
use crate::kernel::process::{entry, running, CURRENT, MAX};

pub fn preempt(context: Context) -> Option<(Space, Context)> {
    let me = running();
    unsafe {
        (*entry(me)).context = context;
    }
    let index = next_runnable(me)?;
    if index == me {
        return None;
    }
    unsafe {
        CURRENT = index;
    }
    let process = unsafe { *entry(index) };
    // The next process's thread pointer goes with it.
    crate::arch::usermode::set_fs_base(process.fs_base);
    Some((process.space, process.context))
}

/// The next slot after `from` that could run: in use, not ended, not waiting.
pub(crate) fn next_runnable(from: usize) -> Option<usize> {
    for step in 1..=MAX {
        let index = (from + step) % MAX;
        let process = unsafe { *entry(index) };
        if process.used && !process.exited && !process.waiting && !process.stopped {
            return Some(index);
        }
    }
    None
}

/// Ends the running process. A parent waiting for it gets the machine back
/// with this process's pid as the result of its wait.
pub fn resume_at(index: usize) -> ! {
    let process = unsafe { *entry(index) };
    crate::arch::usermode::set_fs_base(process.fs_base);
    crate::arch::usermode::resume(&process.context)
}

/// Stops the running process until something wakes it, and gives the machine to
/// another one. It comes back at the system call it was making, which is how a
/// program that is waiting for a pipe starts again.
pub fn block(context: &Context) -> ! {
    unsafe {
        let me = entry(running());
        (*me).waiting = true;
        (*me).waiting_on = 0;
        (*me).context = *context;
    }
    loop {
        if let Some(index) = next_runnable(running()) {
            unsafe {
                CURRENT = index;
                let next = *entry(index);
                paging::enter(&next.space);
                resume_at(index)
            }
        }
        // Nothing else can run: wait for the clock and look again.
        crate::arch::interrupts::wait_for_interrupt();
    }
}

/// Wakes every process that is waiting for something other than a child.
pub fn wake_waiters() {
    for index in 0..MAX {
        unsafe {
            let process = entry(index);
            if (*process).used && (*process).waiting && (*process).waiting_on == 0 {
                (*process).waiting = false;
            }
        }
    }
}
