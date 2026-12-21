//! A Linux program that makes a file grow past the one sector it starts with,
//! then reads it back and checks every byte of it.

#![no_std]
#![no_main]

use core::arch::asm;

const PATH: &[u8] = b"/grown.txt\0";
const CHUNK: usize = 1000;
const CHUNKS: usize = 5;
const O_CREAT: u64 = 0x40;
const O_TRUNC: u64 = 0x200;
const O_WRONLY: u64 = 1;
const O_RDONLY: u64 = 0;

static mut BUFFER: [u8; CHUNK] = [0; CHUNK];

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

fn print_number(label: &[u8], value: i64) {
    print(label);
    if value < 0 {
        print(b"-");
    }
    let mut digits = [0u8; 20];
    let mut at = 20;
    let mut left = if value < 0 { -value } else { value } as u64;
    loop {
        at -= 1;
        digits[at] = b'0' + (left % 10) as u8;
        left /= 10;
        if left == 0 {
            break;
        }
    }
    print(&digits[at..]);
    print(b"\n");
}

/// The byte a position in the file holds, so a byte that moved or went missing
/// is caught wherever it happened.
fn expected(position: usize) -> u8 {
    (position % 251) as u8
}

core::arch::global_asm!(
    ".section .text",
    ".globl _start",
    "_start:",
    "and rsp, -16",
    "call program_main",
    "hlt",
);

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

/// What a mapping asks for. Anonymous memory is something this kernel can give;
/// a mapping of a file's contents is not, and it has to say so instead of
/// handing back memory with nothing in it.
unsafe fn check_mappings() {
    const PROT_READ_WRITE: u64 = 3;
    const MAP_PRIVATE_ANONYMOUS: u64 = 0x02 | 0x20;
    let anonymous = unsafe { syscall6(9, [0, 4096, PROT_READ_WRITE, MAP_PRIVATE_ANONYMOUS, u64::MAX, 0]) };
    if anonymous <= 0 {
        print(b"grow: anonymous mapping failed\n");
        unsafe { syscall3(60, 1, 0, 0) };
        loop {}
    }
    print(b"grow: anonymous mapping ok\n");
    // A file mapping: flags has no MAP_ANONYMOUS, and the descriptor is a real
    // one. Answering with memory would be a lie about a file's contents.
    let file = unsafe { syscall6(9, [0, 4096, PROT_READ_WRITE, 0x02, 3, 0]) };
    if file != -38 {
        print_number(b"grow: file mapping answered ", file);
        print(b"\n");
        unsafe { syscall3(60, 1, 0, 0) };
        loop {}
    }
    print(b"grow: file mapping refused\n");
}

#[no_mangle]
pub extern "C" fn program_main() -> ! {
    unsafe { check_mappings() };
    let fd = unsafe {
        syscall3(
            2,
            PATH.as_ptr() as u64,
            O_WRONLY | O_CREAT | O_TRUNC,
            PATH.len() as u64,
        )
    };
    if fd < 0 {
        print(b"grow: open for writing failed\n");
        unsafe { syscall3(60, 1, 0, 0) };
        loop {}
    }
    let buffer = unsafe { &mut *core::ptr::addr_of_mut!(BUFFER) };
    let mut written = 0i64;
    for chunk in 0..CHUNKS {
        for at in 0..CHUNK {
            buffer[at] = expected(chunk * CHUNK + at);
        }
        let count = unsafe { syscall3(1, fd as u64, buffer.as_ptr() as u64, CHUNK as u64) };
        if count < 0 {
            print_number(b"grow: write failed ", count);
            break;
        }
        written += count;
    }
    print_number(b"grow: wrote ", written);
    unsafe { syscall3(3, fd as u64, 0, 0) };

    let fd = unsafe { syscall3(2, PATH.as_ptr() as u64, O_RDONLY, PATH.len() as u64) };
    if fd < 0 {
        print(b"grow: open for reading failed\n");
        unsafe { syscall3(60, 1, 0, 0) };
        loop {}
    }
    let mut read = 0i64;
    let mut same = true;
    loop {
        let count = unsafe { syscall3(0, fd as u64, buffer.as_ptr() as u64, CHUNK as u64) };
        if count <= 0 {
            break;
        }
        for at in 0..count as usize {
            if buffer[at] != expected(read as usize + at) {
                same = false;
            }
        }
        read += count;
    }
    print_number(b"grow: read ", read);
    if same && read == written {
        print(b"grow: same\n");
    } else {
        print(b"grow: different\n");
    }
    unsafe { syscall3(3, fd as u64, 0, 0) };
    unsafe { syscall3(60, 0, 0, 0) };
    loop {}
}

// Nothing here unwinds, but core still names this symbol when a slice is
// indexed with a value the compiler cannot see.
#[no_mangle]
pub extern "C" fn rust_eh_personality() {}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    loop {}
}
