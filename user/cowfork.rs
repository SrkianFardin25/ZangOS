//! A copy of a process shares the pages its parent has touched until one of
//! them writes to one: the writer gets a page of its own, and the other keeps
//! what it had. A page whose other owner has already gone is not copied: it is
//! simply made writable again.

#![no_std]
#![no_main]

use core::arch::asm;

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

core::arch::global_asm!(
    ".section .text",
    ".globl _start",
    "_start:",
    "and rsp, -16",
    "call program_main",
    "hlt",
);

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

#[inline(always)]
unsafe fn syscall6(
    number: u64,
    first: u64,
    second: u64,
    third: u64,
    fourth: u64,
    fifth: u64,
    sixth: u64,
) -> i64 {
    let result: i64;
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") number as i64 => result,
            in("rdi") first,
            in("rsi") second,
            in("rdx") third,
            in("r10") fourth,
            in("r8") fifth,
            in("r9") sixth,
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

static COPIED: &[u8] = b"cowfork: the writer got a page of its own\n";
static PARENT_KEPT: &[u8] = b"cowfork: parent kept its page\n";
static COPIED_LOST: &[u8] = b"cowfork: the writer lost its page\n";
static REUSED: &[u8] = b"cowfork: the last owner reused the page\n";
static REUSE_LOST: &[u8] = b"cowfork: the last owner lost the page\n";
static SHARED_KEPT: &[u8] = b"cowfork: parent kept the shared page\n";
static SHARED_LOST: &[u8] = b"cowfork: parent lost the shared page\n";
static NO_ROOM: &[u8] = b"cowfork: mmap failed\n";
static DONE: &[u8] = b"cowfork: done\n";

const PAGE: u64 = 4096;
const BEFORE_A: u64 = 0xAAAA_0001;
const PARENT_A: u64 = 0xCCCC_0003;
const CHILD_A: u64 = 0xDDDD_0004;
const BEFORE_B: u64 = 0xBBBB_0002;

#[no_mangle]
#[no_mangle]
pub extern "C" fn program_main() -> ! {
    unsafe {
        // Two pages: the first is the one both processes write to, the second
        // is the one only the parent writes to, after the copy has gone.
        let base = syscall6(9, 0, 2 * PAGE, 3, 0x22, u64::MAX, 0);
        if base < 0 {
            say(NO_ROOM.as_ptr(), NO_ROOM.len() as u64);
            syscall1(60, 1);
        }
        let first = base as *mut u64;
        let second = (base as u64 + PAGE) as *mut u64;
        core::ptr::write_volatile(first, BEFORE_A);
        core::ptr::write_volatile(second, BEFORE_B);
        let child = syscall1(57, 0);
        if child == 0 {
            // Both processes share this page; the first one to write gets a
            // page of its own.
            core::ptr::write_volatile(first, CHILD_A);
            if core::ptr::read_volatile(first as *const u64) == CHILD_A {
                say(COPIED.as_ptr(), COPIED.len() as u64);
            } else {
                say(COPIED_LOST.as_ptr(), COPIED_LOST.len() as u64);
            }
            syscall1(60, 0);
        }
        let mut status = 0i32;
        syscall3(61, child as u64, core::ptr::addr_of_mut!(status) as u64, 0);
        // The copy's write left the parent the only owner of the page it still
        // points at, so this write must not cost a copy.
        core::ptr::write_volatile(first, PARENT_A);
        if core::ptr::read_volatile(first as *const u64) == PARENT_A {
            say(REUSED.as_ptr(), REUSED.len() as u64);
        } else {
            say(REUSE_LOST.as_ptr(), REUSE_LOST.len() as u64);
        }
        if core::ptr::read_volatile(second as *const u64) == BEFORE_B {
            say(SHARED_KEPT.as_ptr(), SHARED_KEPT.len() as u64);
        } else {
            say(SHARED_LOST.as_ptr(), SHARED_LOST.len() as u64);
        }
        say(DONE.as_ptr(), DONE.len() as u64);
        syscall1(60, 0);
    }
    loop {}
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
