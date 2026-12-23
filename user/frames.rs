//! How much memory a copy of a process costs. This touches two pages and forks:
//! the pages are shared with the copy, so the copy costs the page tables and
//! nothing else.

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

static NO_ROOM: &[u8] = b"frames: mmap failed\n";
static DONE: &[u8] = b"frames: done\n";

const PAGE: u64 = 4096;

#[no_mangle]
#[no_mangle]
pub extern "C" fn program_main() -> ! {
    unsafe {
        let base = syscall6(9, 0, 2 * PAGE, 3, 0x22, u64::MAX, 0);
        if base < 0 {
            say(NO_ROOM.as_ptr(), NO_ROOM.len() as u64);
            syscall1(60, 1);
        }
        core::ptr::write_volatile(base as *mut u64, 0x1111_2222_3333_4444);
        core::ptr::write_volatile((base as u64 + PAGE) as *mut u64, 0x5555_6666_7777_8888);
        let child = syscall1(57, 0);
        if child == 0 {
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
