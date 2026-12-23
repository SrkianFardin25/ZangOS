//! Copying a process.
//!
//! Linux keeps this in `linux-7.3.10/kernel/fork.c`: `kernel_clone`
//! (kernel/fork.c:2752) makes the new task, `copy_mm` (kernel/fork.c:1561)
//! gives it its own memory with the parent's contents in it.

use crate::arch::paging;
use crate::arch::Context;
use crate::kernel::process::{entry, running, Process, EMPTY, MAX, NEXT_PID};

/// Copies a process: a new address space with the same memory in it, and the
/// same registers, except that the copy returns zero.
pub fn fork(context: &Context) -> Result<u64, ()> {
    let parent = unsafe { *entry(running()) };
    let mut slot = MAX;
    for index in 1..MAX {
        if !unsafe { (*entry(index)).used } {
            slot = index;
            break;
        }
    }
    if slot == MAX {
        return Err(());
    }
    let before = crate::mm::page_alloc::in_use();
    let space = paging::create().ok_or(())?;
    paging::share_window(&parent.space, &space);
    crate::lib::print_line(&format_args!(
        "FRAMES: the copy took {} frames",
        crate::mm::page_alloc::in_use() - before
    ));
    // The child holds the same pipe ends as the parent, so each one is an end
    // more: a reader must not think the writer is gone while the child has it.
    for entry in parent.fds.iter() {
        crate::kernel::syscall::pipe_hold(entry);
    }
    let mut child_context = *context;
    child_context.rax = 0;
    let pid = unsafe { NEXT_PID };
    unsafe {
        entry(slot).write(Process {
            used: true,
            pid,
            parent: parent.pid,
            // A child starts in its parent's group; a shell that wants a job of
            // its own moves it with `setpgid`.
            pgid: parent.pgid,
            space,
            // A copy of a process has the same descriptors open as the one it
            // was copied from.
            fds: parent.fds,
            fs_base: parent.fs_base,
            cwd: parent.cwd,
            // A copy runs as the process it was copied from does.
            uid: parent.uid,
            gid: parent.gid,
            nice: parent.nice,
            // A child starts level with its parent rather than at zero, or a
            // program that forks would hand its children a share of the machine
            // its own work never earned (linux-7.3.10/kernel/sched/fair.c,
            // `task_fork_fair`: the child is placed where the parent is).
            vruntime: parent.vruntime,
            context: child_context,
            heap_top: parent.heap_top,
            mmap_top: parent.mmap_top,
            ..EMPTY
        });
        NEXT_PID += 1;
        // How many children this process still has: a wait that answers that it
        // has none can be checked against it.
        (*entry(running())).live_children += 1;
    }
    Ok(pid)
}
