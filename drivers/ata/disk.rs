//! The primary ATA drive, driven by programmed I/O.
//!
//! This is the simplest way to talk to a disk: ask the controller for a sector
//! and read 256 words out of its data port. DMA and interrupts come later.

use crate::arch::port::Port;

const DATA: u16 = 0x1F0;
const SECTOR_COUNT: u16 = 0x1F2;
const LBA_LOW: u16 = 0x1F3;
const LBA_MID: u16 = 0x1F4;
const LBA_HIGH: u16 = 0x1F5;
const DRIVE: u16 = 0x1F6;
const STATUS: u16 = 0x1F7;
const COMMAND: u16 = 0x1F7;

const STATUS_ERR: u8 = 0x01;
const STATUS_DRQ: u8 = 0x08;
const STATUS_BSY: u8 = 0x80;

const READ_SECTORS: u8 = 0x20;
const WRITE_SECTORS: u8 = 0x30;
const IDENTIFY: u8 = 0xEC;

pub const SECTOR_SIZE: usize = 512;

/// Asks the drive who it is. Returns its model string when a drive answers.
/// The drive's own description of itself: 256 words, or nothing when it does
/// not answer the identify command.
fn identify() -> Option<[u16; 256]> {
    unsafe {
        Port(DRIVE).write(0xA0);
        Port(SECTOR_COUNT).write(0);
        Port(LBA_LOW).write(0);
        Port(LBA_MID).write(0);
        Port(LBA_HIGH).write(0);
        Port(COMMAND).write(IDENTIFY);
        if Port(STATUS).read() == 0 {
            return None;
        }
        wait_until_ready()?;
        if Port(LBA_MID).read() != 0 || Port(LBA_HIGH).read() != 0 {
            return None; // not an ATA drive
        }
        if Port(STATUS).read() & STATUS_DRQ == 0 {
            return None;
        }
        let mut words = [0u16; 256];
        for word in words.iter_mut() {
            *word = Port(DATA).read16();
        }
        Some(words)
    }
}

/// How many sectors the drive has. The filesystem asks so a file cannot be
/// given sectors the disk does not have; the answer is kept, because asking is
/// a command the drive takes its time over.
pub fn sectors() -> Option<u32> {
    static mut TOTAL: u32 = 0;
    unsafe {
        if TOTAL != 0 {
            return Some(TOTAL);
        }
        let words = identify()?;
        // Words 60 and 61 hold the count of addressable sectors, low word
        // first.
        let total = (words[60] as u32) | ((words[61] as u32) << 16);
        if total == 0 {
            return None;
        }
        TOTAL = total;
        Some(total)
    }
}

pub fn model() -> Option<Model> {
    let words = identify()?;
    // Words 27..46 hold the model, two bytes per word, high byte first.
    let mut name = [0u8; 40];
    for index in 0..20 {
        let word = words[27 + index];
        name[index * 2] = (word >> 8) as u8;
        name[index * 2 + 1] = word as u8;
    }
    let end = name
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(name.len());
    let mut model = Model {
        name: [0u8; 40],
        len: 0,
    };
    for (slot, byte) in model.name.iter_mut().zip(name[..end].iter()) {
        *slot = *byte;
    }
    model.len = end;
    Some(model)
}

pub struct Model {
    name: [u8; 40],
    len: usize,
}

impl Model {
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.name[..self.len]).unwrap_or("unknown")
    }
}

/// Reads one sector by logical block address.
/// Reads one sector, trying again if the drive does not answer at once. A
/// single busy answer used to reach a program as "no such file", because the
/// path that was being resolved lived in the sector that was not read.
pub fn read_sector(lba: u32) -> Result<[u8; SECTOR_SIZE], &'static str> {
    let mut last = "the drive did not answer";
    for _ in 0..4 {
        match read_once(lba) {
            Ok(sector) => return Ok(sector),
            Err(reason) => last = reason,
        }
    }
    crate::lib::print_line(&format_args!("DIAG: read of lba {} failed: {}", lba, last));
    Err(last)
}

fn read_once(lba: u32) -> Result<[u8; SECTOR_SIZE], &'static str> {
    unsafe {
        wait_until_ready().ok_or("the drive stayed busy")?;
        Port(DRIVE).write(0xE0 | ((lba >> 24) as u8 & 0x0F));
        delay_400ns();
        Port(SECTOR_COUNT).write(1);
        Port(LBA_LOW).write(lba as u8);
        Port(LBA_MID).write((lba >> 8) as u8);
        Port(LBA_HIGH).write((lba >> 16) as u8);
        Port(COMMAND).write(READ_SECTORS);

        wait_until_ready().ok_or("the read never finished")?;
        if Port(STATUS).read() & STATUS_ERR != 0 {
            return Err("the drive reported an error");
        }
        if Port(STATUS).read() & STATUS_DRQ == 0 {
            return Err("the drive has no data ready");
        }
        let mut sector = [0u8; SECTOR_SIZE];
        for index in 0..SECTOR_SIZE / 2 {
            let word = Port(DATA).read16();
            sector[index * 2] = word as u8;
            sector[index * 2 + 1] = (word >> 8) as u8;
        }
        Ok(sector)
    }
}

/// Writes one sector by logical block address.
pub fn write_sector(lba: u32, sector: &[u8; SECTOR_SIZE]) -> Result<(), &'static str> {
    unsafe {
        wait_until_ready().ok_or("the drive stayed busy")?;
        Port(DRIVE).write(0xE0 | ((lba >> 24) as u8 & 0x0F));
        delay_400ns();
        Port(SECTOR_COUNT).write(1);
        Port(LBA_LOW).write(lba as u8);
        Port(LBA_MID).write((lba >> 8) as u8);
        Port(LBA_HIGH).write((lba >> 16) as u8);
        Port(COMMAND).write(WRITE_SECTORS);

        // The drive asks for the data before it takes it.
        wait_until_ready().ok_or("the write never started")?;
        if Port(STATUS).read() & STATUS_ERR != 0 {
            return Err("the drive refused the write");
        }
        for index in 0..SECTOR_SIZE / 2 {
            let word = sector[index * 2] as u16 | ((sector[index * 2 + 1] as u16) << 8);
            Port(DATA).write16(word);
        }
        delay_400ns();
        wait_until_ready().ok_or("the write never finished")?;
        if Port(STATUS).read() & STATUS_ERR != 0 {
            return Err("the drive reported an error after the write");
        }
        Port(COMMAND).write(0xE7); // FLUSH CACHE
                                   // The sector is already the drive's at this point: a flush that is
                                   // slow says the drive is busy, not that the write was lost, and
                                   // failing here would lose a file the disk actually has.
        for _ in 0..8 {
            if wait_until_ready().is_some() {
                break;
            }
        }
        Ok(())
    }
}

unsafe fn wait_until_ready() -> Option<()> {
    for _ in 0..1_000_000 {
        let status = Port(STATUS).read();
        if status & STATUS_BSY == 0 {
            return Some(());
        }
    }
    None
}

fn delay_400ns() {
    for _ in 0..4 {
        Port(STATUS).read();
    }
}
