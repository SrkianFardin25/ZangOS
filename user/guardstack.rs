//! A program that recurses without end. Its stack has to meet something that
//! stops it before it reaches memory that belongs to something else, and what
//! it meets has to be a fault, not a quiet write into the heap beside it.

#![no_std]
#![no_main]

use core::arch::asm;

core::arch::global_asm!(
    ".section .text",
    ".globl _start",
    "_start:",
    "and rsp, -16",
    "call program_main",
    "hlt",
);

#[inline(always)]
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

static MARKED: &[u8] = b"guardstack: the heap was marked before the recursion\n";
static RECURSING: &[u8] = b"guardstack: the recursion has started\n";
static DONE: &[u8] = b"guardstack: the recursion returned, which it cannot\n";
static BOUNDED: &[u8] = b"guardstack: a bounded loop finished\n";

/// Where the heap starts, and the word written there before the stack is given
/// a chance to reach it (kernel/syscall.rs: `HEAP_START`).
const HEAP_START: u64 = 0x80_0000;
const MARK: u64 = 0x5a5a_5a5a_1234_5678;

static mut MARKER: u64 = MARK;

/// A frame with a real local in it, so every level touches its own page of the
/// stack instead of the compiler turning the call into a jump.
#[inline(never)]
unsafe fn recurse(depth: u64) -> u64 {
    let mut room = [0u64; 32];
    // The address of the local is taken and written through, so every level has
    // to have its own frame on the stack: a compiler is free to turn a call that
    // only passes a number along into a loop, and a loop would never grow the
    // stack this test is about.
    let at = core::ptr::addr_of_mut!(room) as *mut u64;
    core::ptr::write_volatile(at, depth);
    core::ptr::write_volatile(at.add(31), depth);
    let deeper = recurse(depth + 1);
    core::ptr::read_volatile(at).wrapping_add(deeper)
}

#[no_mangle]
pub extern "C" fn program_main() -> ! {
    unsafe {
        // The heap is grown and marked first: whatever the stack does next, this
        // word is what says whether the stack got into the heap.
        syscall1(12, HEAP_START + 0x1000);
        core::ptr::write_volatile(HEAP_START as *mut u64, MARK);
        say(MARKED.as_ptr(), MARKED.len() as u64);
        say(RECURSING.as_ptr(), RECURSING.len() as u64);
        // A bounded recursion first: if the stack can reach the program's own
        // text, this many frames put it there, and the return path then runs
        // whatever the stack left behind.
        let mut level = 0u64;
        let mut room = [0u64; 32];
        while level < 16000 {
            let at = core::ptr::addr_of_mut!(room) as *mut u64;
            core::ptr::write_volatile(at, level);
            level += 1;
        }
        let _ = room;
        say(BOUNDED.as_ptr(), BOUNDED.len() as u64);
        let depth = recurse(0);
        let _ = depth;
        say(DONE.as_ptr(), DONE.len() as u64);
        syscall1(60, 0);
    }
    loop {}
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
