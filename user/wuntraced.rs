//! A parent that waits for a child the way `wait4` waits when nobody asked to
//! hear about stops. The child is put in the foreground group, a person types
//! the stop character at it, and the parent must not hear about it: a stop is
//! news only to a parent that asked for it with WUNTRACED
//! (linux-7.3.10/kernel/exit.c, `wait_consider_task`: `WEXITED` and
//! `WUNTRACED`/`WCONTINUED` decide which child states are reported).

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
static mut GROUP: i32 = 0;
static mut SLEEP: [u8; 16] = [0; 16];

const TIOCSPGRP: u64 = 0x5410;
const SIGCONT: u64 = 18;

fn print(text: &[u8]) {
    unsafe {
        syscall3(1, 1, text.as_ptr() as u64, text.len() as u64);
    }
}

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
            // The child leads a group of its own, so the stop character typed
            // at the terminal is for it and not for the parent that waits.
            syscall2(109, 0, 0);
            print(b"wuntraced: child running\n");
            spin(120_000_000);
            print(b"wuntraced: child done\n");
            syscall1(60, 0);
        }
        // Both sides set the group, so neither has to win a race for it.
        syscall2(109, child as u64, child as u64);
        let group = core::ptr::addr_of_mut!(GROUP) as *mut i32;
        *group = child as i32;
        syscall3(16, 0, TIOCSPGRP, group as u64);

        // Something has to let the child go again once the person has stopped
        // it, and the parent is about to be waiting.
        let helper = syscall1(57, 0);
        if helper == 0 {
            let sleep = core::ptr::addr_of_mut!(SLEEP) as *mut u8;
            // The continue is sent again and again for two seconds, not once:
            // the stop happens when the person types it, and a single continue
            // that arrives before the stop is a continue for a process that has
            // not stopped yet, which does nothing and leaves the child stopped
            // for ever. Repeating it makes the order of the two irrelevant.
            for _ in 0..20 {
                *(sleep as *mut [u8; 8]) = 0u64.to_le_bytes();
                *(sleep.add(8) as *mut [u8; 8]) = 100_000_000u64.to_le_bytes();
                syscall2(35, sleep as u64, 0);
                syscall2(62, child as u64, SIGCONT);
            }
            syscall1(60, 0);
        }

        print(b"wuntraced: waiting\n");
        let status = core::ptr::addr_of_mut!(STATUS) as *mut i32;
        syscall3(61, child as u64, status as u64, 0);
        let stopped = (*status & 0xff) == 0x7f;
        if stopped {
            print(b"wuntraced: wait4 reported a stop\n");
        } else {
            print(b"wuntraced: wait4 waited for the exit\n");
        }
        // The terminal goes back to this program's own group, or the shell that
        // started it would be in the background afterwards.
        let mine = syscall1(121, 0) as i32;
        let group = core::ptr::addr_of_mut!(GROUP) as *mut i32;
        *group = mine;
        syscall3(16, 0, TIOCSPGRP, group as u64);
        print(b"wuntraced: done\n");
        syscall1(60, 0);
    }
    loop {}
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
