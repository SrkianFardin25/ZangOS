//! The frames of physical memory: handing one out, taking one back, and wiping
//! it before a program can read what the last one wrote.
//!
//! Linux keeps this in `linux-7.3.10/mm/page_alloc.c`; the page tables that use
//! the frames stay in `arch/x86/mm/paging.rs`.

use crate::arch::paging::WINDOW_SIZE;

pub(crate) const FRAME_START: u64 = 0x0180_0000;
pub(crate) const FRAME_END: u64 = 0x0780_0000;
pub(crate) static mut NEXT_FRAME: u64 = FRAME_START;

/// How many frames the machine has room for.
const FRAMES: usize = ((FRAME_END - FRAME_START) / PAGE) as usize;

/// How many address spaces hold each frame. A frame with one owner is that
/// owner's alone; a frame two processes share after a fork has two, and the
/// last one to let go frees it (linux-7.3.10/include/linux/mm.h:2057, where
/// `page_count` is the same count).
static mut REFS: [u8; FRAMES] = [0; FRAMES];

/// The slot a frame's count lives in.
fn slot(frame: u64) -> usize {
    ((frame - FRAME_START) / PAGE) as usize
}

/// How many owners a frame has.
pub(crate) fn owners(frame: u64) -> u8 {
    unsafe { REFS[slot(frame)] }
}

/// One more owner for a frame. A count that is already at its ceiling stays
/// there: a wrapped count would free a frame that is still in use.
pub(crate) fn hold(frame: u64) {
    let index = slot(frame);
    unsafe {
        if REFS[index] < u8::MAX {
            REFS[index] += 1;
        } else {
            crate::lib::print_line(&format_args!("COW: refcount overflow"));
        }
    }
}

/// One owner fewer, and the frame goes back when the last one lets go.
pub(crate) fn drop_frame(frame: u64) -> bool {
    let index = slot(frame);
    unsafe {
        if REFS[index] == 0 {
            return false;
        }
        REFS[index] -= 1;
        if REFS[index] == 0 {
            release(frame, 1);
            return true;
        }
    }
    false
}

pub(crate) static mut FREE: u64 = 0;

/// How many frames are in use right now, one per page handed out and not yet
/// given back.
pub(crate) static mut IN_USE: u64 = 0;

/// The number of frames in use.
pub(crate) fn in_use() -> u64 {
    unsafe { IN_USE }
}

pub(crate) const PAGE: u64 = 4096;

/// Hands out zeroed frames, one 2 MiB window at a time.
pub(crate) fn frames(count: u64) -> Option<u64> {
    let size = count * PAGE;
    unsafe {
        // A run that came back is used before fresh memory is taken.
        let mut link: *mut u64 = core::ptr::addr_of_mut!(FREE);
        while *link != 0 {
            let run = *link;
            let available = *((run + 8) as *const u64);
            if available >= count {
                if available == count {
                    *link = *(run as *const u64);
                } else {
                    let rest = run + size;
                    *(rest as *mut u64) = *(run as *const u64);
                    *((rest + 8) as *mut u64) = available - count;
                    *link = rest;
                }
                zero(run, size);
                own(run, count);
                unsafe {
                    IN_USE += count;
                }
                return Some(run);
            }
            link = run as *mut u64;
        }
        let mut start = NEXT_FRAME;
        if size >= WINDOW_SIZE {
            start = start.div_ceil(WINDOW_SIZE) * WINDOW_SIZE;
        }
        let end = start + size;
        if end > FRAME_END {
            return None;
        }
        NEXT_FRAME = end;
        zero(start, size);
        own(start, count);
        unsafe {
            IN_USE += count;
        }
        Some(start)
    }
}

/// Gives a run of frames back, to be handed out again.
pub(crate) fn release(start: u64, count: u64) {
    for page in 0..count {
        let index = slot(start + page * PAGE);
        unsafe {
            // A frame still held by somebody else must never be handed out
            // again: the address space that let go of it first would be writing
            // into another process's memory.
            if REFS[index] > 1 {
                crate::lib::print_line(&format_args!("COW: frame released while still shared"));
            }
            REFS[index] = 0;
        }
    }
    unsafe {
        IN_USE -= count;
        *(start as *mut u64) = FREE;
        *((start + 8) as *mut u64) = count;
        FREE = start;
    }
}

/// The count a fresh run starts with: one owner for every page of it.
fn own(start: u64, count: u64) {
    for page in 0..count {
        let index = slot(start + page * PAGE);
        unsafe {
            REFS[index] = 1;
        }
    }
}

pub(crate) fn zero(start: u64, size: u64) {
    let mut at = start;
    while at < start + size {
        unsafe {
            core::ptr::write_volatile(at as *mut u64, 0);
        }
        at += 8;
    }
}
