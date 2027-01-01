//! What the kernel does when it panics: say so on the screen and the serial
//! line, then stop.
//!
//! Linux keeps this in `linux-7.3.10/kernel/panic.c`.

use crate::drivers::{tty::serial, video::console::vgacon};
use crate::lib::LineWriter;
use core::panic::PanicInfo;

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    let mut out = LineWriter;
    let _ = core::fmt::write(&mut out, format_args!("PANIC: {}", info.message()));
    vgacon::newline();
    serial::write_str("\n");
    loop {
        core::hint::spin_loop();
    }
}
