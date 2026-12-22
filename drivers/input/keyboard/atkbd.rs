//! The PS/2 keyboard, polled through the i8042 controller.

use core::sync::atomic::{AtomicUsize, Ordering};

// Every key is two scancodes, the press and the release, and nothing drains
// the queue while a command runs: a person typing a whole command line at a
// prompt that is still busy fills a small queue and loses the first key of the
// next line. 128 holds 64 keys, which is more than a line.
const QUEUE_SIZE: usize = 128;

static mut QUEUE: [u8; QUEUE_SIZE] = [0; QUEUE_SIZE];
static HEAD: AtomicUsize = AtomicUsize::new(0);
static TAIL: AtomicUsize = AtomicUsize::new(0);

/// Called from the keyboard interrupt. Drops the scancode when the queue is
/// full rather than overwriting one that has not been read.
pub fn push(scancode: u8) {
    let head = HEAD.load(Ordering::Relaxed);
    let next = (head + 1) % QUEUE_SIZE;
    if next == TAIL.load(Ordering::Acquire) {
        return;
    }
    unsafe {
        QUEUE[head] = scancode;
    }
    HEAD.store(next, Ordering::Release);
}

/// The next scancode, if one has arrived.
pub fn pop() -> Option<u8> {
    let tail = TAIL.load(Ordering::Relaxed);
    if tail == HEAD.load(Ordering::Acquire) {
        return None;
    }
    let scancode = unsafe { QUEUE[tail] };
    TAIL.store((tail + 1) % QUEUE_SIZE, Ordering::Release);
    Some(scancode)
}

/// A readable name for the scancodes this milestone reports.
pub fn name(scancode: u8) -> Name {
    Name(scancode)
}

pub struct Name(u8);

impl Name {
    /// The character this key stands for, when it is a plain letter or digit.
    pub fn is(&self, wanted: u8) -> bool {
        self.0 == scancode_for(wanted)
    }
}

fn scancode_for(byte: u8) -> u8 {
    match byte {
        b'a' => 0x1e,
        b'b' => 0x30,
        b'c' => 0x2e,
        b'd' => 0x20,
        b'e' => 0x12,
        b'f' => 0x21,
        b'g' => 0x22,
        b'h' => 0x23,
        b'i' => 0x17,
        b'j' => 0x24,
        b'k' => 0x25,
        b'l' => 0x26,
        b'm' => 0x32,
        b'n' => 0x31,
        b'o' => 0x18,
        b'p' => 0x19,
        b'q' => 0x10,
        b'r' => 0x13,
        b's' => 0x1f,
        b't' => 0x14,
        b'u' => 0x16,
        b'v' => 0x2f,
        b'w' => 0x11,
        b'x' => 0x2d,
        b'y' => 0x15,
        b'z' => 0x2c,
        _ => 0,
    }
}

impl core::fmt::Display for Name {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let text = match self.0 {
            0x02 => "1",
            0x03 => "2",
            0x04 => "3",
            0x05 => "4",
            0x06 => "5",
            0x07 => "6",
            0x08 => "7",
            0x09 => "8",
            0x0a => "9",
            0x0b => "0",
            0x0e => "backspace",
            0x0f => "tab",
            0x1c => "enter",
            0x1d => "left ctrl",
            0x2a => "left shift",
            0x36 => "right shift",
            0x38 => "left alt",
            0x39 => "space",
            0x1e => "a",
            0x30 => "b",
            0x2e => "c",
            0x20 => "d",
            0x12 => "e",
            0x21 => "f",
            0x22 => "g",
            0x23 => "h",
            0x17 => "i",
            0x24 => "j",
            0x25 => "k",
            0x26 => "l",
            0x32 => "m",
            0x31 => "n",
            0x18 => "o",
            0x19 => "p",
            0x10 => "q",
            0x13 => "r",
            0x1f => "s",
            0x14 => "t",
            0x16 => "u",
            0x2f => "v",
            0x11 => "w",
            0x2d => "x",
            0x15 => "y",
            0x2c => "z",
            _ => return write!(f, "unknown"),
        };
        f.write_str(text)
    }
}
