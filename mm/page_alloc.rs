//! The frames of physical memory: handing one out, taking one back, and wiping
//! it before a program can read what the last one wrote.
//!
//! Linux keeps this in `linux-7.3.10/mm/page_alloc.c`; the page tables that use
//! the frames stay in `arch/x86/mm/paging.rs`.

use crate::arch::paging::WINDOW_SIZE;

pub(crate) const FRAME_START: u64 = 0x0180_0000;
pub(crate) const FRAME_END: u64 = 0x0780_0000;
pub(crate) static mut NEXT_FRAME: u64 = FRAME_START;

pub(crate) static mut FREE: u64 = 0;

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
        Some(start)
    }
}

/// Gives a run of frames back, to be handed out again.
pub(crate) fn release(start: u64, count: u64) {
    unsafe {
        *(start as *mut u64) = FREE;
        *((start + 8) as *mut u64) = count;
        FREE = start;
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
