//! The devices the machine has: the terminal, the disk, the serial port and the
//! screen.
//!
//! These are devices rather than the instruction set, so they are not under
//! `arch/`, but they are the only code that talks to one: everything above them
//! asks for bytes, blocks and lines. They reach the hardware through
//! `crate::arch::port`, the one place that knows how a port is written.
//!
//! The folders are Linux 7.3.10's: `ata/` for the drive, `input/` for the
//! keyboard, `tty/` for the terminal and the serial port, `video/console/` for
//! the screen.

pub mod ata;
pub mod input;
pub mod tty;
pub mod video;
