//! The ELF loader.
//!
//! Which kind of ELF file this kernel can run - how wide its pointers are and
//! which class the header has to say - is a property of the machine, so the
//! loader asks the arch layer rather than assuming one.
//!
//! The kernel reads the file off the disk, copies each loadable segment to the
//! address the program was linked at, and returns the entry point. The segments
//! are identity-mapped, so writing to the address is writing to that memory.

use crate::drivers::ata::disk;
use crate::fs;

const PT_LOAD: u32 = 1;
const ET_EXEC: u16 = 2;

/// Loads a program into a process's window and returns its entry point.
pub struct Loaded {
    pub entry: u64,
    pub phdr: u64,
    pub phentsize: u64,
    pub phnum: u64,
}

pub fn load(index: usize, space: &crate::arch::paging::Space) -> Result<Loaded, &'static str> {
    let file = fs::get(index).ok_or("no such file")?;
    // The header is read into this call's own buffer and each segment is copied
    // straight from the disk into the program's window. Nothing is shared
    // between processes: one of them can be stopped half way through a read of
    // its own, and a buffer the whole kernel shares would hand it the other
    // one's bytes.
    let size = file.size as usize;
    if size < 64 {
        return Err("not an ELF file");
    }
    let mut header = [0u8; disk::SECTOR_SIZE];
    let first = header.len().min(size);
    fs::read_at(file, 0, &mut header[..first])?;
    if &header[0..4] != b"\x7fELF" {
        return Err("not an ELF file");
    }
    if header[4] != crate::arch::ELF_CLASS {
        return Err("this kernel cannot run that kind of ELF file");
    }
    if word(&header, 16) as u16 != ET_EXEC {
        return Err("not a static executable");
    }
    let entry = double(&header, 24);
    let table = double(&header, 32) as usize;
    let mut phdr = crate::arch::paging::WINDOW + table as u64;
    let entry_size = half(&header, 54) as usize;
    // A program header is seven words on this machine, and a file that says
    // anything smaller is not one this loader can walk.
    if entry_size < crate::arch::POINTER_BYTES * 7 {
        return Err("the program header table is too small for this machine");
    }
    let count = half(&header, 56) as usize;
    if count == 0 || table + count * entry_size > size {
        return Err("the program header table runs past the file");
    }
    // The table is a few hundred bytes for the programs here, and room is kept
    // for more: a program that links a lot of segments has a longer one.
    let mut table_bytes = [0u8; 32 * 64];
    let table_size = count * entry_size;
    if table_size > table_bytes.len() {
        return Err("too many program headers");
    }
    fs::read_at(file, table, &mut table_bytes[..table_size])?;

    for index in 0..count {
        let base = index * entry_size;
        if word(&table_bytes, base) != PT_LOAD {
            continue;
        }
        let offset = double(&table_bytes, base + 8) as usize;
        let address = double(&table_bytes, base + 16);
        let file_size = double(&table_bytes, base + 32) as usize;
        let memory_size = double(&table_bytes, base + 40) as usize;
        if offset + file_size > size || memory_size < file_size {
            return Err("a segment runs past the file");
        }
        if address < crate::arch::paging::WINDOW {
            // The first segment is the ELF headers, which the program does not
            // need once it is running.
            continue;
        }
        if offset <= table && table < offset + file_size {
            // The program headers live in this segment, and this is where the
            // program will find them.
            phdr = address + (table - offset) as u64;
        }
        // A segment is usually more than a page, and a page gets a frame of its
        // own when it is first touched: every block of the copy asks where the
        // page it lands on is, and the write is what touches it.
        let mut copied = 0;
        let mut block = [0u8; disk::SECTOR_SIZE];
        while copied < file_size {
            let at_address = address + copied as u64;
            // A block stops at the end of the page it lands on: the page after
            // it is a frame of its own, somewhere else in the machine.
            let page_left = (PAGE - (at_address % PAGE)) as usize;
            let take = (file_size - copied).min(block.len()).min(page_left);
            fs::read_at(file, offset + copied, &mut block[..take])?;
            let physical = crate::arch::paging::physical(space, at_address);
            unsafe {
                core::ptr::copy_nonoverlapping(block.as_ptr(), physical as *mut u8, take);
            }
            copied += take;
        }
        let mut index = file_size;
        while index < memory_size {
            let physical = crate::arch::paging::physical(space, address + index as u64);
            unsafe {
                core::ptr::write_volatile(physical as *mut u8, 0);
            }
            index += 1;
        }
    }
    Ok(Loaded {
        entry,
        phdr,
        phentsize: entry_size as u64,
        phnum: count as u64,
    })
}

fn half(image: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([image[at], image[at + 1]])
}

fn word(image: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([image[at], image[at + 1], image[at + 2], image[at + 3]])
}

fn double(image: &[u8], at: usize) -> u64 {
    let mut bytes = [0u8; 8];
    bytes.copy_from_slice(&image[at..at + 8]);
    u64::from_le_bytes(bytes)
}

// ---- the stack a program starts on ----
//
// Linux builds this in `create_elf_tables` (linux-7.3.10/fs/binfmt_elf.c): the
// numbers a C library reads off the stack before it runs - argc, argv, envp and
// the auxiliary vector.

use crate::arch::paging::{self, Space};
use crate::mm::page_alloc::PAGE;

/// Where a program's stack starts. It sits just below the heap, at the top of
/// the range a program owns.
pub const TOP: u64 = 0x7F_F000;

/// The most arguments a program is started with.
const MAX_ARGS: usize = 8;

const AT_NULL: u64 = 0;
const AT_PHDR: u64 = 3;
const AT_PHENT: u64 = 4;
const AT_PHNUM: u64 = 5;
const AT_PAGESZ: u64 = 6;
const AT_BASE: u64 = 7;
const AT_ENTRY: u64 = 9;
const AT_UID: u64 = 11;
const AT_EUID: u64 = 12;
const AT_GID: u64 = 13;
const AT_EGID: u64 = 14;
const AT_SECURE: u64 = 23;
const AT_RANDOM: u64 = 25;
const AT_EXECFN: u64 = 31;

/// What the loader knows about the program being started.
pub struct Start<'a> {
    pub entry: u64,
    pub phdr: u64,
    pub phentsize: u64,
    pub phnum: u64,
    pub name: &'a str,
}

/// Builds the stack and returns the stack pointer to start the program with.
/// With a space, the memory is reached through the kernel's own mapping of it;
/// without one, the machine is already running in the program's space.
pub fn build(space: Option<&Space>, start: &Start<'_>, args: &[&str]) -> u64 {
    let mut at = TOP;
    // The strings go on first, from the top down, so the pointers can be
    // written after them.
    let mut argv = [0u64; MAX_ARGS];
    let mut count = args.len().min(MAX_ARGS);
    if count == 0 {
        argv[0] = put(space, &mut at, start.name);
        count = 1;
    } else {
        for index in (0..count).rev() {
            argv[index] = put(space, &mut at, args[index]);
        }
    }
    let name_at = argv[0];

    // A program is promised some random bytes; a fixed pattern is enough for
    // now, and it is a real address it can read.
    at -= 16;
    let random_at = at;
    for index in 0..16u64 {
        write_bytes(
            space,
            random_at + index,
            &[(index as u8).wrapping_mul(37) ^ 0x5a],
        );
    }

    let aux = [
        (AT_PHDR, start.phdr),
        (AT_PHENT, start.phentsize),
        (AT_PHNUM, start.phnum),
        (AT_PAGESZ, 4096),
        (AT_BASE, 0),
        (AT_ENTRY, start.entry),
        (AT_UID, 0),
        (AT_EUID, 0),
        (AT_GID, 0),
        (AT_EGID, 0),
        (AT_SECURE, 0),
        (AT_RANDOM, random_at),
        (AT_EXECFN, name_at),
        (AT_NULL, 0),
    ];

    // argc, argv, a null, an empty environment, then the pairs.
    let words = 1 + count + 1 + 1 + aux.len() * 2;
    at -= (words as u64) * 8;
    at &= !15;
    let mut cursor = at;
    write_u64(space, cursor, count as u64); // argc
    cursor += 8;
    for pointer in argv.iter().take(count) {
        write_u64(space, cursor, *pointer);
        cursor += 8;
    }
    write_u64(space, cursor, 0); // end of argv
    cursor += 8;
    write_u64(space, cursor, 0); // end of envp
    cursor += 8;
    for (kind, value) in aux {
        write_u64(space, cursor, kind);
        cursor += 8;
        write_u64(space, cursor, value);
        cursor += 8;
    }
    at
}

/// Writes one string at the top of the stack and returns where it landed.
fn put(space: Option<&Space>, at: &mut u64, text: &str) -> u64 {
    let bytes = text.as_bytes();
    *at -= bytes.len() as u64 + 1;
    write_bytes(space, *at, bytes);
    write_bytes(space, *at + bytes.len() as u64, &[0]);
    *at
}

fn target(space: Option<&Space>, address: u64) -> u64 {
    match space {
        Some(space) => paging::physical(space, address),
        None => address,
    }
}

fn write_u64(space: Option<&Space>, address: u64, value: u64) {
    let at = target(space, address);
    unsafe { core::ptr::write_volatile(at as *mut u64, value) };
}

fn write_bytes(space: Option<&Space>, address: u64, bytes: &[u8]) {
    for (offset, byte) in bytes.iter().enumerate() {
        let at = target(space, address + offset as u64);
        unsafe { core::ptr::write_volatile(at as *mut u8, *byte) };
    }
}
