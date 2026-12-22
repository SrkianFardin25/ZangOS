//! The stack a program starts on.
//!
//! A C library does not start at its entry point and go: it reads the numbers
//! the kernel left on the stack - how many arguments there are, where they are,
//! and an auxiliary vector saying where the program headers are, how big a page
//! is and where the program's entry is. Without them a static binary reads
//! through a null pointer and dies.

use crate::arch::paging::{self, Space};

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
