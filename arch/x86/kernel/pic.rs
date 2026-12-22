//! The two 8259 interrupt controllers, remapped so their interrupts arrive on
//! vectors 32..47 instead of colliding with the CPU's exception vectors.

use crate::arch::port::outb;

const MASTER_COMMAND: u16 = 0x20;
const MASTER_DATA: u16 = 0x21;
const SLAVE_COMMAND: u16 = 0xA0;
const SLAVE_DATA: u16 = 0xA1;

const OFFSET: u8 = 0x20;
const END_OF_INTERRUPT: u8 = 0x20;

pub fn init() {
    unsafe {
        // Start the initialisation sequence and tell each controller where the
        // other one is wired.
        outb(MASTER_COMMAND, 0x11);
        outb(SLAVE_COMMAND, 0x11);
        outb(MASTER_DATA, OFFSET);
        outb(SLAVE_DATA, OFFSET + 8);
        outb(MASTER_DATA, 0x04);
        outb(SLAVE_DATA, 0x02);
        outb(MASTER_DATA, 0x01);
        outb(SLAVE_DATA, 0x01);

        // Only the timer (IRQ0) and the keyboard (IRQ1) may interrupt us.
        outb(MASTER_DATA, 0xFC);
        outb(SLAVE_DATA, 0xFF);
    }
}

pub fn acknowledge(vector: u64) {
    unsafe {
        if vector >= OFFSET as u64 + 8 {
            outb(SLAVE_COMMAND, END_OF_INTERRUPT);
        }
        outb(MASTER_COMMAND, END_OF_INTERRUPT);
    }
}
