//! Byte-wide port I/O.

use core::arch::asm;

/// # Safety
/// The caller must be allowed to touch `port`.
pub unsafe fn outb(port: u16, value: u8) {
    unsafe {
        asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack, preserves_flags));
    }
}

/// # Safety
/// The caller must be allowed to touch `port`.
pub unsafe fn inb(port: u16) -> u8 {
    let value: u8;
    unsafe {
        asm!("in al, dx", in("dx") port, out("al") value, options(nomem, nostack, preserves_flags));
    }
    value
}

/// # Safety
/// The caller must be allowed to touch `port`.
pub unsafe fn inw(port: u16) -> u16 {
    let value: u16;
    unsafe {
        asm!("in ax, dx", in("dx") port, out("ax") value, options(nomem, nostack, preserves_flags));
    }
    value
}

/// # Safety
/// The caller must be allowed to touch `port`.
pub unsafe fn outw(port: u16, value: u16) {
    unsafe {
        asm!("out dx, ax", in("dx") port, in("ax") value, options(nomem, nostack, preserves_flags));
    }
}

/// A device's register window. A driver says which port it means once, with a
/// `Port`, and then reads and writes it: no driver holds a port number and
/// calls a bare function with it.
#[derive(Clone, Copy)]
pub struct Port(pub u16);

impl Port {
    pub fn read(self) -> u8 {
        unsafe { inb(self.0) }
    }

    pub fn write(self, value: u8) {
        unsafe {
            outb(self.0, value);
        }
    }

    pub fn read16(self) -> u16 {
        unsafe { inw(self.0) }
    }

    pub fn write16(self, value: u16) {
        unsafe {
            outw(self.0, value);
        }
    }
}
