//! A Linux program that asks for a copy of a descriptor, reads through the copy,
//! closes the original, and reads through the copy again.

#![no_std]
#![no_main]

use core::arch::asm;

const PATH: &[u8] = b"/motd.txt\0";

static mut BUFFER: [u8; 32] = [0; 32];
static mut NUMBER: [u8; 8] = [0; 8];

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

unsafe fn write_number(mut value: i64) {
    unsafe {
        let buffer = core::ptr::addr_of_mut!(NUMBER) as *mut u8;
        let mut digits = 0;
        if value == 0 {
            *buffer = b'0';
            digits = 1;
        }
        while value > 0 {
            *buffer.add(digits) = b'0' + (value % 10) as u8;
            value /= 10;
            digits += 1;
        }
        for index in 0..digits / 2 {
            core::ptr::swap(buffer.add(index), buffer.add(digits - 1 - index));
        }
        write(core::slice::from_raw_parts(buffer, digits));
    }
}

#[no_mangle]
#[no_mangle]
pub extern "C" fn program_main() -> ! {
    unsafe {
        let opened = syscall3(2, PATH.as_ptr() as u64, 0, 0);
        write(b"dup: opened /motd.txt on ");
        write_number(opened);
        write(b"\n");
        if opened < 0 {
            syscall3(60, 1, 0, 0);
        }
        // A copy of the descriptor, in the lowest free slot at or above 4.
        let copy = syscall3(72, opened as u64, 0, 4);
        write(b"dup: the copy is ");
        write_number(copy);
        write(b"\n");
        if copy < 0 {
            syscall3(60, 1, 0, 0);
        }
        let buffer = core::ptr::addr_of_mut!(BUFFER) as *mut u8;
        let first = syscall3(0, copy as u64, buffer as u64, 20);
        write(b"dup: the copy read ");
        write_number(first);
        write(b" bytes: ");
        write(core::slice::from_raw_parts(buffer, first.max(0) as usize));
        write(b"\n");
        syscall3(3, opened as u64, 0, 0); // the original is gone
        let second = syscall3(0, copy as u64, buffer as u64, 20);
        write(b"dup: after closing the original, the copy read ");
        write_number(second);
        write(b" bytes: ");
        write(core::slice::from_raw_parts(buffer, second.max(0) as usize));
        write(b"\ndup: ok\n");
        syscall3(60, 0, 0, 0);
    }
    loop {}
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
