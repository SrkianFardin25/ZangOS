//! The core of the system: the processes it runs and the calls they make.
//!
//! Linux's `kernel/` is the same idea. `process` is what a program is and how
//! the machine is handed between programs; `syscall` is the one place a
//! program's request is answered.

pub mod process;
pub mod sched;
pub mod syscall;
