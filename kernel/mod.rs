//! The core of the system: the processes it runs and the calls they make.
//!
//! Linux's `kernel/` is the same idea. `process` is what a program is, `sched`
//! is how the machine is handed between programs, and `syscall` is the one
//! place a program's request is answered. `sched` and `time` are folders
//! because Linux keeps its scheduler in `kernel/sched/` and its clock in
//! `kernel/time/`.

pub mod exit;
pub mod fork;
pub mod panic;
pub mod process;
pub mod sched;
pub mod signal;
pub mod syscall;
pub mod time;
