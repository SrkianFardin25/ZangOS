//! A Linux program that asks the kernel whether it may use a file, the way a
//! shell does before it runs a command it was given by name.

#![no_std]
#![no_main]

use core::arch::asm;

#[inline(always)]
unsafe fn syscall2(number: u64, first: u64, second: u64) -> i64 {
    let result: i64;
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") number as i64 => result,
            in("rdi") first,
            in("rsi") second,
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

unsafe fn write(text: &[u8]) {
    unsafe {
        syscall3(1, 1, text.as_ptr() as u64, text.len() as u64);
    }
}

unsafe fn show(name: &[u8], mode: u64, wanted: i64) {
    let answer = unsafe { syscall2(21, name.as_ptr() as u64, mode) };
    if answer == wanted {
        unsafe { write(b"access: ok\n") };
    } else {
        unsafe { write(b"access: wrong answer\n") };
    }
}

#[no_mangle]
#[no_mangle]
pub extern "C" fn program_main() -> ! {
    unsafe {
        // The call a shell makes before it runs a name it was given.
        show(b"/motd.txt\0", 0, 0);
        show(b"/nope.txt\0", 0, -2);
        show(b"/docs/readme.txt\0", 4 | 2, 0);
        show(b"/docs\0", 1, 0);
        // A name whose way is blocked by a file is not the same answer as a name
        // that is not there: Linux calls the first one ENOTDIR.
        show(b"/motd.txt/child\0", 0, -20);
        show(b"/nope/child\0", 0, -2);
        write(b"access: done\n");
        syscall2(60, 0, 0);
    }
    loop {}
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
