//! Small helpers the rest of the kernel uses.
//!
//! Linux's `lib/` is the same idea: code that is not a subsystem of its own.

use crate::drivers::{tty::serial, video::console::vgacon};

/// Writes to the screen and to the serial port at the same time, so what a
/// person sees and what the boot test reads are the same text.
pub struct LineWriter;

impl core::fmt::Write for LineWriter {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        vgacon::write_str(s);
        serial::write_str(s);
        Ok(())
    }
}

/// One line to the screen and to the serial port at the same time, so what a
/// person sees and what the boot test reads are the same text.
pub fn print_line(args: &core::fmt::Arguments<'_>) {
    let mut out = LineWriter;
    let _ = core::fmt::write(&mut out, *args);
    vgacon::newline();
    serial::write_str("\n");
}
