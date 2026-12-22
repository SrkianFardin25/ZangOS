//! The machine's side of a system call.
//!
//! Which call is answered where is the kernel's business (`kernel/syscall.rs`
//! holds the dispatch). What stays here is what only this machine has: the call
//! that reads and writes the thread pointer, the name this machine answers to,
//! and the way back through the register frame the machine saved.

use crate::arch::Context;

/// The machine name `uname` reports for this instruction set.
pub const MACHINE: &str = "x86_64";

/// The thread pointer. x86_64 keeps it in the FS segment base, and `arch_prctl`
/// is the only call that reads or writes it; Linux's codes are 0x1002 to set it
/// and 0x1001 to read it. A machine without such a register answers `Err` for
/// every code, and the kernel turns that into `EINVAL`.
pub fn arch_prctl(code: u64, address: u64) -> Result<u64, ()> {
    match code {
        0x1002 => {
            crate::kernel::process::set_fs_base(address);
            Ok(0)
        }
        0x1001 => Ok(crate::arch::usermode::fs_base()),
        _ => Err(()),
    }
}

/// Returns from a signal handler. The program continues at the frame the
/// machine saved when the handler was entered, so the machine is what puts that
/// frame back; the kernel has already found it for this process.
pub fn return_through(context: &mut Context, frame: &Context) -> ! {
    *context = *frame;
    unsafe { crate::arch::usermode::resume_user(context) }
}
