//! The keyboards.
//!
//! Linux keeps these in `linux-7.3.10/drivers/input/keyboard/`: `atkbd.c` for
//! the PS/2 keyboard and one file per other keyboard. This kernel has the one
//! PS/2 keyboard, so it is `atkbd` here too.

pub mod atkbd;

pub use atkbd::*;
