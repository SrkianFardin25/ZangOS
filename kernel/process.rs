//! The process table.
//!
//! One slot per process: its address space, the registers it comes back to,
//! and how it ended. The kernel itself is not a process. What a process is
//! lives here; who runs next is `kernel::sched`.

use crate::arch::paging::{self, Space};

pub use crate::arch::Context;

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
    /// Whether the parent has already been told about this stop. A stop is
    /// news once: a parent that asks again hears nothing new, the way it would
    /// from any other system.
    pub(crate) stop_reported: bool,
    pub(crate) status: i64,
    pub(crate) waiting: bool,
    pub(crate) waiting_on: u64,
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

const EMPTY: Process = Process {
    used: false,
    pid: 0,
    parent: 0,
    exited: false,
    stopped: false,
    fs_base: 0,
    cwd: crate::fs::ROOT_ID,
    stop_reported: false,
    status: 0,
    waiting: false,
    waiting_on: 0,
    sleeping_until: 0,
    status_at: 0,
    space: Space { pml4: 0, window: 0 },
    context: NO_CONTEXT,
    pending: [0; crate::kernel::syscall::SENDFILE_BLOCK],
    pending_len: 0,
    pending_off: 0,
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
static mut CURRENT: usize = 0;
static mut NEXT_PID: u64 = 2;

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

pub fn current() -> u64 {
    unsafe { (*entry(running())).pid }
}

/// The pid of the process that started this one, which is what getppid answers.
/// Answering a fixed number would tell a program its parent is something it is
/// not.
pub fn parent_pid() -> u64 {
    unsafe { (*entry(running())).parent }
}

/// Stops a process the terminal asked to stop, and gives the machine away. A
/// parent waiting for it gets the news, the way it gets an exit.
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

        unsafe {
            let at = paging::physical(&parent.space, parent.status_at);
            // A stopped status is already in the shape a waiting parent reads:
            // the signal above, 0x7f below. It is not an exit status, so it is
            // not packed the way one is.
            core::ptr::write_volatile(at as *mut i32, status as i32);
            let back = entry(other);
            (*back).waiting = false;
            (*back).context.rax = me.pid;
            (*back).status_at = 0;
            CURRENT = other;
            paging::enter(&parent.space);
            crate::kernel::sched::resume_at(other)
        }
    }
    crate::kernel::sched::block(context)
}

/// The thread pointer of the running process.
pub fn fs_base() -> u64 {
    unsafe { (*entry(running())).fs_base }
}

/// The directory the running process is working in.
pub fn cwd() -> u32 {
    unsafe { (*entry(running())).cwd }
}

pub fn set_cwd(at: u32) {
    unsafe {
        (*entry(running())).cwd = at;
    }
}

/// Remembers the thread pointer of the running process, so it survives a
/// switch to another one.
pub fn set_fs_base(base: u64) {
    unsafe {
        (*entry(running())).fs_base = base;
    }
    crate::arch::usermode::set_fs_base(base);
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

/// The running process's open files.
pub fn fds() -> *mut crate::kernel::syscall::OpenFile {
    unsafe { (*entry(running())).fds.as_mut_ptr() }
}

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

/// Where the running process's heap is up to.
pub fn heap_top() -> u64 {
    unsafe { (*entry(running())).heap_top }
}

pub fn set_heap_top(at: u64) {
    unsafe {
        (*entry(running())).heap_top = at;
    }
}

/// Where the running process's mapped memory is up to.
pub fn mmap_top() -> u64 {
    unsafe { (*entry(running())).mmap_top }
}

pub fn set_mmap_top(at: u64) {
    unsafe {
        (*entry(running())).mmap_top = at;
    }
}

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
    let space = paging::create().ok_or(())?;
    copy_window(parent.space.window, space.window);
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
            space,
            // A copy of a process has the same descriptors open as the one it
            // was copied from.
            fds: parent.fds,
            fs_base: parent.fs_base,
            cwd: parent.cwd,
            context: child_context,
            heap_top: parent.heap_top,
            mmap_top: parent.mmap_top,
            ..EMPTY
        });
        NEXT_PID += 1;
    }
    Ok(pid)
}

/// Waits for a child: `wanted` is its pid, or anything at or below zero for
/// any child. If the child has already ended, its status is written to
/// `status_at` and its pid comes back. If it has not run yet, the kernel gives
/// it the machine and this call does not return here.
pub fn wait(context: &Context, wanted: i64, status_at: u64, options: u64) -> u64 {
    // WNOHANG: ask, do not wait.
    let no_hang = options & 1 != 0;
    let me = current();
    let mut found = None;
    for index in 0..MAX {
        let process = unsafe { *entry(index) };
        if !process.used || process.parent != me {
            continue;
        }
        if wanted > 0 && process.pid as i64 != wanted {
            continue;
        }
        if process.exited || process.stopped {
            found = Some(index);
            break;
        }
        found.get_or_insert(index);
    }
    let Some(index) = found else {
        return NO_CHILD;
    };
    let child = unsafe { *entry(index) };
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
                (*parent).context = *context;
            }
            crate::kernel::sched::block(context)
        }
        unsafe {
            let parent = entry(running());
            (*parent).waiting = false;
            (*parent).waiting_on = 0;
            core::ptr::write_volatile(status_at as *mut i32, child.status as i32);
            (*entry(index)).stop_reported = true;
        }
        return child.pid;
    }
    if child.exited {
        unsafe {
            let parent = entry(running());
            (*parent).waiting = false;
            core::ptr::write_volatile(status_at as *mut i32, encode(child.status));
            entry(index).write(EMPTY);
            // The child is gone for good now, so its memory goes back to be
            // handed to the next process instead of being lost.
            crate::arch::paging::destroy(child.space);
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
        }
        crate::kernel::sched::block_on(context, child.pid)
    }
    unsafe {
        let parent = entry(running());
        (*parent).waiting = true;
        (*parent).waiting_on = child.pid;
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
        unsafe {
            // The parent asked for the status at an address in its own program.
            // Anything else is a stale record from a wait that has already been
            // answered, and writing there would put four bytes in the middle of
            // the parent's memory.
            if (paging::WINDOW..paging::WINDOW + paging::WINDOW_BYTES).contains(&parent.status_at) {
                let at = paging::physical(&parent.space, parent.status_at);
                core::ptr::write_volatile(at as *mut i32, encode(status));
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

fn copy_window(from: u64, to: u64) {
    let mut at = 0;
    while at < paging::WINDOW_BYTES {
        let value = unsafe { core::ptr::read_volatile((from + at) as *const u64) };
        unsafe { core::ptr::write_volatile((to + at) as *mut u64, value) };
        at += 8;
    }
}
