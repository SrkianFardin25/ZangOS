//! A Linux program that writes three vectors in one call and checks that all
//! three arrive, that the answer is their total, and that a vector which is not
//! the program's own memory is refused with EFAULT.
//!
//! Linux imports the vectors first and answers EFAULT for the whole call when
//! one of them is not the program's memory (fs/read_write.c:1046,
//! `import_iovec`), then writes every vector and returns the total
//! (`do_loop_readv_writev`, fs/read_write.c:846).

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

const EFAULT: i64 = -14;
/// Memory outside the program's window: the kernel's own.
const OUTSIDE: u64 = 0x600_0000;

/// One `struct iovec`: a base address and a length.
#[repr(C)]
struct Vector {
    base: u64,
    length: u64,
}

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
        print(b"writev: ");
        print(name);
        print(b"=");
        print_number(answer);
        print(b"\n");
    }
}

// A function entered by `call` expects the stack 8 bytes past a 16-byte
// boundary; the kernel and Linux both enter a program 16-byte aligned.
core::arch::global_asm!(
    ".global _start",
    "_start:",
    "and rsp, -16",
    "call writev_main",
);

#[no_mangle]
pub extern "C" fn writev_main() -> ! {
    let mut good = true;
    let a = b"A";
    let b = b"B";
    let c = b"C";
    let vectors = [
        Vector {
            base: a.as_ptr() as u64,
            length: 1,
        },
        Vector {
            base: b.as_ptr() as u64,
            length: 1,
        },
        Vector {
            base: c.as_ptr() as u64,
            length: 1,
        },
    ];
    unsafe {
        let answer = syscall3(20, 1, vectors.as_ptr() as u64, 3);
        show(b"three", answer);
        if answer != 3 {
            good = false;
        }

        // One vector outside the window: the whole call is refused, the way
        // Linux refuses it before writing anything.
        let bad = [
            Vector {
                base: a.as_ptr() as u64,
                length: 1,
            },
            Vector {
                base: OUTSIDE,
                length: 8,
            },
        ];
        let refused = syscall3(20, 1, bad.as_ptr() as u64, 2);
        show(b"outside", refused);
        if refused != EFAULT {
            good = false;
        }

        if good {
            print(b"writev: ok\n");
        } else {
            print(b"writev: wrong answer\n");
        }
        print(b"writev: done\n");
    }
    unsafe { syscall1(60, 0) };
    loop {}
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
