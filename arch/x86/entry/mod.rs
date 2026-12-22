//! How a program enters the kernel and how it is given the machine back:
//! the system-call entry point, entering user mode and resuming a saved
//! register frame. Mirrors Linux arch/x86/entry/.
//!
//! `syscall` is the part of a system call the machine owns, `usermode` is how a
//! program is started and resumed.

pub mod syscall;
pub mod usermode;
