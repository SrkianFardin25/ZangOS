//! A Linux program that forks: the child ends with a status, the parent waits
//! for it and reads that status back.

#![no_std]
#![no_main]

use core::arch::asm;

static mut STATUS: u32 = 0;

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

fn print(text: &[u8]) {
    unsafe {
        syscall3(1, 1, text.as_ptr() as u64, text.len() as u64);
    }
}

// The kernel starts a program with the stack pointer on a 16-byte boundary, as
// the ABI says: argc sits there. Rust expects to be called instead, so this
// entry lines the stack up and calls the real start.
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
    print(b"fork: forking\n");
    let pid = unsafe { syscall3(57, 0, 0, 0) };
    if pid == 0 {
        print(b"child: running\n");
        unsafe { syscall3(60, 7, 0, 0) };
        loop {}
    }
    if pid < 0 {
        print(b"fork: failed\n");
        unsafe { syscall3(60, 1, 0, 0) };
        loop {}
    }
    let status_at = core::ptr::addr_of_mut!(STATUS) as u64;
    let waited = unsafe { syscall3(61, pid as u64, status_at, 0) };
    let status = unsafe { core::ptr::read_volatile(core::ptr::addr_of!(STATUS)) };
    if waited == pid && status >> 8 == 7 {
        print(b"parent: child exited with 7\n");
    } else {
        print(b"parent: wait failed\n");
        unsafe { syscall3(60, 1, 0, 0) };
    }
    // A program that runs off the end of its own memory ends, and the machine
    // does not: the parent waiting for it is told how it ended.
    let past = unsafe { syscall3(57, 0, 0, 0) };
    if past == 0 {
        // One byte past the end of the window a program lives in.
        unsafe { core::ptr::read_volatile(0xc0_0000 as *const u8) };
        print(b"child: read past the end and lived\n");
        unsafe { syscall3(60, 0, 0, 0) };
        loop {}
    }
    let waited = unsafe { syscall3(61, past as u64, status_at, 0) };
    let status = unsafe { core::ptr::read_volatile(core::ptr::addr_of!(STATUS)) };
    if waited == past && status >> 8 == 139 {
        print(b"parent: child killed with 139\n");
        unsafe { syscall3(60, 0, 0, 0) };
    }
    print(b"parent: the fault did not end the child\n");
    unsafe { syscall3(60, 1, 0, 0) };
    loop {}
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
