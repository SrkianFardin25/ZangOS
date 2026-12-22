//! A child stopped by a signal, and what a parent is told about it. `kill` with
//! SIGSTOP stops the child — that signal cannot be caught or ignored — and the
//! parent hears about the stop only when it asked for stops with WUNTRACED.
//! After a continue the child runs on and the parent's wait ends with its exit.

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

static mut STATUS: i32 = 0;

const SIGCONT: u64 = 18;
const SIGSTOP: u64 = 19;
const WNOHANG: u64 = 1;
const WUNTRACED: u64 = 2;

fn print(text: &[u8]) {
    unsafe {
        syscall3(1, 1, text.as_ptr() as u64, text.len() as u64);
    }
}

/// Work in the program's own memory: a process stopped here has no kernel frame
/// to come back to, so the stop and the continue are the only thing being
/// tested.
fn spin(rounds: u64) {
    let mut count = 0u64;
    while count < rounds {
        unsafe { core::arch::asm!("", options(nomem, nostack, preserves_flags)) };
        count += 1;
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
        let child = syscall1(57, 0);
        if child == 0 {
            print(b"stopkill: child running\n");
            spin(400_000_000);
            print(b"stopkill: child done\n");
            syscall1(60, 0);
        }
        // Let the child get into its work before it is stopped.
        spin(20_000_000);
        if syscall2(62, child as u64, SIGSTOP) != 0 {
            print(b"stopkill: kill failed\n");
        }
        spin(5_000_000);

        let status = core::ptr::addr_of_mut!(STATUS) as *mut i32;
        // Asked for stops, so the stop is news.
        let stopped = syscall3(61, child as u64, status as u64, WNOHANG | WUNTRACED);
        if stopped == child {
            print(b"stopkill: the child stopped\n");
        } else {
            print(b"stopkill: the child is still running\n");
        }
        // Not asked for stops, so the stop is not news: the call says there is
        // nothing yet rather than handing back a child that has not ended.
        let quiet = syscall3(61, child as u64, status as u64, WNOHANG);
        if quiet == 0 {
            print(b"stopkill: no stop without WUNTRACED\n");
        } else {
            print(b"stopkill: the stop came without WUNTRACED\n");
        }

        syscall2(62, child as u64, SIGCONT);
        // The child runs on and ends, and this is the news the parent waited
        // for all along.
        let ended = syscall3(61, child as u64, status as u64, 0);
        if ended == child && (*status & 0xff) == 0 {
            print(b"stopkill: the exit came after the continue\n");
        } else {
            print(b"stopkill: the wait did not end with the exit\n");
        }
        print(b"stopkill: done\n");
        syscall1(60, 0);
    }
    loop {}
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
