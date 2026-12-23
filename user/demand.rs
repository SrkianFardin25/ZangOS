//! A page a program asks for is mapped when the program first touches it, not
//! when it asks: this maps four pages, touches two of them, and the kernel
//! counts the pages it had to map because a program touched them.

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

#[inline(always)]
unsafe fn syscall6(
    number: u64,
    first: u64,
    second: u64,
    third: u64,
    fourth: u64,
    fifth: u64,
    sixth: u64,
) -> i64 {
    let result: i64;
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") number as i64 => result,
            in("rdi") first,
            in("rsi") second,
            in("rdx") third,
            in("r10") fourth,
            in("r8") fifth,
            in("r9") sixth,
            lateout("rcx") _,
            lateout("r11") _,
        );
    }
    result
}

unsafe fn say(text: *const u8, length: u64) {
    unsafe {
        syscall3(1, 1, text as u64, length);
    }
}

static FRESH_ZERO: &[u8] = b"demand: fresh page reads zero\n";
static FRESH_DIRTY: &[u8] = b"demand: fresh page was not zero\n";
static WROTE: &[u8] = b"demand: write came back\n";
static LOST: &[u8] = b"demand: write was lost\n";
static SECOND_ZERO: &[u8] = b"demand: second page reads zero\n";
static SECOND_DIRTY: &[u8] = b"demand: second page was not zero\n";
static NO_ROOM: &[u8] = b"demand: mmap failed\n";
static DONE: &[u8] = b"demand: done\n";

const PAGE: u64 = 4096;
const VALUE: u64 = 0x1122_3344_5566_7788;
const OTHER: u64 = 0x99AA_BBCC_DDEE_FF00;

#[no_mangle]
#[no_mangle]
pub extern "C" fn program_main() -> ! {
    unsafe {
        // Four pages, read and write, private and anonymous: the kernel hands
        // back where they start and maps none of them.
        let base = syscall6(9, 0, 4 * PAGE, 3, 0x22, u64::MAX, 0);
        if base < 0 {
            say(NO_ROOM.as_ptr(), NO_ROOM.len() as u64);
            syscall1(60, 1);
        }
        let first = base as *mut u64;
        let second = (base as u64 + 2 * PAGE) as *mut u64;
        if core::ptr::read_volatile(first) == 0 {
            say(FRESH_ZERO.as_ptr(), FRESH_ZERO.len() as u64);
        } else {
            say(FRESH_DIRTY.as_ptr(), FRESH_DIRTY.len() as u64);
        }
        core::ptr::write_volatile(first, VALUE);
        if core::ptr::read_volatile(first) == VALUE {
            say(WROTE.as_ptr(), WROTE.len() as u64);
        } else {
            say(LOST.as_ptr(), LOST.len() as u64);
        }
        if core::ptr::read_volatile(second) == 0 {
            say(SECOND_ZERO.as_ptr(), SECOND_ZERO.len() as u64);
        } else {
            say(SECOND_DIRTY.as_ptr(), SECOND_DIRTY.len() as u64);
        }
        core::ptr::write_volatile(second, OTHER);
        if core::ptr::read_volatile(second) == OTHER {
            say(WROTE.as_ptr(), WROTE.len() as u64);
        } else {
            say(LOST.as_ptr(), LOST.len() as u64);
        }
        say(DONE.as_ptr(), DONE.len() as u64);
        syscall1(60, 0);
    }
    loop {}
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
