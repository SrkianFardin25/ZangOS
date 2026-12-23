//! A copy of a process has to keep the memory its parent had, and be able to
//! write its own: this writes into the window before the fork, and in both
//! processes afterwards, and reads each value back.
//!
//! This is the shape of bug #95: a child of a fork losing what its parent wrote.
//! On the shipped kernel it passes: five runs of this session on d98e44d with
//! nothing else changed, 2026-12-23, so it is a test, not a marked failure.
//! The fault was seen under a kernel carrying debug instrumentation. There the
//! child read back a value that was not the parent's, while its own write at
//! the same address and the parent's own round trip both worked, and the
//! kernel's copy of the window frame did hold the parent's value
//! (`COPY: from ... to ... 0x1111222233334444`, and the child's page-table
//! entry pointed at the frame that copy wrote).
//!
//! Ruled out in that build, each one measured rather than guessed: a wrong CR3
//! in ring 3 and in the timer frame (both the page table the process owns), an
//! enter/resume mismatch, a second page table or window handed to the child
//! when it was created, an allocation inside a live window, a frame released
//! twice, a live process holding a free frame, the kernel overlapping the
//! frames (the kernel ends at 0x142E000, frames start at 0x1800000), the layout
//! of the saved context, a write from the parent's own window, a stale TLB (a
//! CR4.PGE toggle plus `invlpg` changed nothing) and the timer frequency (4 Hz
//! changed nothing).
//!
//! So #95 is intermittent and parked, and this is its standing shape: the day a
//! fork stops carrying the parent's memory again, this session says so by name.

#![no_std]
#![no_main]

use core::arch::asm;

#[inline(always)]

core::arch::global_asm!(
    ".section .text",
    ".globl _start",
    "_start:",
    "and rsp, -16",
    "call program_main",
    "hlt",
);

unsafe fn syscall1(number: u64, first: u64) -> i64 {
    let result: i64;
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") number as i64 => result,
            in("rdi") first,
            lateout("rcx") _,
            lateout("r11") _,
        );
    }
    result
}

#[inline(always)]
unsafe fn syscall3(number: u64, first: u64, second: u64, third: u64) -> i64 {
    let result: i64;
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") number as i64 => result,
            in("rdi") first,
            in("rsi") second,
            in("rdx") third,
            lateout("rcx") _,
            lateout("r11") _,
        );
    }
    result
}

unsafe fn say(text: *const u8, length: u64) {
    unsafe {
        syscall3(1, 1, text as u64, length);
    }
}

static PARENT_OK: &[u8] = b"forkround: parent kept it\n";
static PARENT_BAD: &[u8] = b"forkround: parent lost it\n";
static CHILD_OK: &[u8] = b"forkround: child kept it\n";
static CHILD_BAD: &[u8] = b"forkround: child lost it\n";
static CHILD_WROTE: &[u8] = b"forkround: child wrote it\n";
static CHILD_NO_WRITE: &[u8] = b"forkround: child lost its write\n";
static DONE: &[u8] = b"forkround: done\n";

const SLOT: u64 = 0x60_0000;
const BEFORE: u64 = 0x1111_2222_3333_4444;
const AFTER: u64 = 0x5555_6666_7777_8888;

#[no_mangle]
#[no_mangle]
pub extern "C" fn program_main() -> ! {
    unsafe {
        let spot = SLOT as *mut u64;
        core::ptr::write_volatile(spot, BEFORE);
        if core::ptr::read_volatile(spot as *const u64) == BEFORE {
            say(PARENT_OK.as_ptr(), PARENT_OK.len() as u64);
        } else {
            say(PARENT_BAD.as_ptr(), PARENT_BAD.len() as u64);
        }
        let child = syscall1(57, 0);
        if child == 0 {
            // A copy starts with the memory its parent had.
            if core::ptr::read_volatile(spot as *const u64) == BEFORE {
                say(CHILD_OK.as_ptr(), CHILD_OK.len() as u64);
            } else {
                say(CHILD_BAD.as_ptr(), CHILD_BAD.len() as u64);
            }
            core::ptr::write_volatile(spot, AFTER);
            if core::ptr::read_volatile(spot as *const u64) == AFTER {
                say(CHILD_WROTE.as_ptr(), CHILD_WROTE.len() as u64);
            } else {
                say(CHILD_NO_WRITE.as_ptr(), CHILD_NO_WRITE.len() as u64);
            }
            syscall1(60, 0);
        }
        let mut status = 0i32;
        syscall3(61, child as u64, core::ptr::addr_of_mut!(status) as u64, 0);
        say(DONE.as_ptr(), DONE.len() as u64);
        syscall1(60, 0);
    }
    loop {}
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
