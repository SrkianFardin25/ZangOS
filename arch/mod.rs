//! Everything that is particular to one instruction set.
//!
//! The rest of the kernel talks to the machine through this module: no other
//! file contains assembly or writes to a hardware port. What a new
//! architecture has to provide is written down in docs/arch-porting.md.
//!
//! The tree under an architecture follows Linux's `arch/x86/` layout
//! (Linux 7.3.10): `boot/`, `entry/`, `include/`, `kernel/`, `lib/` and `mm/`.

#[cfg(target_arch = "x86_64")]
pub mod x86;

/// The class of ELF file this machine runs, and how many bytes a pointer takes
/// in it: the loader refuses anything else instead of guessing.
#[cfg(target_arch = "x86_64")]
pub const ELF_CLASS: u8 = 2;
#[cfg(target_arch = "x86_64")]
pub const POINTER_BYTES: usize = 8;

#[cfg(target_arch = "x86_64")]
pub use x86::{
    entry::{
        syscall::{arch_prctl, return_through, MACHINE},
        usermode,
    },
    include::{abi, context::Context},
    kernel::{gdt, interrupts, keyboard, pic, stack, timer},
    lib::port,
    mm::paging,
};
