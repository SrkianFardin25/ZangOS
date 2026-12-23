//! Who runs next, and how the machine changes hands.
//!
//! Linux keeps the choice apart from what a process is (`kernel/sched/` beside
//! the process table). The same split here: `kernel::process` owns the table
//! and everything a process is, this module owns the choice of which one gets
//! the machine and the switch itself. Switching is cooperative for now: a
//! parent gives the machine up in wait4, a child gives it back when it exits,
//! and the timer takes it from a program that never yields.

use crate::arch::paging::{self, Space};
use crate::arch::Context;
use crate::kernel::process::{self, entry, Process, MAX};

/// Whether a process could run now: in use, not ended, not waiting, not
/// stopped, not asleep.
fn runnable(process: &Process) -> bool {
    process.used
        && !process.exited
        && !process.waiting
        && !process.stopped
        && process.sleeping_until == 0
}

/// The process that should run next: the runnable one that has used the least
/// of the machine for what it is owed, and among equals the one after `from` so
/// that two equal processes take turns. That is the choice fair scheduling
/// makes (linux-7.3.10/kernel/sched/fair.c:2225, `update_curr` keeps the
/// running total, and the entity with the smallest one is picked next).
pub fn next_runnable(from: usize) -> Option<usize> {
    let mut best: Option<usize> = None;
    for step in 1..=MAX {
        let index = (from + step) % MAX;
        let process = unsafe { *entry(index) };
        if !runnable(&process) {
            continue;
        }
        best = match best {
            None => Some(index),
            Some(taken) => {
                let other = unsafe { *entry(taken) };
                if process.vruntime < other.vruntime {
                    Some(index)
                } else {
                    Some(taken)
                }
            }
        };
    }
    best
}

/// Gives the machine to a process: its own thread pointer first, then its
/// registers.
/// DEBUG: which call site is resuming, so a resume of a process that is still
/// marked as waiting can be traced to the code that did it.
pub static mut RESUME_FROM: u64 = 0;

pub fn resume_at(index: usize) -> ! {
    let process = unsafe { *entry(index) };
    let from = unsafe { core::ptr::read_volatile(core::ptr::addr_of!(RESUME_FROM)) };
    unsafe {
        core::ptr::write_volatile(core::ptr::addr_of_mut!(RESUME_FROM), 0);
    }
    if process.waiting {
        crate::lib::print_line(&format_args!(
            "RESUME: pid {} from {} while waiting (on {})",
            process.pid, from, process.waiting_on
        ));
    }
    process::own_kernel_stack(index);
    crate::arch::usermode::set_fs_base(process.fs_base);
    crate::arch::usermode::resume_current(&process.context)
}

/// Stops the running process until something wakes it, and gives the machine to
/// another one. It comes back at the system call it was making, which is how a
/// program that is waiting for a pipe starts again.
pub fn block(context: &Context) -> ! {
    block_on(context, 0)
}

/// Blocks the running process until something wakes it, recording what it waits
/// for: a child's pid, or zero for anything. A process that ends the wait finds
/// it by that number.
pub fn block_on(context: &Context, waiting_on: u64) -> ! {
    unsafe {
        let me = entry(process::running());
        (*me).waiting = true;
        (*me).waiting_on = waiting_on;
        (*me).context = *context;
    }
    // The process joins the queue in the order it asked, so the wakeup that
    // picks one waiter can pick the one that has waited longest
    // (linux-7.3.10/kernel/sched/wait.c:19, `add_wait_queue`).
    crate::kernel::sched::wait::add(process::running(), waiting_on);
    loop {
        // A signal typed at the terminal is for a group of processes, and one
        // of them may be blocked here, on a pipe or on a child: it is handed to
        // the group from this loop, where the kernel is in a process's own
        // context and not on an interrupt.
        crate::drivers::tty::n_tty::deliver(false);
        if let Some(index) = next_runnable(process::running()) {
            unsafe {
                // The switch is one step: no timer between choosing the next
                // process and `resume_at`, or the registers of the process that
                // is being put aside are saved into the slot just handed to the
                // next one, and it wakes up with the wrong registers.
                core::arch::asm!("cli", options(nomem, nostack));
                process::set_running(index);
                let next = *entry(index);
                paging::enter(&next.space);
                resume_at(index)
            }
        }
        // Nothing else can run: wait for the clock and look again.
        crate::arch::interrupts::wait_for_interrupt();
    }
}

/// Wakes one process waiting for this token, the one that asked first.
pub fn wake_one(token: u64) -> bool {
    crate::kernel::sched::wait::wake_one(token)
}

/// Wakes everything waiting for this token.
pub fn wake_all(token: u64) -> usize {
    crate::kernel::sched::wait::wake_all(token)
}

/// Hands the machine to the next runnable process, if there is one. Called from
/// the timer, with the registers the program was interrupted at. The address
/// space and the index of the process that gets the machine come back together:
/// the caller has to enter the space and resume through `resume_at`, which also
/// gives the process its own kernel stack. A process resumed without one builds
/// its system calls on the stack of the process that was interrupted, and the
/// two of them then run on the same frames.
pub fn preempt(context: Context) -> Option<(Space, usize)> {
    let me = process::running();
    unsafe {
        (*entry(me)).context = context;
    }
    // The tick this process just used is charged to it before anyone is chosen,
    // or the process that has been running longest would look as cheap as one
    // that has not run at all.
    process::charge(1, process::weight(process::nice()));
    let index = next_runnable(me)?;
    if index == me {
        return None;
    }
    process::set_running(index);
    let process: Process = unsafe { *entry(index) };
    Some((process.space, index))
}

/// Puts the running process to sleep until `until`, a tick of the clock, and
/// gives the machine to whoever else can run. The clock wakes it, and it comes
/// back with zero as the result of the call it was making.
pub fn sleep(context: &Context, until: u64) -> ! {
    unsafe {
        let me = entry(process::running());
        (*me).sleeping_until = until;
        (*me).waiting = true;
        (*me).waiting_on = 0;
        (*me).context = *context;
    }
    loop {
        // A signal typed at the terminal is for a group of processes, and one
        // of them may be blocked here, on a pipe or on a child: it is handed to
        // the group from this loop, where the kernel is in a process's own
        // context and not on an interrupt.
        crate::drivers::tty::n_tty::deliver(false);
        if let Some(index) = next_runnable(process::running()) {
            unsafe {
                // The switch is one step: no timer between choosing the next
                // process and `resume_at`, or the registers of the process that
                // is being put aside are saved into the slot just handed to the
                // next one, and it wakes up with the wrong registers.
                core::arch::asm!("cli", options(nomem, nostack));
                process::set_running(index);
                let next = *entry(index);
                paging::enter(&next.space);
                core::ptr::write_volatile(core::ptr::addr_of_mut!(RESUME_FROM), 6);
                resume_at(index)
            }
        }
        crate::arch::interrupts::wait_for_interrupt();
    }
}

/// Wakes every process whose sleep is over, with zero as the result of the call
/// it was making. Called from the clock, where the moment it waited for came.
pub fn wake_due(now: u64) {
    for index in 0..MAX {
        unsafe {
            let process = entry(index);
            if (*process).used && (*process).sleeping_until != 0 && now >= (*process).sleeping_until
            {
                (*process).sleeping_until = 0;
                (*process).woken = 2;
                (*process).waiting = false;
                (*process).waiting_on = 0;
                (*process).context.rax = 0;
            }
        }
    }
}
