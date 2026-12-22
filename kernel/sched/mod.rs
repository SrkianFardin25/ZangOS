//! Which process runs next, and how the machine changes hands.
//!
//! Linux's `kernel/sched/` is the same idea: `core` is the scheduler itself,
//! and the folders beside it are the policies and the bookkeeping it grew.
//! This kernel has one policy so far, and it is in `core`.

pub mod core;
pub mod wait;

pub use core::*;
