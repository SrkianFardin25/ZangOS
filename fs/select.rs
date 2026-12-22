//! Waiting for a descriptor to be ready.
//!
//! Linux keeps this in `linux-7.3.10/fs/select.c`: `poll` asks each descriptor
//! whether it can be read, waits when none can, and returns how many can.

use crate::fs::file::open_file;
#[allow(unused_imports)]
use crate::fs::ioctl::{get_short, get_signed, put_short};

/// What a program can read from each descriptor it asked about. A shell's line
/// editor asks this before every read, so the answer for the keyboard is
/// "nothing yet" until a key is actually pressed, and then it waits here rather
/// than spinning.
pub(crate) const POLLIN: i16 = 0x1;

pub(crate) fn poll(fds: *mut u8, count: u64, timeout: i32) -> i64 {
    let start = crate::arch::timer::ticks();
    loop {
        let mut ready = 0i64;
        for index in 0..count as usize {
            let at = unsafe { fds.add(index * 8) };
            let fd = get_signed(at);
            let events = get_short(at, 4);
            let mut revents = 0i16;
            if fd >= 0 {
                if fd <= 2 {
                    if crate::drivers::tty::n_tty::available() && events & POLLIN != 0 {
                        revents |= POLLIN;
                    }
                } else if let Some(entry) = open_file(fd as usize) {
                    if entry && events & POLLIN != 0 {
                        revents |= POLLIN;
                    }
                }
            }
            put_short(at, 6, revents);
            if revents != 0 {
                ready += 1;
            }
        }
        if ready > 0 || timeout == 0 {
            return ready;
        }
        if timeout > 0 {
            // A hundred ticks a second, so a millisecond is a hundredth of one.
            let elapsed = crate::arch::timer::ticks().wrapping_sub(start);
            if elapsed * 10 >= timeout as u64 {
                return 0;
            }
        }
        // Nothing yet: the keyboard interrupt is the only thing that can change
        // the answer, and a halted processor with interrupts off never sees it.
        crate::arch::interrupts::wait_for_interrupt();
    }
}
