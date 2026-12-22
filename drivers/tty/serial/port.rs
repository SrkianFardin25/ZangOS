//! COM1, polled. The boot test reads this port; the screen gets the same text.

use crate::arch::port::Port;

const DATA: u16 = 0x3F8;
const IER: u16 = 0x3F9;
const FCR: u16 = 0x3FA;
const LCR: u16 = 0x3FB;
const MCR: u16 = 0x3FC;
const LSR: u16 = 0x3FD;

pub fn init() {
    Port(IER).write(0x00);
    Port(LCR).write(0x80); // divisor latch
    Port(DATA).write(0x01); // 115200 baud
    Port(IER).write(0x00);
    Port(LCR).write(0x03); // 8 bits, no parity, one stop
    Port(FCR).write(0xC7); // enable and clear the FIFOs
    Port(MCR).write(0x0B); // DTR, RTS, OUT2
}

pub fn write_byte(byte: u8) {
    while Port(LSR).read() & 0x20 == 0 {
        core::hint::spin_loop();
    }
    Port(DATA).write(byte);
}

/// The next byte a person typed on this line, if one has arrived. The machine
/// is reachable both ways: a program reads what is typed here the same as a key
/// on the keyboard, and a test can type without a keyboard at all.
pub fn read_byte() -> Option<u8> {
    if Port(LSR).read() & 0x01 == 0 {
        return None;
    }
    Some(Port(DATA).read())
}

pub fn write_str(s: &str) {
    for byte in s.bytes() {
        write_byte(byte);
    }
}
