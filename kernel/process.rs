//! The process table.
//!
//! One slot per process: its address space, the registers it comes back to,
//! and how it ended. The kernel itself is not a process. What a process is
//! lives here; who runs next is `kernel::sched`.
//!
//! The table itself stays in this one file on purpose. Linux spreads the same
//! job over `linux-7.3.10/kernel/fork.c` (making a task),
//! `linux-7.3.10/kernel/exit.c` (ending one) and `linux-7.3.10/kernel/sched/core.c`
//! (picking the next), but this kernel keeps a fixed array of `MAX` slots with
//! no allocator, so the slots, the id counter and the current pointer cannot
//! move away from the code that walks them.

use crate::arch::paging::{self, Space};

pub use crate::arch::Context;
pub use crate::fs::fs_struct::{cwd, fds, fs_base, set_cwd, set_fs_base};
pub use crate::mm::mmap::{heap_top, mmap_top, set_heap_top, set_mmap_top};

const NO_CONTEXT: Context = Context {
    rax: 0,
    rbx: 0,
    rcx: 0,
    rdx: 0,
    rsi: 0,
    rdi: 0,
    rbp: 0,
    r8: 0,
    r9: 0,
    r10: 0,
    r11: 0,
    r12: 0,
    r13: 0,
    r14: 0,
    r15: 0,
    rip: 0,
    rsp: 0,
    rflags: 0,
};

#[derive(Clone, Copy)]
pub(crate) struct Process {
    pub(crate) used: bool,
    pub(crate) pid: u64,
    pub(crate) parent: u64,
    /// The group this process belongs to. A terminal sends its interrupt to a
    /// group, not to one process (linux-7.3.10/drivers/tty/n_tty.c:1044,
    /// `__isig`, which signals `tty_get_pgrp(tty)`), so a pipeline is ended as
    /// a whole instead of one program at a time.
    pub(crate) pgid: u64,
    pub(crate) exited: bool,
    /// A process the terminal stopped. It keeps its memory and its place; it
    /// just does not get the machine until it is continued.
    pub(crate) stopped: bool,
    /// The base of this process's thread pointer. It lives in a register of the
    /// machine, not in memory, so it is kept here and put back whenever the
    /// machine is handed to this process - otherwise one program's thread
    /// pointer follows another program into its own code.
    pub(crate) fs_base: u64,
    /// The directory this process is working in, as the id a child entry names
    /// as its parent.
    pub(crate) cwd: u32,
    /// The identity this process runs as, and the group it belongs to. They
    /// are what a permission check is made against (linux-7.3.10/fs/namei.c:438,
    /// `acl_permission_check`, which compares the file's owner with the
    /// caller's) and what `getuid` reports.
    pub(crate) uid: u32,
    pub(crate) gid: u32,
    /// How much of the machine this process is owed, and how much it has had.
    /// The nice value is the number a person sets (-20 most, 19 least) and the
    /// weight is what that value means to the scheduler; `vruntime` is the time
    /// it has used, charged by weight, and the scheduler runs the process with
    /// the smallest one (linux-7.3.10/kernel/sched/fair.c:2225, `update_curr`,
    /// and :303, `calc_delta_fair`, which scales the charge by the weight).
    pub(crate) nice: i32,
    pub(crate) vruntime: u64,
    /// Whether the parent has already been told about this stop. A stop is
    /// news once: a parent that asks again hears nothing new, the way it would
    /// from any other system.
    pub(crate) stop_reported: bool,
    pub(crate) status: i64,
    pub(crate) waiting: bool,
    pub(crate) waiting_on: u64,
    /// What the parent asked to hear about when it went to wait: a stop is news
    /// only to a parent that passed WUNTRACED (linux-7.3.10/kernel/exit.c,
    /// `wait_consider_task`, which decides from `wo->wo_flags` whether a
    /// stopped child is reported).
    pub(crate) wait_options: u64,
    /// The tick at which a sleeping process is to be woken, or zero when it is
    /// not asleep.
    pub(crate) sleeping_until: u64,
    pub(crate) status_at: u64,
    pub(crate) space: Space,
    pub(crate) context: Context,
    /// The block a copy from a file is in the middle of handing to a pipe. It
    /// belongs to the process, not to the call, so a call that is stopped for
    /// room starts again where it was instead of reading the block a second
    /// time or losing the part that did not fit.
    pub(crate) pending: [u8; crate::kernel::syscall::SENDFILE_BLOCK],
    pub(crate) pending_len: u16,
    pub(crate) pending_off: u16,
    /// Where this process's heap and mapped memory are up to. They belong to a
    /// process, not to the machine: a program that grows its heap must not move
    /// another program's.
    pub(crate) heap_top: u64,
    pub(crate) mmap_top: u64,
    /// How many pages this process has taken on a fault of its own.
    pub(crate) demand: u64,
    /// The last fault this process took, and its error code: what the exit line
    /// reports when a program ends without saying why.
    pub(crate) fault: (u64, u64),
    /// How its waits went: how many handed the machine to the child, how many
    /// put the process to sleep, and how many answered without waiting.
    pub(crate) waits: (u64, u64, u64),
    /// The handler a program asked to be called for a signal, and the code the
    /// kernel returns through when it does, indexed by signal number.
    /// The files this process has open. A descriptor belongs to the program
    /// that opened it: another program's opens must not appear in it, and a
    /// program that replaces itself must not take the shell's away.
    pub(crate) fds: [crate::kernel::syscall::OpenFile; crate::kernel::syscall::MAX_FDS],
    pub(crate) handlers: [u64; 65],
    /// The signals this process has blocked, one bit each. A program that
    /// blocks a signal expects it to stay blocked until it says otherwise.
    pub(crate) sigmask: u64,
    pub(crate) restorers: [u64; 65],
    /// Where the program was when the handler was called, so it can go back.
    pub(crate) interrupted: Context,
    pub(crate) interrupted_at: u64,
    /// Whether that frame is a system call the program had made. The call never
    /// finished, so the program is owed -EINTR: handed back its own call number
    /// it would read the number as a result, and a read that took 0 bytes or a
    /// write that wrote 1 look like success.
    pub(crate) interrupted_call: bool,
}

pub(crate) const EMPTY: Process = Process {
    used: false,
    pid: 0,
    parent: 0,
    pgid: 0,
    exited: false,
    stopped: false,
    fs_base: 0,
    cwd: crate::fs::ROOT_ID,
    uid: crate::kernel::syscall::USER_ID as u32,
    gid: crate::kernel::syscall::GROUP_ID as u32,
    nice: 0,
    vruntime: 0,
    stop_reported: false,
    status: 0,
    waiting: false,
    waiting_on: 0,
    wait_options: 0,
    sleeping_until: 0,
    status_at: 0,
    space: Space::NONE,
    context: NO_CONTEXT,
    pending: [0; crate::kernel::syscall::SENDFILE_BLOCK],
    pending_len: 0,
    pending_off: 0,
    demand: 0,
    fault: (0, 0),
    waits: (0, 0, 0),
    heap_top: crate::kernel::syscall::HEAP_START,
    mmap_top: crate::kernel::syscall::MMAP_START,
    fds: [crate::kernel::syscall::CLOSED; crate::kernel::syscall::MAX_FDS],
    handlers: [0; 65],
    sigmask: 0,
    restorers: [0; 65],
    interrupted: NO_CONTEXT,
    interrupted_at: 0,
    interrupted_call: false,
};

/// The weight of a process at nice 0, which is what a charge is measured
/// against.
pub(crate) const NICE_0_LOAD: u64 = 1024;

/// The flag a parent passes to `wait4` when it wants to hear about a child that
/// stops, not only about one that ends.
pub(crate) const WUNTRACED: u64 = 2;

/// The signal that stops a process and cannot be caught or ignored
/// (linux-7.3.10/include/uapi/asm-generic/signal.h: SIGSTOP is 19).
pub(crate) const SIGSTOP: u64 = 19;

pub(crate) const MAX: usize = 4;
/// How much room a process gets on the kernel side. A system call goes through
/// the stub, the dispatch and one handler; 16 KiB is far more than any of them
/// needs and small enough that the table stays small.
const KERNEL_STACK_BYTES: usize = 16 * 1024;

/// The stack the CPU switches to when ring 3 calls in, one per process slot.
/// With one stack for the whole machine, a process that blocked in the kernel
/// had its frames sitting in the memory the next process wrote its own over:
/// `ls | cat` keeps two processes in the kernel at once, and that is where it
/// broke.
static mut KERNEL_STACKS: [[u8; KERNEL_STACK_BYTES]; MAX] = [[0; KERNEL_STACK_BYTES]; MAX];

/// Points the machine's ring-0 stack at this process's own stack.
pub(crate) fn own_kernel_stack(index: usize) {
    unsafe {
        let base = core::ptr::addr_of!(KERNEL_STACKS[index]) as u64;
        crate::arch::gdt::set_kernel_stack(base + KERNEL_STACK_BYTES as u64);
    }
}

static mut TABLE: [Process; MAX] = [EMPTY; MAX];
pub(crate) static mut CURRENT: usize = 0;
pub(crate) static mut NEXT_PID: u64 = 2;

/// Returns the pid wait4 gives back when there is nothing to wait for.
pub const NO_CHILD: u64 = u64::MAX;

pub(crate) fn entry(index: usize) -> *mut Process {
    unsafe { (core::ptr::addr_of_mut!(TABLE) as *mut Process).add(index) }
}

pub(crate) fn running() -> usize {
    unsafe { CURRENT }
}

/// Makes `index` the process the machine is running.
pub(crate) fn set_running(index: usize) {
    unsafe {
        CURRENT = index;
    }
}

/// The running process's address space.
pub fn space() -> Space {
    unsafe { (*entry(running())).space }
}

/// Swaps the running process's address space for another one and gives the
/// old one back, so the caller can free it.
pub fn replace_space(space: Space) -> Space {
    unsafe {
        let slot = entry(running());
        let old = (*slot).space;
        (*slot).space = space;
        old
    }
}

/// Records where the running program was, so the kernel can bring it back.
pub fn save(context: &Context) {
    unsafe {
        (*entry(running())).context = *context;
    }
}

/// Puts the first process in the table, in the space it was given.
pub fn start(space: Space) {
    unsafe {
        entry(0).write(Process {
            used: true,
            pid: 1,
            parent: 0,
            pgid: 1,
            space,
            fds: [crate::kernel::syscall::CLOSED; crate::kernel::syscall::MAX_FDS],
            heap_top: crate::kernel::syscall::HEAP_START,
            mmap_top: crate::kernel::syscall::MMAP_START,
            ..EMPTY
        });
        CURRENT = 0;
        NEXT_PID = 2;
    }
}

/// The nice value of the running process, and how much of the machine it has
/// used so far.
pub fn nice() -> i32 {
    unsafe { (*entry(running())).nice }
}

/// Charges the running process for the time it has just used, in proportion to
/// its weight: a process that is owed twice as much is charged half as much for
/// the same tick (linux-7.3.10/kernel/sched/fair.c:303, `calc_delta_fair`).
pub fn charge(delta: u64, weight: u64) {
    unsafe {
        let process = entry(running());
        let scaled = delta.saturating_mul(NICE_0_LOAD) / weight.max(1);
        (*process).vruntime = (*process).vruntime.saturating_add(scaled.max(1));
    }
}

/// The weight a nice value is worth: 1024 at nice 0, about 1.25x less for every
/// step down and 1.25x more for every step up, which is the shape of Linux's
/// `sched_prio_to_weight` (linux-7.3.10/kernel/sched/core.c:1574).
pub fn weight(nice: i32) -> u64 {
    const NICE_0_LOAD: u64 = 1024;
    let steps = nice.clamp(-20, 19).unsigned_abs();
    let mut weight = NICE_0_LOAD;
    for _ in 0..steps {
        weight = if nice > 0 {
            weight.saturating_mul(4) / 5
        } else {
            weight.saturating_mul(5) / 4
        };
    }
    weight.max(1)
}

/// Sets the nice value of the running process, clamped to the range a nice
/// value has (linux-7.3.10/include/linux/sched/prio.h: PRIO_MIN and PRIO_MAX).
pub fn set_nice(nice: i32) {
    unsafe {
        (*entry(running())).nice = nice.clamp(-20, 19);
    }
}

/// The identity the running process runs as, and its group.
pub fn uid() -> u32 {
    unsafe { (*entry(running())).uid }
}

pub fn gid() -> u32 {
    unsafe { (*entry(running())).gid }
}

/// Gives the running process a new identity, which only root may do for another
/// one: `setuid` to an identity the caller does not already have is refused
/// unless the caller is root (linux-7.3.10/kernel/sys.c, `__sys_setuid`).
pub fn set_uid(uid: u32) -> bool {
    unsafe {
        let process = entry(running());
        if (*process).uid == 0 || (*process).uid == uid {
            (*process).uid = uid;
            true
        } else {
            false
        }
    }
}

pub fn set_gid(gid: u32) -> bool {
    unsafe {
        let process = entry(running());
        if (*process).uid == 0 || (*process).gid == gid {
            (*process).gid = gid;
            true
        } else {
            false
        }
    }
}

pub fn current() -> u64 {
    unsafe { (*entry(running())).pid }
}

/// The group the running process belongs to.
pub fn pgid() -> u64 {
    unsafe { (*entry(running())).pgid }
}

/// The processes a pid names the way `kill` names them: a positive pid is one
/// process, zero is the caller's group, and a negative pid is the group
/// `-pid` (linux-7.3.10/kernel/signal.c, `kill_pid_info`, which turns each of
/// those into the same question about a group).
pub fn targets(pid: i64) -> [bool; MAX] {
    let mut mask = [false; MAX];
    let mine = pgid();
    for (index, slot) in mask.iter_mut().enumerate() {
        let process = unsafe { *entry(index) };
        if !process.used || process.exited {
            continue;
        }
        *slot = if pid > 0 {
            process.pid == pid as u64
        } else if pid == 0 {
            process.pgid == mine
        } else {
            process.pgid == (-pid) as u64
        };
    }
    mask
}

/// Ends a process that is not the one running now, the way a signal with a
/// default action does, and lets a parent that is waiting for it know. The
/// process's ends go back to the pipes they were on, so a reader does not wait
/// for a writer that is already gone.
pub fn end_at(index: usize, status: i64) {
    let me = unsafe { *entry(index) };
    if me.exited {
        return;
    }
    for end in me.fds.iter() {
        crate::kernel::syscall::pipe_drop(end);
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
        // Only a parent that asked to hear about stops hears about this one.
        if parent.wait_options & WUNTRACED == 0 {
            continue;
        }
        unsafe {
            if (paging::WINDOW..paging::WINDOW + paging::WINDOW_BYTES).contains(&parent.status_at) {
                paging::write_word(
                    &parent.space,
                    parent.status_at,
                    (((status as i32) & 0xff) << 8) as u64,
                );
            }
            let back = entry(other);
            (*back).waiting = false;
            (*back).status_at = 0;
            (*back).context.rax = me.pid;
        }
    }
}

/// Stops a process that is not the one running now, and tells a parent waiting
/// for it, the way a stop from the terminal does.
pub fn stop_at(index: usize, status: i64) {
    let me = unsafe { *entry(index) };
    if me.exited || me.stopped {
        return;
    }
    unsafe {
        (*entry(index)).stopped = true;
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
        unsafe {
            if (paging::WINDOW..paging::WINDOW + paging::WINDOW_BYTES).contains(&parent.status_at) {
                paging::write_word(&parent.space, parent.status_at, status as u64);
            }
            let back = entry(other);
            (*back).waiting = false;
            (*back).status_at = 0;
            (*back).context.rax = me.pid;
        }
    }
}

/// Delivers a signal typed at the terminal to every process in the group it
/// was typed for, except the one running now: that one is on its way back into
/// its program and the terminal stops it at its own system call. Linux sends
/// the interrupt to the terminal's foreground group, not to one process
/// (linux-7.3.10/drivers/tty/n_tty.c:1044, `__isig`).
pub fn signal_group(group: u64, interrupt: bool, stop: bool, from_program: bool) {
    if !interrupt && !stop {
        return;
    }
    // A process that is waiting for a pipe or a child has to come back to hear
    // the signal: a wait in Linux ends with EINTR for exactly this reason, and a
    // process that never runs again would never see it.
    crate::kernel::sched::wait::wake_everyone();
    let me = running();
    for index in 0..MAX {
        // The process the interrupt caught in its own program is left to the
        // path that runs it: the kernel is about to return into it and the
        // terminal stops it there, with its handler if it has one. A process
        // that was in the kernel, blocked on a pipe or a key, has no such way
        // back, so it is ended here.
        if index == me && from_program {
            continue;
        }
        let process = unsafe { *entry(index) };
        if !process.used || process.exited || process.pgid != group {
            continue;
        }
        // A program that installed a handler is left to the path that runs it,
        // and one that said SIG_IGN (the value 1) is not signalled at all: only
        // the default action ends a process from here.
        let signal = if interrupt { 2 } else { 20 };
        if crate::kernel::signal::handler_of(index, signal).is_some() {
            continue;
        }
        if interrupt {
            crate::lib::print_line(&format_args!(
                "SIGNAL: interrupt, process {} ends",
                process.pid
            ));
            end_at(index, 130);
        } else {
            crate::lib::print_line(&format_args!("SIGNAL: stop, process {} stops", process.pid));
            stop_at(index, (20 << 8) | 0x7f);
        }
    }
}

/// The pid of the process in a slot, for the callers that walk a mask.
pub fn pid_at(index: usize) -> u64 {
    unsafe { (*entry(index)).pid }
}

/// Puts a process into a group, the way `setpgid` does: the pid 0 means the
/// caller and the group 0 means the target's own pid.
pub fn set_pgid(pid: u64, group: u64) -> bool {
    let target = if pid == 0 { current() } else { pid };
    let group = if group == 0 { target } else { group };
    for index in 0..MAX {
        let process = entry(index);
        if unsafe { (*process).used && !(*process).exited && (*process).pid == target } {
            unsafe { (*process).pgid = group };
            return true;
        }
    }
    false
}

/// The pid of the process that started this one, which is what getppid answers.
/// Answering a fixed number would tell a program its parent is something it is
/// not.
pub fn parent_pid() -> u64 {
    unsafe { (*entry(running())).parent }
}

/// Stops a process the terminal asked to stop, and gives the machine away. A
/// parent waiting for it gets the news, the way it gets an exit, when it asked
/// to hear about stops.
pub fn stop(context: &Context, status: i64) -> ! {
    let index = running();
    let me = unsafe { *entry(index) };
    unsafe {
        (*entry(index)).stopped = true;
        (*entry(index)).status = status;
        (*entry(index)).context = *context;
    }
    for other in 0..MAX {
        let parent = unsafe { *entry(other) };
        if !parent.used || parent.pid != me.parent || !parent.waiting {
            continue;
        }
        if parent.waiting_on != me.pid {
            continue;
        }
        // A stop is news only to a parent that asked for it with WUNTRACED. A
        // parent that did not is still waiting for the child to end, and the
        // news it gets then is the exit.
        if parent.wait_options & WUNTRACED == 0 {
            continue;
        }

        unsafe {
            // A stopped status is already in the shape a waiting parent reads:
            // the signal above, 0x7f below. It is not an exit status, so it is
            // not packed the way one is.
            paging::write_word(&parent.space, parent.status_at, status as u64);
            let back = entry(other);
            (*back).waiting = false;
            (*back).context.rax = me.pid;
            (*back).status_at = 0;
            CURRENT = other;
            paging::enter(&parent.space);
            if (*entry(other)).waiting {
                crate::lib::print_line(&format_args!(
                    "SITETAG stop: pid {} resumes while waiting (on {})",
                    (*entry(other)).pid,
                    (*entry(other)).waiting_on
                ));
            }
            crate::kernel::sched::resume_at(other)
        }
    }
    crate::kernel::sched::block(context)
}

/// Continues a stopped process, so it carries on where it was stopped.
pub fn continue_process(pid: u64) {
    for index in 0..MAX {
        unsafe {
            let process = entry(index);
            if (*process).used && (*process).stopped && (pid == 0 || (*process).pid == pid) {
                (*process).stopped = false;
                (*process).stop_reported = false;
                crate::lib::print_line(&format_args!(
                    "CONTINUE: process {} runs again",
                    (*process).pid
                ));
            }
        }
    }
}
