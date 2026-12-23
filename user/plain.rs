//! A Linux program that waits for the keyboard and installs no handler, so the
//! default action of an interrupt is what has to happen to it.

#![no_std]
#![no_main]

use core::arch::asm;

static mut SLEEP: [u64; 2] = [0, 100_000_000];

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

core::arch::global_asm!(
    ".section .text",
    ".globl _start",
    "_start:",
    "and rsp, -16",
    "call program_main",
    "hlt",
);

#[no_mangle]
pub extern "C" fn program_main() -> ! {
    unsafe {
        syscall3(
            1,
            1,
            b"plain: waiting with no handler\n".as_ptr() as u64,
            b"plain: waiting with no handler\n".len() as u64,
        );
    }
    loop {
        unsafe {
            syscall3(35, core::ptr::addr_of!(SLEEP) as u64, 0, 0);
        }
    }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
