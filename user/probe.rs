//! A Linux program that exercises the system calls ZangOS offers: open, read,
//! write, brk and getpid. Built for Linux, with no libc.

#![no_std]
#![no_main]

use core::arch::asm;

static mut BUFFER: [u8; 256] = [0; 256];
static mut NUMBER: [u8; 24] = [0; 24];
static mut STAT: [u8; 144] = [0; 144];
/// A structure with sentinels after it: what a call fills in must stop where
/// the structure stops.
static mut GUARDED: [u8; 160] = [0; 160];
static mut UTS_GUARDED: [u8; 406] = [0; 406];
static mut DIRECTORY: [u8; 64] = [0; 64];
static mut UTS: [u8; 390] = [0; 390];

const PATH: &[u8] = b"/motd.txt\0";
const ROOT: &[u8] = b"/\0";

#[inline(always)]
unsafe fn syscall6(number: u64, args: [u64; 6]) -> i64 {
    let result: i64;
    unsafe {
        asm!(
            "syscall",
            inlateout("rax") number as i64 => result,
            in("rdi") args[0],
            in("rsi") args[1],
            in("rdx") args[2],
            in("r10") args[3],
            in("r8") args[4],
            in("r9") args[5],
            lateout("rcx") _,
            lateout("r11") _,
        );
    }
    result
}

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

/// Writes a small decimal number, so the program can report what it got.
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
        let slice = core::slice::from_raw_parts(buffer, digits);
        write(slice);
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
    unsafe {
        let fd = syscall3(2, PATH.as_ptr() as u64, 0, PATH.len() as u64);
        if fd < 0 {
            write(b"probe: open failed\n");
            syscall3(60, 1, 0, 0);
        }
        write(b"probe: opened /motd.txt\n");

        let buffer = core::ptr::addr_of_mut!(BUFFER) as *mut u8;
        let read = syscall3(0, fd as u64, buffer as u64, 256);
        if read <= 0 {
            write(b"probe: read failed\n");
            syscall3(60, 1, 0, 0);
        }
        write(b"probe: read ");
        write_number(read as u64);
        write(b" bytes\n");
        write(core::slice::from_raw_parts(buffer, read as usize));

        let stat = core::ptr::addr_of_mut!(STAT) as *mut u8;
        let result = syscall3(5, fd as u64, stat as u64, 0);
        let size = u64::from_le_bytes(*(stat.add(48) as *const [u8; 8]));
        let mode = u64::from_le_bytes(*(stat.add(24) as *const [u8; 8]));
        write(b"probe: fstat ");
        write_number(result as u64);
        write(b" size ");
        write_number(size);
        write(b" mode ");
        write_number(mode);
        write(b"\n");

        // Memory the program does not share with a file: the flags say so, and
        // a call that does not say so is asking for a file's contents.
        // Who this program is: the machine has one user, and it is not root.
        let uid = syscall3(102, 0, 0, 0);
        write(b"probe: uid ");
        write_number(uid as u64);
        write(b"\n");

        let mapped = syscall6(9, [0, 8192, 3, 0x22, u64::MAX, 0]);
        write(b"probe: mmap ");
        write_number(mapped as u64);
        write(b"\n");

        // The pool has a margin at the end of the window, so a program that
        // touches the page after the last one it was given touches its own
        // window and not the kernel's memory past it. Fill the pool, then read
        // the page after it.
        let mut last = 0u64;
        loop {
            let page = syscall6(9, [0, 4096, 3, 0x22, u64::MAX, 0]);
            if page < 0 {
                break;
            }
            last = page as u64;
        }
        write(b"probe: last mmap page ");
        write_number(last);
        write(b"\n");
        let past = core::ptr::read_volatile((last + 4096) as *const u8);
        write(b"probe: read after the pool ");
        write_number(past as u64);
        write(b"\n");

        syscall3(3, fd as u64, 0, 0);

        let heap = syscall3(12, 0, 0, 0);
        write(b"probe: heap at ");
        write_number(heap as u64);
        write(b"\n");

        let moved = syscall3(12, (heap + 4096) as u64, 0, 0);
        write(b"probe: heap now at ");
        write_number(moved as u64);
        write(b"\n");

        let uts = core::ptr::addr_of_mut!(UTS) as *mut u8;
        let result = syscall3(63, uts as u64, 0, 0);
        let uts = core::slice::from_raw_parts(uts, 390);
        write(b"probe: uname ");
        write_number(result as u64);
        write(b" ");
        let mut length = 0;
        while length < 65 && uts[length] != 0 {
            length += 1;
        }
        write(&uts[..length]);
        write(b"\n");

        // A call that fills a program's structure must write inside it and
        // not one byte further: the bytes after the structure belong to the
        // program, and a call that writes past them corrupts what is next.
        let guarded = core::ptr::addr_of_mut!(GUARDED) as *mut u8;
        for index in 144..160 {
            core::ptr::write_volatile(guarded.add(index), 0xa5);
        }
        syscall3(5, fd as u64, guarded as u64, 0);
        let mut past = 0;
        for index in 144..160 {
            if core::ptr::read_volatile(guarded.add(index)) != 0xa5 {
                past += 1;
            }
        }
        write(b"probe: fstat past the structure ");
        write_number(past);
        write(b"\n");

        let uts = core::ptr::addr_of_mut!(UTS_GUARDED) as *mut u8;
        for index in 390..406 {
            core::ptr::write_volatile(uts.add(index), 0xa5);
        }
        syscall3(63, uts as u64, 0, 0);
        let mut past = 0;
        for index in 390..406 {
            if core::ptr::read_volatile(uts.add(index)) != 0xa5 {
                past += 1;
            }
        }
        write(b"probe: uname past the structure ");
        write_number(past);
        write(b"\n");

        // A directory listing fills as much of the buffer as the count allows
        // and not a byte more, however many entries the directory has.
        let directory = core::ptr::addr_of_mut!(DIRECTORY) as *mut u8;
        let opened = syscall3(2, ROOT.as_ptr() as u64, 0, 0);
        if opened >= 0 {
            for index in 32..64 {
                core::ptr::write_volatile(directory.add(index), 0xa5);
            }
            syscall3(217, opened as u64, directory as u64, 32);
            let mut past = 0;
            for index in 32..64 {
                if core::ptr::read_volatile(directory.add(index)) != 0xa5 {
                    past += 1;
                }
            }
            write(b"probe: getdents past the buffer ");
            write_number(past);
            write(b"\n");
            syscall3(3, opened as u64, 0, 0);
        }

        let tid = syscall3(186, 0, 0, 0);
        write(b"probe: tid ");
        write_number(tid as u64);
        write(b"\n");

        let pid = syscall3(39, 0, 0, 0);
        write(b"probe: pid ");
        write_number(pid as u64);
        write(b"\n");

        write(b"probe: ok\n");
        syscall3(60, 0, 0, 0);
    }
    loop {}
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
