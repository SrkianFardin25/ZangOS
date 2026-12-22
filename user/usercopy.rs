//! A Linux program that asks the kernel to move bytes through buffers it does
//! not own: memory below its window, and a buffer that starts inside the window
//! and ends past it. Linux refuses those with EFAULT before it copies anything
//! (fs/read_write.c:564 for a read, :677 for a write), and a kernel that copies
//! anyway writes into, or reads out, memory the program has no right to.
//!
//! The program also moves bytes through a buffer it does own, so that a kernel
//! which refuses everything does not pass.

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

/// The answer a program gets when the buffer it named is not its own.
const EFAULT: i64 = -14;
/// Memory outside the program's window, below the end of the identity map the
/// kernel keeps: the kernel's own memory, not the program's.
const BELOW_WINDOW: u64 = 0x600_0000;
/// A buffer whose first four bytes are inside the window and whose last four
/// are past its end (0x400000 + 0x800000 = 0xc00000).
const STRADDLING: u64 = 0xbf_fffc;

unsafe fn print(text: &[u8]) {
    unsafe {
        syscall3(1, 1, text.as_ptr() as u64, text.len() as u64);
    }
}

unsafe fn print_number(value: i64) {
    let mut digits = [0u8; 24];
    let mut at = 24usize;
    let mut left = if value < 0 {
        (value as u64).wrapping_neg()
    } else {
        value as u64
    };
    if left == 0 {
        unsafe { print(b"0") };
        return;
    }
    while left > 0 {
        at -= 1;
        unsafe { *digits.as_mut_ptr().add(at) = b'0'.wrapping_add((left % 10) as u8) };
        left /= 10;
    }
    if value < 0 {
        at -= 1;
        unsafe { *digits.as_mut_ptr().add(at) = b'-' };
    }
    let text = unsafe { core::slice::from_raw_parts(digits.as_ptr().add(at), 24 - at) };
    unsafe { print(text) };
}

unsafe fn show(name: &[u8], answer: i64) {
    unsafe {
        print(b"usercopy: ");
        print(name);
        print(b"=");
        print_number(answer);
        print(b"\n");
    }
}

// The kernel enters a program with the stack 16-byte aligned, the same as
// Linux does, and a function entered by `call` expects 8 more bytes than that
// (its return address). Aligning here and calling in gives the code below the
// stack it was compiled for; without it the first 16-byte move into the stack
// frame faults, on Linux as well.
core::arch::global_asm!(
    ".global _start",
    "_start:",
    "and rsp, -16",
    "call usercopy_main",
);

#[no_mangle]
pub extern "C" fn usercopy_main() -> ! {
    let mut own = [0u8; 16];
    let mut good = true;
    unsafe {
        // A buffer the program owns has to keep working: the check must refuse
        // what is not the program's, not everything.
        let opened = syscall3(2, b"/hello.txt\0".as_ptr() as u64, 0, 0);
        if opened < 0 {
            show(b"open", opened);
            good = false;
        }
        let own_read = if opened < 0 {
            opened
        } else {
            syscall3(0, opened as u64, own.as_mut_ptr() as u64, 16)
        };
        show(b"own-read", own_read);
        if own_read <= 0 {
            good = false;
        }

        // A write whose buffer is the kernel's memory, not the program's.
        let far_write = syscall3(1, 1, BELOW_WINDOW, 8);
        show(b"far-write", far_write);
        if far_write != EFAULT {
            good = false;
        }

        // A read into the same memory: the kernel must not write there.
        let far_read = if opened < 0 {
            opened
        } else {
            syscall3(0, opened as u64, BELOW_WINDOW, 8)
        };
        show(b"far-read", far_read);
        if far_read != EFAULT {
            good = false;
        }

        // A buffer that starts inside the window and ends past it.
        let straddling = syscall3(1, 1, STRADDLING, 8);
        show(b"straddling-write", straddling);
        if straddling != EFAULT {
            good = false;
        }

        if good {
            print(b"usercopy: ok\n");
        } else {
            print(b"usercopy: wrong answer\n");
        }
        print(b"usercopy: done\n");
    }
    unsafe { syscall1(60, 0) };
    loop {}
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
