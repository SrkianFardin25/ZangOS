//! The core of the machine: tables and traps, the interrupt controller and
//! the timer, the keyboard, and the stack a program starts on.
//! Mirrors Linux arch/x86/kernel/.

pub mod gdt;
pub mod interrupts;
pub mod keyboard;
pub mod pic;
pub mod stack;
pub mod timer;
