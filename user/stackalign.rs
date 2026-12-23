//! The stack a program is entered with is Linux's: the pointer sits on a
//! sixteen-byte boundary and the first word at it is the argument count
//! (Linux: `fs/binfmt_elf.c`, `create_elf_tables`). Rust code is compiled to be
//! called, so the entry lines the pointer up and calls the real start - the
//! shape `user/hello.rs` uses. A program that skips that step faults on its
//! first sixteen-byte stack move, which has nothing to do with what the program
//! is doing.

#![no_std]
#![no_main]

use core::arch::asm;

core::arch::global_asm!(
    ".section .text",
    ".globl _start",
    "_start:",
    "mov rdi, rsp",
    "and rsp, -16",
    "call program_main",
    "hlt",
);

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

unsafe fn say(text: *const u8, length: u64) {
    unsafe {
        syscall3(1, 1, text as u64, length);
    }
}

static ALIGNED: &[u8] = b"stackalign: the entry stack is where Linux puts it\n";
static MISALIGNED: &[u8] = b"stackalign: the entry stack is not where Linux puts it\n";
static COUNTED: &[u8] = b"stackalign: the first word is the argument count\n";
static NOT_COUNTED: &[u8] = b"stackalign: the first word is not the argument count\n";
static MOVE_OK: &[u8] = b"stackalign: the sixteen-byte stack move landed\n";
static MOVE_BAD: &[u8] = b"stackalign: the sixteen-byte stack move did not land\n";
static DONE: &[u8] = b"stackalign: done\n";

/// A sixteen-byte store into the stack, the shape a compiler emits for a local
/// of sixteen bytes. It is only allowed to use the aligned form when the stack
/// is where the calling convention says it is, which is what the entry above
/// makes true.
#[inline(never)]
unsafe fn sixteen_byte_move(value: u64) {
    unsafe {
        #[repr(align(16))]
        struct Sixteen([u64; 2]);
        let mut local = Sixteen([value, value ^ 0x1111_1111_1111_1111u64]);
        asm!(
            "movaps xmm0, [{from}]",
            "movaps [{to}], xmm0",
            from = in(reg) local.0.as_ptr(),
            to = in(reg) local.0.as_mut_ptr(),
            out("xmm0") _,
        );
        if local.0[0] == value && local.0[1] == (value ^ 0x1111_1111_1111_1111u64) {
            say(MOVE_OK.as_ptr(), MOVE_OK.len() as u64);
        } else {
            say(MOVE_BAD.as_ptr(), MOVE_BAD.len() as u64);
        }
    }
}

#[no_mangle]
pub extern "C" fn program_main(entry_stack: u64) -> ! {
    unsafe {
        if entry_stack % 16 == 0 {
            say(ALIGNED.as_ptr(), ALIGNED.len() as u64);
        } else {
            say(MISALIGNED.as_ptr(), MISALIGNED.len() as u64);
        }
        let argc = core::ptr::read_volatile(entry_stack as *const u64);
        if argc >= 1 && argc <= 8 {
            say(COUNTED.as_ptr(), COUNTED.len() as u64);
        } else {
            say(NOT_COUNTED.as_ptr(), NOT_COUNTED.len() as u64);
        }
        sixteen_byte_move(entry_stack ^ 0x5555_5555_5555_5555u64);
        say(DONE.as_ptr(), DONE.len() as u64);
        syscall3(60, 0, 0, 0);
    }
    loop {}
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
