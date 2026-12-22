//! Two processes waiting on the same pipe, and one byte arriving. A write wakes
//! one reader, the one that has been waiting longest, and the other stays asleep
//! until there is a second byte. A wakeup that woke everyone would let both
//! readers take a byte out of one write.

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

static mut PIPE: [u8; 8] = [0; 8];
static mut BYTE: [u8; 4] = [0; 4];
static mut STATUS: i32 = 0;

fn print(text: &[u8]) {
    unsafe {
        syscall3(1, 1, text.as_ptr() as u64, text.len() as u64);
    }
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
        let fds = core::ptr::addr_of_mut!(PIPE) as *mut u8;
        if syscall1(22, fds as u64) != 0 {
            print(b"waitq: no pipe\n");
            syscall1(60, 1);
        }
        let read_end = *(fds as *const i32) as u64;
        let write_end = *((fds as *const i32).add(1)) as u64;

        // Two readers, in this order: A asks first, so A is the oldest waiter.
        let first = syscall1(57, 0);
        if first == 0 {
            let byte = core::ptr::addr_of_mut!(BYTE) as *mut u8;
            if syscall3(0, read_end, byte as u64, 1) == 1 {
                print(b"waitq: A got ");
                print(core::slice::from_raw_parts(byte, 1));
                print(b"\n");
            }
            syscall1(60, 0);
        }
        let second = syscall1(57, 0);
        if second == 0 {
            let byte = core::ptr::addr_of_mut!(BYTE) as *mut u8;
            if syscall3(0, read_end, byte as u64, 1) == 1 {
                print(b"waitq: B got ");
                print(core::slice::from_raw_parts(byte, 1));
                print(b"\n");
            }
            syscall1(60, 0);
        }

        // Both readers are waiting now. One byte, and exactly one of them has
        // to wake for it.
        syscall3(1, write_end, b"1".as_ptr() as u64, 1);
        let mut spin = 0u64;
        while spin < 40_000_000 {
            unsafe { core::arch::asm!("", options(nomem, nostack, preserves_flags)) };
            spin += 1;
        }
        let status = core::ptr::addr_of_mut!(STATUS) as *mut i32;
        let finished = syscall3(61, first as u64, status as u64, 4);
        if finished == first as i64 {
            print(b"waitq: one woke for one byte\n");
        } else {
            print(b"waitq: both woke for one byte\n");
        }

        // The second byte lets the other reader go.
        syscall3(1, write_end, b"2".as_ptr() as u64, 1);
        syscall3(61, second as u64, status as u64, 0);
        syscall1(3, read_end);
        syscall1(3, write_end);
        print(b"waitq: done\n");
        syscall1(60, 0);
    }
    loop {}
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
