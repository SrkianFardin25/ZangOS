//! The programmable interval timer, ticking 100 times a second.

use crate::arch::port::outb;
use core::sync::atomic::{AtomicU64, Ordering};

const CHANNEL_0: u16 = 0x40;
const COMMAND: u16 = 0x43;
const FREQUENCY: u64 = 100;
const BASE: u64 = 1_193_182;

static TICKS: AtomicU64 = AtomicU64::new(0);

pub fn init() {
    let divisor = (BASE / FREQUENCY) as u16;
    unsafe {
        outb(COMMAND, 0x36); // channel 0, lobyte/hibyte, mode 3, binary
        outb(CHANNEL_0, (divisor & 0xFF) as u8);
        outb(CHANNEL_0, (divisor >> 8) as u8);
    }
}

pub fn tick() {
    TICKS.fetch_add(1, Ordering::Relaxed);
}

pub fn ticks() -> u64 {
    TICKS.load(Ordering::Relaxed)
}
