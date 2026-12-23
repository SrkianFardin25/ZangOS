//! Two processes with different priorities, and what that does to how much of
//! the machine each of them gets. Both work for the same stretch of the clock
//! and count what they got through: with an even share the two counts are close,
//! and with a priority the ordinary one is far ahead. The parent gives one child
//! the least priority a process can have, then tries to raise its own, which it
//! may not do without being root.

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

static mut NUMBER: [u8; 20] = [0; 20];
static mut TIMESPEC: [u8; 16] = [0; 16];

/// How much work one round stands for, and how long both children work. In a
/// fixed window the share of the machine a process gets is how many rounds it
/// manages, which is a number two processes can compare.
const SPIN: u64 = 100_000;
const WINDOW_MS: u64 = 400;
/// How long both children wait before they start, so that both of them are
/// running when the window opens. Without it the first child can spend the
/// whole window alone, before the second one exists, and two children that got
/// very different shares look the same.
const SETTLE_MS: u64 = 50;
/// What one step of an exit status is worth, in rounds. A status is eight bits
/// wide, so the count has to be divided before it can be carried in one.
const SCALE: u64 = 8;

fn print(text: &[u8]) {
    unsafe {
        syscall3(1, 1, text.as_ptr() as u64, text.len() as u64);
    }
}

unsafe fn print_number(mut value: i64) {
    unsafe {
        let buffer = core::ptr::addr_of_mut!(NUMBER) as *mut u8;
        let mut digits = 0;
        let negative = value < 0;
        if negative {
            value = -value;
        }
        if value == 0 {
            *buffer = b'0';
            digits = 1;
        }
        while value > 0 {
            *buffer.add(digits) = b'0' + (value % 10) as u8;
            value /= 10;
            digits += 1;
        }
        if negative {
            *buffer.add(digits) = b'-';
            digits += 1;
        }
        for index in 0..digits / 2 {
            core::ptr::swap(buffer.add(index), buffer.add(digits - 1 - index));
        }
        print(core::slice::from_raw_parts(buffer, digits));
    }
}

/// The monotonic clock, in milliseconds.
unsafe fn now_ms() -> u64 {
    unsafe {
        let buffer = core::ptr::addr_of_mut!(TIMESPEC) as *mut u8;
        if syscall2(228, 1, buffer as u64) != 0 {
            return 0;
        }
        let seconds = u64::from_le_bytes(*(buffer as *const [u8; 8]));
        let nanos = u64::from_le_bytes(*(buffer.add(8) as *const [u8; 8]));
        seconds * 1000 + nanos / 1_000_000
    }
}

/// Sleeps for a stretch of milliseconds through the Linux call: the request is a
/// `struct timespec`, seconds and nanoseconds.
fn sleep_ms(milliseconds: u64) {
    let request = [0u64, milliseconds * 1_000_000];
    unsafe {
        syscall3(35, request.as_ptr() as u64, 0, 0);
    }
}

fn spin(rounds: u64) {
    let mut count = 0u64;
    while count < rounds {
        unsafe { core::arch::asm!("", options(nomem, nostack, preserves_flags)) };
        count += 1;
    }
}

/// Works for the window and says how many rounds it got through.
fn work() -> u64 {
    let start = unsafe { now_ms() };
    let mut rounds = 0u64;
    while unsafe { now_ms() } - start < WINDOW_MS {
        spin(SPIN);
        rounds += 1;
    }
    rounds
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
        // The child that is owed the least of the machine.
        let low = syscall1(57, 0);
        if low == 0 {
            let nice = syscall1(34, 19);
            sleep_ms(SETTLE_MS);
            print(b"priority: low nice ");
            print_number(nice);
            print(b"\n");
            let rounds = work();
            print(b"priority: low rounds ");
            print_number(rounds as i64);
            print(b"\n");
            // The count comes back to the parent in the exit status, which is
            // how two processes that do not share memory compare a number. An
            // exit status carries eight bits, so the count is divided by eight:
            // a thousand rounds would otherwise come back as zero and two
            // processes that got very different shares would look the same.
            syscall1(60, (rounds / SCALE).min(255));
        }

        // The child that keeps the ordinary priority.
        let high = syscall1(57, 0);
        if high == 0 {
            sleep_ms(SETTLE_MS);
            let rounds = work();
            print(b"priority: high rounds ");
            print_number(rounds as i64);
            print(b"\n");
            syscall1(60, (rounds / SCALE).min(255));
        }

        // What the caller's own priority is, in the value the call reports.
        print(b"priority: getpriority ");
        print_number(syscall2(140, 0, 0));
        print(b"\n");
        // Raising a priority is root's to do, and this program is not root.
        if syscall1(34, (-10i64) as u64) == -1 {
            print(b"priority: raise denied\n");
        } else {
            print(b"priority: raise allowed\n");
        }

        let mut low_status = 0i32;
        let mut high_status = 0i32;
        syscall3(61, low as u64, &mut low_status as *mut i32 as u64, 0);
        syscall3(61, high as u64, &mut high_status as *mut i32 as u64, 0);
        // The number a child exited with is in the top byte of its status, in
        // units of SCALE rounds.
        let low_rounds = (low_status >> 8) as u64 * SCALE;
        let high_rounds = (high_status >> 8) as u64 * SCALE;
        if high_rounds > low_rounds * 4 {
            print(b"priority: high got more of the machine\n");
        } else {
            print(b"priority: shares were even\n");
        }
        print(b"priority: done\n");
        syscall1(60, 0);
    }
    loop {}
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
