//! A program can say which of its pages it may write: a read-only page refuses
//! a write, and the page takes writes again once the program asks for it.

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

static READ_ONLY: &[u8] = b"protect: the read-only page refused the write\n";
static READ_ONLY_TOOK: &[u8] = b"protect: the read-only page took the write\n";
static WRITABLE: &[u8] = b"protect: the page is writable again\n";
static WRITABLE_LOST: &[u8] = b"protect: the page stayed read-only\n";
static NO_MPROTECT: &[u8] = b"protect: mprotect failed\n";
static NO_ROOM: &[u8] = b"protect: mmap failed\n";
static DONE: &[u8] = b"protect: done\n";

const PAGE: u64 = 4096;
const READ: u64 = 1;
const WRITE: u64 = 2;
const MARK: u64 = 0x1111_2222_3333_4444;
const AGAIN: u64 = 0x5555_6666_7777_8888;

#[no_mangle]
#[no_mangle]
pub extern "C" fn program_main() -> ! {
    unsafe {
        let base = syscall6(9, 0, PAGE, 3, 0x22, u64::MAX, 0);
        if base < 0 {
            say(NO_ROOM.as_ptr(), NO_ROOM.len() as u64);
            syscall1(60, 1);
        }
        let spot = base as *mut u64;
        core::ptr::write_volatile(spot, MARK);
        if syscall3(10, base as u64, PAGE, READ) < 0 {
            say(NO_MPROTECT.as_ptr(), NO_MPROTECT.len() as u64);
            syscall1(60, 1);
        }
        // The write to a read-only page has to end the process that makes it,
        // so a copy of this program makes it and the parent hears how it ended.
        let child = syscall1(57, 0);
        if child == 0 {
            core::ptr::write_volatile(spot, AGAIN);
            syscall1(60, 0);
        }
        let mut status = 0i32;
        syscall3(61, child as u64, core::ptr::addr_of_mut!(status) as u64, 0);
        if status != 0 {
            say(READ_ONLY.as_ptr(), READ_ONLY.len() as u64);
        } else {
            say(READ_ONLY_TOOK.as_ptr(), READ_ONLY_TOOK.len() as u64);
        }
        if core::ptr::read_volatile(spot as *const u64) != MARK {
            say(READ_ONLY_TOOK.as_ptr(), READ_ONLY_TOOK.len() as u64);
        }
        if syscall3(10, base as u64, PAGE, READ | WRITE) < 0 {
            say(NO_MPROTECT.as_ptr(), NO_MPROTECT.len() as u64);
            syscall1(60, 1);
        }
        core::ptr::write_volatile(spot, AGAIN);
        if core::ptr::read_volatile(spot as *const u64) == AGAIN {
            say(WRITABLE.as_ptr(), WRITABLE.len() as u64);
        } else {
            say(WRITABLE_LOST.as_ptr(), WRITABLE_LOST.len() as u64);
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
