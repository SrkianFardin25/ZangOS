//! Memory: the address space a program is given.
//!
//! The page tables themselves are the machine's, so they are in `arch/`; what
//! is here is the part that is not about one instruction set.

pub mod page_alloc;

pub mod mmap;
