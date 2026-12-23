//! A Linux program that changes what a file says about itself: its mode and its
//! owner. It asks for the same thing a person asks for at a shell (`chmod 000
//! file`, `chown other file`) and checks that the kernel then answers for the
//! file the way the mode says, instead of letting every program read everything.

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

static mut STAT: [u8; 144] = [0; 144];
static mut BUFFER: [u8; 64] = [0; 64];
static mut NUMBER: [u8; 20] = [0; 20];

const PATH: &[u8] = b"/perm.txt\0";
const SECRET: &[u8] = b"a secret\n";

const O_WRONLY: u64 = 1;
const O_CREAT: u64 = 0o100;
const O_TRUNC: u64 = 0o1000;
const R_OK: u64 = 4;

unsafe fn write(text: &[u8]) {
    unsafe {
        syscall3(1, 1, text.as_ptr() as u64, text.len() as u64);
    }
}

/// Writes a mode the way a person reads one, in octal with the leading zero, so
/// a line in the log says `0644` and not `420`.
unsafe fn write_mode(mode: u64) {
    unsafe {
        let digits = mode & 0o7777;
        let mut text = [b'0'; 4];
        for place in 0..3 {
            let shift = 3 * (2 - place);
            text[1 + place] = b'0' + ((digits >> shift) & 7) as u8;
        }
        write(&text);
    }
}

/// Writes a small decimal number, a digit at a time, out of a buffer of its
/// own: a number built in a local array has the program's stack in it, and the
/// stack is not aligned the way the code that clears an array expects.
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
        write(core::slice::from_raw_parts(buffer, digits));
    }
}

/// The mode of the file at PATH, as the kernel reports it.
unsafe fn mode_of() -> Option<u64> {
    unsafe {
        let stat = core::ptr::addr_of_mut!(STAT) as *mut u8;
        if syscall2(4, PATH.as_ptr() as u64, stat as u64) != 0 {
            return None;
        }
        Some(u64::from_le_bytes(*(stat.add(24) as *const [u8; 8])) & 0o7777)
    }
}

unsafe fn owner_of() -> u64 {
    unsafe {
        let stat = core::ptr::addr_of_mut!(STAT) as *mut u8;
        // st_uid is four bytes at 28; the four after it are st_gid.
        u32::from_le_bytes(*(stat.add(28) as *const [u8; 4])) as u64
    }
}

#[no_mangle]
#[no_mangle]
pub extern "C" fn program_main() -> ! {
    unsafe {
        // A file this program makes belongs to the identity it runs as, with the
        // mode a new file gets.
        let fd = syscall3(
            2,
            PATH.as_ptr() as u64,
            O_CREAT | O_WRONLY | O_TRUNC,
            0o600,
        );
        if fd < 0 {
            write(b"chmod: cannot create /perm.txt\n");
            syscall1(60, 1);
        }
        syscall3(1, fd as u64, SECRET.as_ptr() as u64, SECRET.len() as u64);
        syscall1(3, fd as u64);

        write(b"chmod: mode ");
        write_mode(mode_of().unwrap_or(0));
        write(b"\n");
        write(b"chmod: owner ");
        write_number(owner_of());
        write(b"\n");

        // The mode a shell sets to keep everyone out.
        if syscall2(90, PATH.as_ptr() as u64, 0) != 0 {
            write(b"chmod: chmod failed\n");
            syscall1(60, 1);
        }
        write(b"chmod: mode ");
        write_mode(mode_of().unwrap_or(1));
        write(b"\n");

        // Opening it now has to be refused: the mode says nobody may read it.
        let refused = syscall3(2, PATH.as_ptr() as u64, 0, 0);
        if refused == -13 {
            write(b"chmod: open denied\n");
        } else {
            write(b"chmod: open was allowed\n");
            if refused >= 0 {
                syscall1(3, refused as u64);
            }
        }
        // And so does asking whether it may be read.
        if syscall2(21, PATH.as_ptr() as u64, R_OK) == -13 {
            write(b"chmod: read denied\n");
        } else {
            write(b"chmod: read was allowed\n");
        }

        // A descriptor the program already has, given a new mode.
        if syscall2(90, PATH.as_ptr() as u64, 0o644) != 0 {
            write(b"chmod: chmod back failed\n");
            syscall1(60, 1);
        }
        let again = syscall3(2, PATH.as_ptr() as u64, 0, 0);
        if again < 0 {
            write(b"chmod: cannot reopen /perm.txt\n");
            syscall1(60, 1);
        }
        if syscall2(91, again as u64, 0o600) != 0 {
            write(b"chmod: fchmod failed\n");
        }
        write(b"chmod: mode ");
        write_mode(mode_of().unwrap_or(1));
        write(b"\n");

        let buffer = core::ptr::addr_of_mut!(BUFFER) as *mut u8;
        let read = syscall3(0, again as u64, buffer as u64, 64);
        if read > 0 {
            write(b"chmod: read ");
            write(core::slice::from_raw_parts(buffer, read as usize));
        } else {
            write(b"chmod: read failed\n");
        }
        syscall1(3, again as u64);

        // A file only changes hands as root, and this program is not root.
        if syscall2(92, PATH.as_ptr() as u64, 1001) == -1 {
            write(b"chmod: chown denied\n");
        } else {
            write(b"chmod: chown was allowed\n");
        }
        // Nor may it make itself root.
        if syscall1(105, 0) == -1 {
            write(b"chmod: setuid denied\n");
        } else {
            write(b"chmod: setuid was allowed\n");
        }
        write(b"chmod: uid ");
        write_number(syscall1(102, 0) as u64);
        write(b"\n");
        write(b"chmod: done\n");
        syscall1(60, 0);
    }
    loop {}
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    loop {}
}
