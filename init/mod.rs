//! The startup code.
//!
//! What runs today: the BIOS loads the kernel, the second stage enters 64-bit
//! long mode with identity page tables, and this code takes over. It installs
//! an interrupt descriptor table, prints its name to the screen and the serial
//! port, and reads keys from the PS/2 keyboard.

use crate::arch::{gdt, interrupts, paging, pic, timer, usermode};
use crate::drivers::{ata::disk, input::keyboard, tty::serial, video::console::vga};
use crate::fs;
use crate::fs::binfmt_elf;
use crate::kernel::process;
use crate::lib::{print_line, LineWriter};
use core::panic::PanicInfo;

const NAME: &str = "ZangOS";
const VERSION: &str = "0.1";

/// Called from the assembly entry point in 64-bit long mode, with the stack
/// set and .bss cleared.
#[no_mangle]
pub extern "C" fn kmain() -> ! {
    serial::init();
    vga::clear();

    print_line(&format_args!("{} {}", NAME, VERSION));
    print_line(&format_args!("booted from the BIOS into 64-bit long mode"));

    interrupts::init();
    pic::init();
    timer::init();
    print_line(&format_args!(
        "IDT: loaded, 48 vectors (32 exceptions, 16 interrupts)"
    ));
    print_line(&format_args!("timer: 100 Hz, keyboard on interrupt"));
    match disk::model() {
        Some(model) => print_line(&format_args!("DISK: {}", model.as_str().trim())),
        None => print_line(&format_args!("DISK: no ATA drive answered")),
    }
    // The filesystem asks the drive how big it is before it hands out sectors,
    // so the answer is taken here where the drive is known to be idle.
    match disk::sectors() {
        Some(total) => print_line(&format_args!("DISK: {} sectors", total)),
        None => print_line(&format_args!(
            "DISK: the drive did not say how many sectors"
        )),
    }
    match disk::read_sector(0) {
        Ok(sector) => print_line(&format_args!(
            "DISK: sector 0 read, signature {:02x}{:02x} at 510, first bytes {:02x} {:02x} {:02x}",
            sector[510], sector[511], sector[0], sector[1], sector[2]
        )),
        Err(reason) => print_line(&format_args!("DISK: sector 0 read failed: {}", reason)),
    }
    match fs::mount() {
        Ok(count) => {
            print_line(&format_args!("FS: {} entries on the disk", count));
            for index in 0..count {
                let Some(file) = fs::get(index) else { break };
                if file.is_dir() {
                    print_line(&format_args!("FS: {}/ is a directory", fs::path(index)));
                    continue;
                }
                match fs::contents(file) {
                    Ok(text) => print_line(&format_args!(
                        "FS: {} {} bytes: {}",
                        fs::path(index),
                        file.size,
                        text.trim_end()
                    )),
                    Err("the file is not text") => print_line(&format_args!(
                        "FS: {} {} bytes, not text",
                        fs::path(index),
                        file.size
                    )),
                    Err(reason) => print_line(&format_args!(
                        "FS: {} is unreadable: {}",
                        fs::path(index),
                        reason
                    )),
                }
            }
        }
        Err(reason) => print_line(&format_args!("FS: {}", reason)),
    }
    extern "C" {
        static __stack_top: u8;
    }
    let stack_top = core::ptr::addr_of!(__stack_top) as u64;
    gdt::init(stack_top);
    usermode::init_syscall();
    print_line(&format_args!("GDT: own table loaded, TSS in place"));
    serial::write_str("ZANGOS-READY\n");

    crate::arch::interrupts::enable();

    let mut reported = 0;
    loop {
        crate::arch::interrupts::halt();

        // A letter typed on the serial line starts a program the same way a key
        // does, so a test can type without a keyboard at all.
        while let Some(byte) = crate::drivers::tty::serial::read_byte() {
            print_line(&format_args!("SERIAL: {}", byte as char));
            if byte == b'q' {
                run_program("busybox");
            }
        }

        while let Some(scancode) = keyboard::pop() {
            if scancode & 0x80 != 0 {
                // Key release, nothing to report.
                continue;
            }
            let name = keyboard::name(scancode);
            print_line(&format_args!("KEY: {} (scancode 0x{:02x})", name, scancode));
            if name.is(b'f') {
                // Deliberate fault, so the fault path is proven, not assumed.
                crate::arch::interrupts::breakpoint();
            }
            if name.is(b'u') {
                print_line(&format_args!("USER: entering ring 3"));
                run_builtin();
            }
            if name.is(b'e') {
                run_program("hello");
            }
            if name.is(b'p') {
                run_program("probe");
            }
            if name.is(b'c') {
                run_program("chain");
            }
            if name.is(b'k') {
                run_program("forker");
            }
            if name.is(b's') {
                run_program("sched");
            }
            if name.is(b'w') {
                run_program("writer");
            }
            if name.is(b'a') {
                run_program("grow");
            }
            if name.is(b'd') {
                run_program("dirs");
            }
            if name.is(b'b') {
                run_program("big");
            }
            if name.is(b'l') {
                run_program("ls");
            }
            if name.is(b'y') {
                run_program("busybox");
            }
            if name.is(b'o') {
                run_program_with(
                    "busybox",
                    &["busybox", "echo", "hello from a busybox applet"],
                );
            }
            if name.is(b'x') {
                run_program_with("busybox", &["busybox", "ls", "/docs"]);
            }
            if name.is(b'i') {
                run_program_with("busybox", &["busybox", "cat", "/docs/readme.txt"]);
            }
            if name.is(b'm') {
                run_program_with("busybox", &["ls", "/docs"]);
            }
            if name.is(b'n') {
                run_program_with("busybox", &["busybox", "sh", "-c", "ls /docs"]);
            }
            if name.is(b'v') {
                // What the kernel says the standard input is.
                run_program("tty");
            }
            if name.is(b'j') {
                // A copy of a descriptor, used after the original is closed.
                run_program("dup");
            }
            if name.is(b'h') {
                // A program with no handler, so an interrupt's default action
                // is what has to happen to it.
                run_program("plain");
            }
            if name.is(b'g') {
                // A program with its own interrupt handler.
                run_program("signals");
            }
            if name.is(b'r') {
                // A program that only reads the keyboard, to interrupt.
                run_program_with("busybox", &["cat"]);
            }
            if name.is(b't') {
                // A process that sleeps, and a parent that runs meanwhile.
                run_program("sleepy");
            }
            if name.is(b'q') {
                // A shell with no command: it reads the keyboard.
                run_program_with("busybox", &["sh"]);
            }
        }

        let ticks = timer::ticks();
        if ticks / 100 > reported {
            reported = ticks / 100;
            print_line(&format_args!("TICKS: {}", reported * 100));
        }
    }
}

/// Builds a process, loads a program from the disk into it, and runs it.
fn run_program(name: &'static str) -> ! {
    run_program_with(name, &[])
}

/// Builds a process, loads a program and starts it with arguments.
fn run_program_with(name: &'static str, args: &[&str]) -> ! {
    let Some(space) = paging::create() else {
        print_line(&format_args!("MEM: no room for a process"));
        halt();
    };
    match fs::find(name)
        .ok_or("no such program on the disk")
        .and_then(|index| binfmt_elf::load(index, &space))
    {
        Ok(loaded) => {
            print_line(&format_args!(
                "ELF: loaded /{} at entry 0x{:x}, entering ring 3",
                name, loaded.entry
            ));
            process::start(space);
            let stack = crate::fs::binfmt_elf::build(
                Some(&space),
                &crate::fs::binfmt_elf::Start {
                    entry: loaded.entry,
                    phdr: loaded.phdr,
                    phentsize: loaded.phentsize,
                    phnum: loaded.phnum,
                    name,
                },
                args,
            );
            paging::enter(&space);
            usermode::enter_at(loaded.entry, stack)
        }
        Err(reason) => {
            print_line(&format_args!("ELF: {}", reason));
            halt()
        }
    }
}

/// The program the kernel carries itself, for the simplest check.
fn run_builtin() -> ! {
    let Some(space) = paging::create() else {
        print_line(&format_args!("MEM: no room for a process"));
        halt();
    };
    process::start(space);
    paging::enter(&space);
    usermode::enter(&space)
}

fn halt() -> ! {
    crate::arch::interrupts::stop()
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    let mut out = LineWriter;
    let _ = core::fmt::write(&mut out, format_args!("PANIC: {}", info.message()));
    vga::newline();
    serial::write_str("\n");
    loop {
        core::hint::spin_loop();
    }
}
