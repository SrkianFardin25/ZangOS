//! The x86_64 half of the kernel.
//!
//! The folders are laid out the way Linux lays out `arch/x86/` (7.3.10), so a
//! reader who knows that tree knows where to look here: `boot/` is the code the
//! machine runs before Rust, `entry/` is how a program enters and leaves the
//! kernel, `include/` is what the generic kernel sees, `kernel/` is the core of
//! the machine, `lib/` is what a device is talked to with, and `mm/` is memory.

use core::arch::global_asm;

// The first thing the machine runs: the boot sector, the second stage and the
// jump into Rust.
global_asm!(include_str!("boot/boot.s"), options(att_syntax));

pub mod boot;
pub mod entry;
pub mod include;
pub mod kernel;
pub mod lib;
pub mod mm;
