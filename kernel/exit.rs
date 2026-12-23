//! Ending a process, and the wait a parent makes for it.
//!
//! Linux keeps this in `linux-7.3.10/kernel/exit.c`: `do_exit` for the process
//! that ends, `do_wait` for the parent that asks, and `wait_task_zombie` for
//! the case where the child has already ended and only its status is left.

use crate::arch::paging;
use crate::arch::Context;
use crate::kernel::process::{current, entry, running, CURRENT, EMPTY, MAX, NO_CHILD};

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
        unsafe {
            let parent = entry(running());
            (*parent).waits.3 += 1;
        }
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

/// Ends the running process. A parent waiting for it gets the machine back
/// with this process's pid as the result of its wait.
pub fn exit(status: i64) -> ! {
    let index = running();
    let me = unsafe { *entry(index) };
    // How much of the program's memory the kernel had to map because the
    // program touched it, rather than up front: a page fault is what a program
    // pays for the memory it uses, and the count is how a test sees it.
    if me.waits != (0, 0, 0, 0) || me.woken != 0 {
        crate::lib::print_line(&format_args!(
            "WAITS: pid {} handoff {} block {} news {} none {} woken {}",
            me.pid, me.waits.0, me.waits.1, me.waits.2, me.waits.3, me.woken
        ));
    }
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
            let stored = if (paging::WINDOW..paging::WINDOW + paging::WINDOW_BYTES)
                .contains(&parent.status_at)
            {
                let at = paging::physical(&parent.space, parent.status_at);
                if at == 0 {
                    0xdead
                } else {
                    core::ptr::read_volatile(at as *const u32) as u64
                }
            } else {
                0xbeef
            };
            crate::lib::print_line(&format_args!(
                "WAKE: child {} -> parent {} status_at 0x{:x} stored 0x{:x}",
                me.pid, parent.pid, parent.status_at, stored
            ));
            (*back).woken = 1;
            (*back).waiting = false;
            (*back).status_at = 0;
            (*back).context.rax = me.pid;
            // The same window as in wait: from CURRENT until `resume_at` the
            // timer would save the registers of the process that is ending into
            // the parent's slot, and the parent would wake up as the child.
            crate::kernel::sched::RESUME_FROM = 2;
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
        unsafe {
            crate::kernel::sched::RESUME_FROM = 5;
        }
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
