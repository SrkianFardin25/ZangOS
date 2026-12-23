//! Ending a process, and the wait a parent makes for it.
//!
//! Linux keeps this in `linux-7.3.10/kernel/exit.c`: `do_exit` for the process
//! that ends, `do_wait` for the parent that asks, and `wait_task_zombie` for
//! the case where the child has already ended and only its status is left.

use crate::arch::paging;
use crate::arch::Context;
use crate::kernel::process::{current, entry, running, Process, CURRENT, EMPTY, MAX, NO_CHILD};

/// Waits for a child: `wanted` is its pid, or anything at or below zero for
/// any child. If the child has already ended, its status is written to
/// `status_at` and its pid comes back. If it has not run yet, the kernel gives
/// it the machine and this call does not return here.
pub fn wait(context: &Context, wanted: i64, status_at: u64, options: u64) -> u64 {
    // WNOHANG: ask, do not wait. WUNTRACED: also report a child that stops, not
    // only one that ends (linux-7.3.10/kernel/exit.c, `wait_consider_task`).
    let no_hang = options & 1 != 0;
    let untraced = options & crate::kernel::process::WUNTRACED != 0;
    let me = current();
    // `news` is a child this call has something to say about; `any` is a child
    // it has none about, which is still a reason to wait rather than to answer
    // that there is no child at all.
    let mut news = None;
    let mut any = None;
    for index in 0..MAX {
        let process = unsafe { *entry(index) };
        if !process.used || process.parent != me {
            continue;
        }
        if wanted > 0 && process.pid as i64 != wanted {
            continue;
        }
        if process.exited {
            news = Some(index);
            break;
        }
        // A stopped child is only a child this call has something to say about
        // when the caller asked to hear about stops. Without WUNTRACED the
        // parent keeps waiting for the child to end.
        if process.stopped {
            if untraced {
                news = Some(index);
                break;
            }
            any.get_or_insert(index);
            continue;
        }
        any.get_or_insert(index);
    }
    let Some(index) = news.or(any) else {
        return NO_CHILD;
    };
    let child = unsafe { *entry(index) };
    // A stopped child that this call was not asked about: there is nothing to
    // say yet, so a caller that did not want to wait is told so and one that did
    // keeps waiting for the child to end.
    if child.stopped && !untraced {
        if no_hang {
            return 0;
        }
        unsafe {
            let parent = entry(running());
            (*parent).status_at = status_at;
            (*parent).wait_options = options;
        }
        crate::kernel::sched::block_on(context, child.pid)
    }
    if child.stopped {
        if child.stop_reported {
            // Already told: there is no more news about this stop.
            if no_hang {
                return 0;
            }
            unsafe {
                let parent = entry(running());
                (*parent).waiting = true;
                (*parent).waiting_on = 0;
                (*parent).wait_options = options;
                (*parent).context = *context;
            }
            crate::kernel::sched::block(context)
        }
        unsafe {
            let parent = entry(running());
            (*parent).waiting = false;
            (*parent).waiting_on = 0;
            paging::write_word(
                &crate::kernel::process::space(),
                status_at,
                child.status as u64,
            );
            (*entry(index)).stop_reported = true;
        }
        return child.pid;
    }
    if child.exited {
        unsafe {
            let parent = entry(running());
            (*parent).waiting = false;
            paging::write_word(
                &crate::kernel::process::space(),
                status_at,
                encode(child.status) as u64,
            );
            entry(index).write(EMPTY);
            if (*parent).live_children > 0 {
                (*parent).live_children -= 1;
            }
            // The child is gone for good now, so its memory goes back to be
            // handed to the next process instead of being lost.
            crate::arch::paging::destroy(child.space);
        }
        unsafe {
            (*entry(running())).waits.2 += 1;
        }
        return child.pid;
    }
    // Asked not to wait, and the child has not ended: there is no news yet.
    if no_hang {
        return 0;
    }
    if child.sleeping_until != 0 {
        // The child is asleep, so it cannot be given the machine now: the
        // parent waits for the clock to wake it, and whoever else can run does.
        unsafe {
            let parent = entry(running());
            (*parent).status_at = status_at;
            (*parent).wait_options = options;
        }
        crate::kernel::sched::block_on(context, child.pid)
    }
    unsafe {
        let parent = entry(running());
        (*parent).waits.0 += 1;
        (*parent).waiting = true;
        (*parent).waiting_on = child.pid;
        (*parent).wait_options = options;
        (*parent).status_at = status_at;
        (*parent).context = *context;
        // The timer must not fall between setting CURRENT and `resume_at`: it
        // saves the interrupted process's registers into the slot CURRENT
        // names, so the parent's registers would land in the child's slot and
        // the child would wake up as its own parent. Interrupts stay off until
        // `resume_at`, which puts the flag back from the context it resumes.
        core::arch::asm!("cli", options(nomem, nostack));
        CURRENT = index;
        paging::enter(&child.space);
    }
    crate::kernel::sched::resume_at(index)
}

/// Reads a word out of a program's memory, for a diagnostic. A byte on a page
/// that is not mapped reads as zero rather than faulting.
fn word_at(space: &crate::arch::paging::Space, address: u64) -> u32 {
    let mut value = 0u32;
    for byte in 0..4u64 {
        let at = paging::physical(space, address + byte);
        if at == 0 {
            return value;
        }
        value |= (unsafe { core::ptr::read_volatile(at as *const u8) } as u32) << (byte * 8);
    }
    value
}

/// Checks that the answer a `wait4` is about to give a program can be true, and
/// stops the kernel with what it knows when it cannot.
///
/// Two things have to hold when the answer is handed over: the parent is no
/// longer marked as waiting, and the answer agrees with the table about its
/// children. A parent that is still marked as waiting was never handed the
/// answer; an answer that names a pid must name a child that has ended or
/// stopped; an answer that says there is nothing to report must not hide a
/// child that has ended. When one of them does not hold the kernel has lost
/// track of a wait, and the program is about to act on an answer it did not
/// ask for, so this stops here instead of letting it run on.
pub fn check_answer(answer: u64, wanted: i64, status_at: u64, options: u64) {
    let me = running();
    let parent = unsafe { *entry(me) };
    // The child this answer should be about, and the first one that has ended
    // and could be reported.
    let mut child: Option<Process> = None;
    let mut ended: Option<Process> = None;
    for index in 0..MAX {
        let process = unsafe { *entry(index) };
        if !process.used || process.parent != parent.pid {
            continue;
        }
        if wanted > 0 && process.pid as i64 != wanted {
            continue;
        }
        if child.is_none() {
            child = Some(process);
        }
        if process.exited && ended.is_none() {
            ended = Some(process);
        }
    }
    let named = if answer > 0 && answer != NO_CHILD {
        Some(answer)
    } else {
        None
    };
    let named_child = named.and_then(|pid| {
        for index in 0..MAX {
            let process = unsafe { *entry(index) };
            if process.used && process.pid == pid {
                return Some(process);
            }
        }
        None
    });
    // A pid this answer names is fine when the child has already been reaped by
    // this very call, so the slot is empty; it is wrong only when the pid still
    // names a child that is running.
    // A wait that answers that there is no child, or that there is nothing to
    // report although it was ready to wait, while the process still has a live
    // child, has lost track of that child: it is in the table and this call did
    // not see it.
    let lost =
        parent.live_children > 0 && (answer == NO_CHILD || (answer == 0 && options & 1 == 0));
    let wrong_pid = named_child
        .map(|c| !c.exited && !c.stopped)
        .unwrap_or(false);
    let hidden = named.is_none() && ended.is_some();
    if !parent.waiting && !wrong_pid && !hidden && !lost {
        return;
    }
    let space = crate::kernel::process::space();
    crate::lib::print_line(&format_args!(
        "WAITCHK: the answer to a wait cannot be true"
    ));
    crate::lib::print_line(&format_args!(
        "WAITCHK: parent pid {} running {} waiting {} waiting_on {} status_at {:#x} word {:#x}",
        parent.pid,
        me,
        parent.waiting,
        parent.waiting_on,
        parent.status_at,
        word_at(&space, parent.status_at)
    ));
    crate::lib::print_line(&format_args!(
        "WAITCHK: answer {} wanted {} status_at {:#x} asked {:#x} waiting {} live_children {} lost {}",
        answer,
        wanted,
        status_at,
        parent.status_at,
        parent.waiting,
        parent.live_children,
        lost
    ));
    crate::lib::print_line(&format_args!(
        "WAITCHK: saved rip {:#x} rsp {:#x} rax {:#x}",
        parent.context.rip, parent.context.rsp, parent.context.rax
    ));
    match child {
        Some(c) => crate::lib::print_line(&format_args!(
            "WAITCHK: child pid {} exited {} stopped {} status {} waiting {} sleeping_until {}",
            c.pid, c.exited, c.stopped, c.status, c.waiting, c.sleeping_until
        )),
        None => crate::lib::print_line(&format_args!("WAITCHK: no child of this parent")),
    }
    match ended {
        Some(c) => crate::lib::print_line(&format_args!(
            "WAITCHK: child that ended pid {} status {} never reported",
            c.pid, c.status
        )),
        None => crate::lib::print_line(&format_args!("WAITCHK: no child has ended")),
    }
    // The whole table, so the next run does not need another instrument to say
    // what the kernel could see at the moment it gave a wrong answer.
    for index in 0..MAX {
        let process = unsafe { *entry(index) };
        if !process.used {
            continue;
        }
        crate::lib::print_line(&format_args!(
            "WAITCHK: slot {} pid {} parent {} exited {} stopped {} waiting {} on {}",
            index,
            process.pid,
            process.parent,
            process.exited,
            process.stopped,
            process.waiting,
            process.waiting_on
        ));
    }
    crate::arch::interrupts::stop()
}

/// Ends the running process. A parent waiting for it gets the machine back
/// with this process's pid as the result of its wait.
pub fn exit(status: i64) -> ! {
    let index = running();
    let me = unsafe { *entry(index) };
    // How much of the program's memory the kernel had to map because the
    // program touched it, rather than up front: a page fault is what a program
    // pays for the memory it uses, and the count is how a test sees it.
    if me.demand > 0 {
        crate::lib::print_line(&format_args!("DEMAND: {} pages on the fault", me.demand));
    }
    // The ends this process held go with it, or a pipe would stay open for ever
    // and a reader would wait for a writer that is already gone.
    for entry in me.fds.iter() {
        crate::kernel::syscall::pipe_drop(entry);
    }
    unsafe {
        (*entry(index)).exited = true;
        (*entry(index)).status = status;
    }
    for other in 0..MAX {
        let parent = unsafe { *entry(other) };
        if !parent.used || parent.pid != me.parent || !parent.waiting {
            continue;
        }
        if parent.waiting_on != me.pid {
            continue;
        }
        // The parent leaves the wait queue the same way any other waiter does.
        crate::kernel::sched::wait::remove(other);
        unsafe {
            // The parent asked for the status at an address in its own program.
            // Anything else is a stale record from a wait that has already been
            // answered, and writing there would put four bytes in the middle of
            // the parent's memory.
            if (paging::WINDOW..paging::WINDOW + paging::WINDOW_BYTES).contains(&parent.status_at) {
                paging::write_word(&parent.space, parent.status_at, encode(status) as u64);
            }
            let back = entry(other);
            (*back).waiting = false;
            (*back).status_at = 0;
            (*back).context.rax = me.pid;
            // The same window as in wait: from CURRENT until `resume_at` the
            // timer would save the registers of the process that is ending into
            // the parent's slot, and the parent would wake up as the child.
            core::arch::asm!("cli", options(nomem, nostack));
            CURRENT = other;
            paging::enter(&parent.space);
            // This process has been waited for: its slot is free and its
            // memory goes back, or a shell that runs a thousand commands would
            // keep a thousand windows and run the machine out of frames.
            entry(index).write(EMPTY);
        }
        crate::arch::paging::destroy(me.space);
        // The thread pointer and the kernel stack belong to the process that is
        // about to run, not to the one that has just ended: resume_at puts both
        // back.
        crate::kernel::sched::resume_at(other)
    }
    // Nobody was waiting for this process, but another one may be runnable:
    // give it the machine rather than stopping the whole system.
    if let Some(index) = crate::kernel::sched::next_runnable(index) {
        let next = unsafe { *entry(index) };
        unsafe {
            CURRENT = index;
            paging::enter(&next.space);
        }
        crate::kernel::sched::resume_at(index)
    }
    crate::arch::interrupts::stop()
}

/// The status a parent reads, in the shape Linux uses: the exit code in the
/// second byte.
fn encode(status: i64) -> i32 {
    ((status as i32) & 0xff) << 8
}
