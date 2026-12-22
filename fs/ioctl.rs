//! The terminal's settings, and the helpers that move a struct in and out of a
//! program's memory.
//!
//! Linux keeps `ioctl` in `linux-7.3.10/fs/ioctl.c` and the terminal requests
//! themselves in `drivers/tty/tty_ioctl.c`.

use crate::fs::file::is_terminal;
use crate::kernel::syscall::*;

pub(crate) fn ioctl(fd: u64, request: u64, argument: *mut u8) -> i64 {
    if fd > 2 && !is_terminal(fd) {
        return ENOTTY;
    }
    match request {
        TCGETS => {
            // struct termios, as a 64-bit Linux has it: four flag words, a line
            // discipline byte, 32 control characters, then two speeds.
            let flags = [0x500u32, 0x5, 0xbf, ISIG | ICANON | ECHO | 0x8000];
            for (index, value) in flags.iter().enumerate() {
                put_bytes(argument, index * 4, &value.to_le_bytes());
            }
            put_bytes(argument, 16, &[0u8]);
            let mut controls = [0u8; 32];
            controls[0] = 0x03; // interrupt
            controls[1] = 0x1c; // quit
            controls[2] = 0x7f; // erase
            controls[3] = 0x15; // kill
            controls[4] = 0x04; // end of file
            controls[5] = 0; // how long to wait
            controls[6] = 1; // how many bytes are enough
            put_bytes(argument, 17, &controls);
            put_bytes(argument, 52, &0xfu32.to_le_bytes()); // input speed
            put_bytes(argument, 56, &0xfu32.to_le_bytes()); // output speed
            0
        }
        TCSETS | TCSETSW | TCSETSF => {
            // A program that sets the terminal's mode gets what it asked for, as
            // far as a line at a time and echoing go: a line editor turns both
            // off and does the editing itself.
            let local = get_word(argument, ICANON_AT);
            crate::drivers::tty::n_tty::set_mode(local & ICANON != 0, local & ECHO != 0);
            0
        }
        // The terminal's foreground group: what a shell sets when it starts a
        // job, and what the line discipline signals when a person types the
        // interrupt. Linux keeps it in the tty (`tty_jobctrl` in
        // drivers/tty/tty_jobctrl.c, TIOCSPGRP and TIOCGPGRP).
        TIOCGPGRP => {
            put_bytes(
                argument,
                0,
                &(crate::drivers::tty::n_tty::foreground() as u32).to_le_bytes(),
            );
            0
        }
        TIOCSPGRP => {
            let group = get_word(argument, 0) as u64;
            if group == 0 {
                return EINVAL;
            }
            crate::drivers::tty::n_tty::set_foreground(group);
            0
        }
        TIOCGWINSZ => {
            // 24 rows of 80 columns, in characters and in pixels.
            for (index, value) in [24u16, 80, 640, 480].iter().enumerate() {
                put_bytes(argument, index * 2, &value.to_le_bytes());
            }
            0
        }
        _ => ENOTTY,
    }
}

pub(crate) fn put_bytes(at: *mut u8, offset: usize, bytes: &[u8]) {
    for (index, byte) in bytes.iter().enumerate() {
        unsafe { core::ptr::write_volatile(at.add(offset + index), *byte) };
    }
}

pub(crate) fn get_signed(at: *const u8) -> i32 {
    let mut bytes = [0u8; 4];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = unsafe { core::ptr::read_volatile(at.add(index)) };
    }
    i32::from_le_bytes(bytes)
}

pub(crate) fn get_short(at: *const u8, offset: usize) -> i16 {
    let mut bytes = [0u8; 2];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = unsafe { core::ptr::read_volatile(at.add(offset + index)) };
    }
    i16::from_le_bytes(bytes)
}

pub(crate) fn put_short(at: *mut u8, offset: usize, value: i16) {
    let bytes = value.to_le_bytes();
    for (index, byte) in bytes.iter().enumerate() {
        unsafe { core::ptr::write_volatile(at.add(offset + index), *byte) };
    }
}

pub(crate) fn get_word(at: *const u8, offset: usize) -> u32 {
    let mut bytes = [0u8; 4];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = unsafe { core::ptr::read_volatile(at.add(offset + index)) };
    }
    u32::from_le_bytes(bytes)
}

/// Reads one word of a program's structure, which is how the arguments of a
/// call that names a structure arrive.
pub(crate) fn get_word64(at: *const u8, offset: usize) -> u64 {
    let mut bytes = [0u8; 8];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = unsafe { core::ptr::read_volatile(at.add(offset + index)) };
    }
    u64::from_le_bytes(bytes)
}
