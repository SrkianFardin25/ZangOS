//! A Linux program that asks the kernel what its standard input is. A program
//! that cannot ask treats its input as something it cannot use, so the answer
//! matters: it should be a character device, which is what a terminal is.

#![no_std]
#![no_main]

use core::arch::asm;

static mut STAT: [u8; 144] = [0; 144];
static mut NUMBER: [u8; 24] = [0; 24];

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

unsafe fn write_number(mut value: u64) {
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
        let stat = core::ptr::addr_of_mut!(STAT) as *mut u8;
        let result = syscall3(5, 0, stat as u64, 0);
        if result != 0 {
            write(b"tty: fstat on the standard input failed\n");
            syscall3(60, 1, 0, 0);
        }
        let mut mode = 0u64;
        for index in 0..4 {
            let byte = core::ptr::read_volatile(stat.add(24 + index));
            mode |= (byte as u64) << (index * 8);
        }
        write(b"tty: the standard input has mode ");
        write_number(mode);
        write(b"\n");
        if mode & 0o170000 == 0o020000 {
            write(b"tty: the standard input is a character device\n");
        } else {
            write(b"tty: the standard input is not a character device\n");
        }
        syscall3(60, 0, 0, 0);
    }
    loop {}
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
