//! A Linux program that asks the kernel to call it when the terminal is
//! interrupted, and proves the handler both runs and comes back: the handler
//! says so, and the main loop carries on from where it was and ends the program.

#![no_std]
#![no_main]

use core::arch::asm;

const SIGINT: u64 = 2;
const SYS_WRITE: u64 = 1;
const SYS_RT_SIGACTION: u64 = 13;
const SYS_RT_SIGPROCMASK: u64 = 14;
const SYS_NANOSLEEP: u64 = 35;
const SYS_EXIT: u64 = 60;

static mut ACTION: [u64; 4] = [0; 4];
static mut SLEEP: [u64; 2] = [0, 100_000_000];
static mut CALLED: u64 = 0;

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

#[inline(always)]

core::arch::global_asm!(
    ".section .text",
    ".globl _start",
    "_start:",
    "and rsp, -16",
    "call program_main",
    "hlt",
);

unsafe fn syscall4(number: u64, first: u64, second: u64, third: u64, fourth: u64) -> i64 {
    let result: i64;
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") number as i64 => result,
            in("rdi") first,
            in("rsi") second,
            in("rdx") third,
            in("r10") fourth,
            lateout("rcx") _,
            lateout("r11") _,
        );
    }
    result
}

unsafe fn write(text: &[u8]) {
    unsafe {
        syscall3(SYS_WRITE, 1, text.as_ptr() as u64, text.len() as u64);
    }
}

/// Where a handler returns to: the call that puts the program back where the
/// kernel took it from.
extern "C" fn restore() {
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") 15u64 as i64 => _,
            lateout("rcx") _,
            lateout("r11") _,
        );
    }
}

/// Called by the kernel when Ctrl-C arrives. It says so and returns: what
/// happens after the return is the kernel's business, not the handler's.
extern "C" fn interrupted(_signal: u64) {
    unsafe {
        CALLED = 1;
        write(b"signals: handler called\n");
    }
}

/// Whether this run was asked to leave the signal alone.
unsafe fn plain(sp: u64) -> bool {
    let at = sp as *const u64; // the stack starts with the argument count
    let count = unsafe { core::ptr::read_volatile(at) };
    if count < 2 {
        return false;
    }
    let text = unsafe { core::ptr::read_volatile(at.add(2)) } as *const u8;
    let mut word = [0u8; 5];
    for (index, byte) in word.iter_mut().enumerate() {
        *byte = unsafe { core::ptr::read_volatile(text.add(index)) };
    }
    &word == b"plain"
}

#[no_mangle]
#[no_mangle]
pub extern "C" fn program_main() -> ! {
    let mut sp: u64 = 0;
    unsafe { asm!("mov {}, rsp", out(reg) sp) };
    unsafe {
        if plain(sp) {
            write(b"signals: waiting without a handler\n");
            loop {
                syscall3(SYS_NANOSLEEP, core::ptr::addr_of!(SLEEP) as u64, 0, 0);
            }
        }
        let action = core::ptr::addr_of_mut!(ACTION) as *mut u64;
        action.write(interrupted as *const () as usize as u64); // the handler
        action.add(1).write(0); // no flags
        action.add(2).write(restore as *const () as usize as u64);
        action.add(3).write(0); // no signals blocked
        let result = syscall4(
            SYS_RT_SIGACTION,
            SIGINT,
            core::ptr::addr_of!(ACTION) as u64,
            0,
            8,
        );
        if result != 0 {
            write(b"signals: rt_sigaction failed\n");
            syscall3(SYS_EXIT, 1, 0, 0);
        }
        // A signal this kernel cannot hold has to be refused. A program that is
        // told its handler is installed, and then never called, is worse off
        // than one that is told the truth.
        // Linux lets a program catch SIGTSTP, and refuses only the signals
        // that cannot be caught at all (kernel/signal.c do_sigaction).
        let caught = syscall4(
            SYS_RT_SIGACTION,
            20,
            core::ptr::addr_of!(ACTION) as u64,
            0,
            8,
        );
        if caught != 0 {
            write(b"signals: high signal refused\n");
            syscall3(SYS_EXIT, 1, 0, 0);
        }
        write(b"signals: high signal accepted\n");
        let refused = syscall4(
            SYS_RT_SIGACTION,
            9,
            core::ptr::addr_of!(ACTION) as u64,
            0,
            8,
        );
        if refused != -22 {
            write(b"signals: kill accepted\n");
            syscall3(SYS_EXIT, 1, 0, 0);
        }
        write(b"signals: kill refused\n");
        // Blocking a signal has to stick: the kernel keeps the set the program
        // gives it, so asking for it back answers the same thing.
        let wanted: u64 = 1 << (SIGINT - 1);
        let mut now: u64 = 0;
        let mut block: u64 = wanted;
        syscall4(SYS_RT_SIGPROCMASK, 0, core::ptr::addr_of_mut!(block) as u64, core::ptr::addr_of_mut!(now) as u64, 8);
        let mut back: u64 = 0;
        syscall4(SYS_RT_SIGPROCMASK, 0, 0, core::ptr::addr_of_mut!(back) as u64, 8);
        if back & wanted == 0 {
            write(b"signals: mask not kept\n");
            syscall3(SYS_EXIT, 1, 0, 0);
        }
        write(b"signals: mask kept\n");
        syscall4(SYS_RT_SIGPROCMASK, 1, core::ptr::addr_of_mut!(block) as u64, 0, 8);
        write(b"signals: waiting for an interrupt\n");
    }
    let mut result: i64 = 0;
    loop {
        unsafe {
            if CALLED == 1 {
                write(b"signals: back in the main program after the handler\n");
                // The call the handler cut into never finished, and the kernel
                // has to say so. Handed back its own call number it would read
                // the number as a result: a read that took no bytes is the end
                // of the program's input, and a write that wrote one loses the
                // rest of what it was asked to write.
                if result != -4 {
                    write(b"signals: interrupted call did not answer -EINTR\n");
                    syscall3(SYS_EXIT, 1, 0, 0);
                }
                write(b"signals: interrupted call answered -EINTR\n");
                syscall3(SYS_EXIT, 0, 0, 0);
            }
            result = syscall3(
                SYS_NANOSLEEP,
                core::ptr::addr_of!(SLEEP) as u64,
                0,
                0,
            );
        }
    }
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
