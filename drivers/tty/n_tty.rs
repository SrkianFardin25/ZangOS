//! The line discipline: what a program reads, and how typing reaches it.
//!
//! Linux keeps this in `linux-7.3.10/drivers/tty/n_tty.c`: the canonical mode
//! that delivers a line when enter is pressed, the echo, the backspace, the
//! line buffer, and the signals Ctrl-C and Ctrl-Z raise. The keyboard only
//! queues scancodes; this is where they become characters.

const LINE_MAX: usize = 256;

/// The parser states for what a program writes: between sequences, after an
/// escape, inside a control sequence, and waiting out the one byte some escapes
/// take.
pub(crate) const GROUND: u8 = 0;
pub(crate) const ESCAPE: u8 = 1;
pub(crate) const CONTROL_SEQUENCE: u8 = 2;
pub(crate) const ESCAPE_ONE: u8 = 3;

const ENTER: u8 = 0x1c;
const SIGNAL_INTERRUPT: u64 = 2;
const SIGNAL_STOP: u64 = 20;
const Z: u8 = 0x2c;
const BACKSPACE: u8 = 0x0e;
const LEFT_SHIFT: u8 = 0x2a;
const RIGHT_SHIFT: u8 = 0x36;
const LEFT_CTRL: u8 = 0x1d;
const C: u8 = 0x2e;

pub(crate) struct Console {
    pub(crate) bytes: [u8; LINE_MAX],
    pub(crate) length: usize,
    pub(crate) taken: usize,
    pub(crate) complete: bool,
    pub(crate) canonical: bool,
    pub(crate) echo: bool,
    pub(crate) shift: bool,
    pub(crate) control: bool,
    pub(crate) interrupt: bool,
    pub(crate) stop: bool,
    /// The group the terminal's interrupt and stop are for: its foreground
    /// group. A terminal signals a group, not one process
    /// (linux-7.3.10/drivers/tty/n_tty.c:1044, `__isig`).
    pub(crate) foreground: u64,
    /// The group a pending interrupt or stop was typed for, or zero when
    /// nothing is pending.
    pub(crate) signal_group: u64,
    /// Where the parser of the program's output is: between sequences, after an
    /// escape, inside a control sequence, or waiting out one more byte of a
    /// two-byte escape.
    pub(crate) escape: u8,
    /// The numbers a control sequence carried, -1 where the program left one
    /// out, and how many it gave.
    pub(crate) parameters: [i32; 4],
    pub(crate) parameter_count: usize,
}

static mut CONSOLE: Console = Console {
    bytes: [0; LINE_MAX],
    length: 0,
    taken: 0,
    complete: false,
    canonical: true,
    echo: true,
    shift: false,
    control: false,
    interrupt: false,
    stop: false,
    foreground: 1,
    signal_group: 0,
    escape: GROUND,
    parameters: [-1; 4],
    parameter_count: 0,
};

/// The terminal's state: the line being typed, the mode it is in, and the
/// parser the display side uses for the program's output.
pub(crate) fn state() -> &'static mut Console {
    unsafe { &mut *core::ptr::addr_of_mut!(CONSOLE) }
}

/// Whether the program wants a line at a time and its characters echoed, as
/// the flags of a terminal's settings say.
pub fn set_mode(canonical: bool, echo: bool) {
    unsafe {
        let console = &mut *core::ptr::addr_of_mut!(CONSOLE);
        console.canonical = canonical;
        console.echo = echo;
    }
}

/// Reads one line, or whatever has arrived in raw mode. It does not return
/// until there is something to return: the program waits on the keyboard.
pub fn read(context: &mut crate::arch::Context, buffer: *mut u8, count: usize) -> i64 {
    loop {
        stop_now(context);
        interrupt_now(context);
        let console = unsafe { &mut *core::ptr::addr_of_mut!(CONSOLE) };
        if console.complete {
            let available = console.length - console.taken;
            let take = count.min(available);
            for index in 0..take {
                unsafe {
                    core::ptr::write_volatile(
                        buffer.add(index),
                        console.bytes[console.taken + index],
                    );
                }
            }
            console.taken += take;
            if console.taken == console.length {
                console.length = 0;
                console.taken = 0;
                console.complete = false;
            }
            return take as i64;
        }
        // Nothing yet. The keyboard interrupt is the only thing that can change
        // that, and a halted processor with interrupts off would never see it.
        crate::arch::interrupts::wait_for_interrupt();
    }
}

/// Ends the program in front of the terminal if an interrupt was typed, the way
/// the default action of a signal does: the program never sees the character,
/// and the shell that started it gets its exit status.
/// Stops the program in front of the terminal if Ctrl-Z was typed, unless it
/// asked to be called instead.
pub fn stop_now(context: &mut crate::arch::Context) {
    poll();
    let console = unsafe { &mut *core::ptr::addr_of_mut!(CONSOLE) };
    if !console.stop {
        return;
    }
    if console.signal_group != 0 && console.signal_group != crate::kernel::process::pgid() {
        return;
    }
    console.stop = false;
    if let Some((1, _)) = crate::kernel::signal::handler(SIGNAL_STOP) {
        return;
    }
    if let Some((handler, restorer)) = crate::kernel::signal::handler(SIGNAL_STOP) {
        crate::lib::print_line(&format_args!(
            "SIGNAL: stop, calling the handler in process {}",
            crate::kernel::process::current()
        ));
        crate::kernel::signal::set_interrupted(*context);
        let at = context.rsp - 8;
        unsafe { core::ptr::write_volatile(at as *mut u64, restorer) };
        context.rsp = at;
        context.rip = handler;
        context.rdi = SIGNAL_STOP;
        context.rax = 0;
        unsafe { crate::arch::usermode::resume_user(context) }
    }
    crate::lib::print_line(&format_args!(
        "SIGNAL: stop, process {} stops",
        crate::kernel::process::current()
    ));
    // A stopped process is reported to its parent the way an exit is, with the
    // status a stopped process has: the signal in the high byte and 0x7f below.
    crate::kernel::process::stop(context, ((SIGNAL_STOP as i64) << 8) | 0x7f)
}

pub fn interrupt_now(context: &mut crate::arch::Context) {
    poll();
    let console = unsafe { &mut *core::ptr::addr_of_mut!(CONSOLE) };
    // The group is zero once the signal has been handed to it: a process that
    // was not ended is one that installed a handler, and the handler is called
    // here, at its next system call.
    if !console.interrupt {
        return;
    }
    if console.signal_group != 0 && console.signal_group != crate::kernel::process::pgid() {
        return;
    }
    console.interrupt = false;
    // A program that asked to be called gets called: the handler runs on the
    // program's own stack, and the code the kernel puts under its return
    // address brings the program back to where it was interrupted.
    // SIG_IGN is the value 1: the program said it does not want this signal,
    // and Linux drops it instead of running code at address one
    // (linux-7.3.10/kernel/signal.c, `sig_handler_ignored`).
    if let Some((1, _)) = crate::kernel::signal::handler(SIGNAL_INTERRUPT) {
        return;
    }
    if let Some((handler, restorer)) = crate::kernel::signal::handler(SIGNAL_INTERRUPT) {
        crate::lib::print_line(&format_args!(
            "SIGNAL: interrupt, calling the handler in process {}",
            crate::kernel::process::current()
        ));
        crate::kernel::signal::set_interrupted(*context);
        let at = context.rsp - 8;
        unsafe { core::ptr::write_volatile(at as *mut u64, restorer) };
        context.rsp = at;
        context.rip = handler;
        context.rdi = SIGNAL_INTERRUPT;
        context.rax = 0;
        unsafe { crate::arch::usermode::resume_user(context) }
    }
    crate::lib::print_line(&format_args!(
        "SIGNAL: interrupt, process {} ends",
        crate::kernel::process::current()
    ));
    crate::kernel::exit::exit(130)
}

/// The group the terminal signals, which is what a shell sets with TIOCSPGRP
/// when it starts a job.
pub fn foreground() -> u64 {
    unsafe { (*core::ptr::addr_of!(CONSOLE)).foreground }
}

/// Makes a group the terminal's foreground group: the interrupt and the stop a
/// person types are for it from now on.
pub fn set_foreground(group: u64) {
    unsafe {
        (*core::ptr::addr_of_mut!(CONSOLE)).foreground = group;
    }
}

/// Drains the line and hands a signal that was typed to the group it was typed
/// for. Linux's driver receives input on an interrupt and its line discipline
/// signals the foreground group from there (`n_tty_receive_char_special`,
/// linux-7.3.10/drivers/tty/n_tty.c:1330, and `__isig`, :1044); a machine whose
/// port is polled does the same work on the clock, so a program that is waiting
/// for a byte can still be interrupted.
pub fn deliver(from_program: bool) {
    let console = state();
    if console.signal_group == 0 {
        return;
    }
    let group = console.signal_group;
    let interrupt = console.interrupt;
    let stop = console.stop;
    console.signal_group = 0;
    crate::kernel::process::signal_group(group, interrupt, stop, from_program);
}

/// Whether a program can read something right now without waiting.
pub fn available() -> bool {
    poll();
    let console = unsafe { &*core::ptr::addr_of!(CONSOLE) };
    console.complete && console.length > console.taken
}

/// Turns the scancodes the keyboard queued into characters.
pub fn poll() {
    poll_line();
    poll_keys();
}

/// Drains the serial line only. The clock calls this: a byte a person typed has
/// to be seen even when every program is waiting, and a key has its own
/// interrupt, so the clock has no business taking one out of the keyboard's
/// queue before the kernel has reported it.
pub fn poll_line() {
    // A byte typed on the serial line is a character a program can read, the
    // same as a key. A test that types over the line does not depend on the
    // keyboard controller keeping up with a machine that is busy.
    while let Some(byte) = crate::drivers::tty::serial::read_byte() {
        let console = unsafe { &mut *core::ptr::addr_of_mut!(CONSOLE) };
        match byte {
            b'\r' => {
                push(b'\n');
                console.complete = true;
                if console.echo {
                    write(b"\n");
                }
            }
            b'\n' => {
                push(b'\n');
                console.complete = true;
            }
            // The two characters a terminal acts on instead of handing them
            // to the program, whichever way they arrive. Linux checks them in
            // the receive path for every byte, not only for a key
            // (linux-7.3.10/drivers/tty/n_tty.c:1330, n_tty_receive_char_special:
            // INTR_CHAR raises SIGINT, SUSP_CHAR raises SIGTSTP, and :1044,
            // __isig, sends it to the terminal's foreground process group).
            0x03 => {
                console.interrupt = true;
                console.signal_group = console.foreground;
                if console.echo {
                    write(b"^C\n");
                }
            }
            0x1a => {
                console.stop = true;
                console.signal_group = console.foreground;
                if console.echo {
                    write(b"^Z\n");
                }
            }
            _ => {
                push(byte);
                if console.echo {
                    write(&[byte]);
                }
            }
        }
    }
}

/// Turns the scancodes the keyboard queued into characters.
fn poll_keys() {
    while let Some(scancode) = crate::drivers::input::keyboard::pop() {
        let console = unsafe { &mut *core::ptr::addr_of_mut!(CONSOLE) };
        match scancode {
            LEFT_SHIFT | RIGHT_SHIFT => console.shift = true,
            0xaa | 0xb6 => console.shift = false,
            LEFT_CTRL => console.control = true,
            0x9d => console.control = false,
            _ if scancode & 0x80 != 0 => {}
            // Ctrl-Z stops the job in front of the terminal, and Ctrl-C is the
            // interrupt: neither character is handed to the program.
            Z if console.control => {
                console.stop = true;
                console.signal_group = console.foreground;
                if console.echo {
                    write(b"^Z\n");
                }
            }
            // Ctrl-C is the interrupt: the terminal never hands the character
            // to the program, it signals the job in front of it.
            C if console.control => {
                console.interrupt = true;
                console.signal_group = console.foreground;
                if console.echo {
                    write(b"^C\n");
                }
            }
            BACKSPACE => {
                if console.canonical {
                    if console.length > console.taken {
                        console.length -= 1;
                        if console.echo {
                            write(b"\x08 \x08");
                        }
                    }
                } else {
                    push(0x7f);
                }
            }
            ENTER => {
                if console.canonical {
                    push(b'\n');
                    console.complete = true;
                    if console.echo {
                        write(b"\n");
                    }
                } else {
                    push(b'\n');
                }
            }
            _ => {
                if let Some(byte) = character(scancode, console.shift) {
                    push(byte);
                    if console.echo && console.canonical {
                        write(&[byte]);
                    }
                }
            }
        }
    }
}

/// Adds a byte to what the program will read.
fn push(byte: u8) {
    let console = unsafe { &mut *core::ptr::addr_of_mut!(CONSOLE) };
    if console.length < LINE_MAX {
        console.bytes[console.length] = byte;
        console.length += 1;
        if !console.canonical {
            console.complete = true;
        }
    }
}

fn write(bytes: &[u8]) {
    for byte in bytes {
        crate::drivers::tty::serial::write_byte(*byte);
        crate::drivers::video::console::vgacon::write_byte(*byte);
    }
}

/// The character a key stands for, with the shift key held or not.
fn character(scancode: u8, shift: bool) -> Option<u8> {
    let plain = match scancode {
        0x02 => b'1',
        0x03 => b'2',
        0x04 => b'3',
        0x05 => b'4',
        0x06 => b'5',
        0x07 => b'6',
        0x08 => b'7',
        0x09 => b'8',
        0x0a => b'9',
        0x0b => b'0',
        0x0c => b'-',
        0x0d => b'=',
        0x1a => b'[',
        0x1b => b']',
        0x27 => b';',
        0x28 => b'\'',
        0x29 => b'`',
        0x2b => b'\\',
        0x33 => b',',
        0x34 => b'.',
        0x35 => b'/',
        0x39 => b' ',
        0x1e => b'a',
        0x30 => b'b',
        0x2e => b'c',
        0x20 => b'd',
        0x12 => b'e',
        0x21 => b'f',
        0x22 => b'g',
        0x23 => b'h',
        0x17 => b'i',
        0x24 => b'j',
        0x25 => b'k',
        0x26 => b'l',
        0x32 => b'm',
        0x31 => b'n',
        0x18 => b'o',
        0x19 => b'p',
        0x10 => b'q',
        0x13 => b'r',
        0x1f => b's',
        0x14 => b't',
        0x16 => b'u',
        0x2f => b'v',
        0x11 => b'w',
        0x2d => b'x',
        0x15 => b'y',
        0x2c => b'z',
        _ => return None,
    };
    if !shift {
        return Some(plain);
    }
    let shifted = match plain {
        b'1' => b'!',
        b'2' => b'@',
        b'3' => b'#',
        b'4' => b'$',
        b'5' => b'%',
        b'6' => b'^',
        b'7' => b'&',
        b'8' => b'*',
        b'9' => b'(',
        b'0' => b')',
        b'-' => b'_',
        b'=' => b'+',
        b'[' => b'{',
        b']' => b'}',
        b';' => b':',
        b'\'' => b'"',
        b'`' => b'~',
        b'\\' => b'|',
        b',' => b'<',
        b'.' => b'>',
        b'/' => b'?',
        letter => letter.to_ascii_uppercase(),
    };
    Some(shifted)
}

/// Puts an answer into the program's input ahead of whatever it has not read
/// yet, the way Linux's vt does with `tty_insert_flip_string`: a line editor
/// waits for the answer before it hands a line over, so it has to come first,
/// and the characters typed while the previous command was running follow it.
pub(crate) fn inject(answer: &[u8]) {
    let console = state();
    let unread = console.length - console.taken;
    let keep = unread.min(LINE_MAX - answer.len());
    console
        .bytes
        .copy_within(console.length - keep..console.length, answer.len());
    console.bytes[..answer.len()].copy_from_slice(answer);
    console.length = keep + answer.len();
    console.taken = 0;
    if !console.canonical {
        console.complete = true;
    }
}
