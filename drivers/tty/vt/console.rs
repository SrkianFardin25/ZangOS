//! The console as a program sees it.
//!
//! A program that reads from file descriptor 0 is reading the keyboard, not a
//! file on the disk. The keyboard interrupt only queues scancodes, so this is
//! where they become characters: the shift state, the letters and digits, the
//! backspace and the enter key. In the mode a terminal normally starts in, a
//! line is delivered when enter is pressed and the characters are echoed back;
//! in the raw mode a line editor puts the terminal into, each character is
//! delivered as it arrives and nothing is echoed.

const LINE_MAX: usize = 256;

/// The parser states for what a program writes: between sequences, after an
/// escape, inside a control sequence, and waiting out the one byte some escapes
/// take.
const GROUND: u8 = 0;
const ESCAPE: u8 = 1;
const CONTROL_SEQUENCE: u8 = 2;
const ESCAPE_ONE: u8 = 3;

const ENTER: u8 = 0x1c;
const SIGNAL_INTERRUPT: u64 = 2;
const SIGNAL_STOP: u64 = 20;
const Z: u8 = 0x2c;
const BACKSPACE: u8 = 0x0e;
const LEFT_SHIFT: u8 = 0x2a;
const RIGHT_SHIFT: u8 = 0x36;
const LEFT_CTRL: u8 = 0x1d;
const C: u8 = 0x2e;

struct Console {
    bytes: [u8; LINE_MAX],
    length: usize,
    taken: usize,
    complete: bool,
    canonical: bool,
    echo: bool,
    shift: bool,
    control: bool,
    interrupt: bool,
    stop: bool,
    /// Where the parser of the program's output is: between sequences, after an
    /// escape, inside a control sequence, or waiting out one more byte of a
    /// two-byte escape.
    escape: u8,
    /// The numbers a control sequence carried, -1 where the program left one
    /// out, and how many it gave.
    parameters: [i32; 4],
    parameter_count: usize,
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
    escape: GROUND,
    parameters: [-1; 4],
    parameter_count: 0,
};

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

/// What a program writes, as the terminal sees it: the escape sequences it
/// sends are carried out and not drawn, and everything else goes to the screen
/// and the serial port.
///
/// The sequences are the ones a line editor uses: where the cursor is asked for
/// (`ESC [ 6 n`), where it is put (`ESC [ row ; column H`), what is erased
/// (`ESC [ J`, `ESC [ K`) and how it moves (`ESC [ A`, `B`, `C`, `D`). A
/// sequence this screen has no use for, a colour or a mode, is read and
/// dropped, the way a terminal drops one.
pub fn write_byte(byte: u8) {
    crate::drivers::tty::serial::write_byte(byte);
    let console = unsafe { &mut *core::ptr::addr_of_mut!(CONSOLE) };
    match console.escape {
        GROUND => match byte {
            0x1b => console.escape = ESCAPE,
            0x08 => {
                let (row, col) = crate::drivers::video::console::vga::position();
                crate::drivers::video::console::vga::set_position(row, col.saturating_sub(1));
            }
            b'\n' => crate::drivers::video::console::vga::line_feed(),
            b'\r' => {
                let (row, _) = crate::drivers::video::console::vga::position();
                crate::drivers::video::console::vga::set_position(row, 0);
            }
            b'\t' => {
                let (row, col) = crate::drivers::video::console::vga::position();
                crate::drivers::video::console::vga::set_position(row, (col / 8 + 1) * 8);
            }
            0x07 => {}
            0x20..=0x7e => crate::drivers::video::console::vga::write_byte(byte),
            // Other control bytes have no effect on this screen.
            _ => {}
        },
        ESCAPE => match byte {
            b'[' => {
                console.escape = CONTROL_SEQUENCE;
                console.parameters = [-1; 4];
                console.parameter_count = 0;
            }
            // Escapes that take one more byte: a character set, a keypad mode,
            // a line attribute. This screen has none of them.
            b'(' | b')' | b'*' | b'+' | b'#' | b'%' | b' ' => console.escape = ESCAPE_ONE,
            _ => console.escape = GROUND,
        },
        ESCAPE_ONE => console.escape = GROUND,
        CONTROL_SEQUENCE => match byte {
            b'0'..=b'9' => {
                if console.parameter_count == 0 {
                    console.parameter_count = 1;
                }
                let at = console.parameter_count - 1;
                if console.parameters[at] < 0 {
                    console.parameters[at] = 0;
                }
                console.parameters[at] =
                    (console.parameters[at] * 10 + (byte - b'0') as i32).min(9999);
            }
            b';' => {
                if console.parameter_count == 0 {
                    console.parameter_count = 1;
                }
                if console.parameter_count < 4 {
                    console.parameter_count += 1;
                }
            }
            // A private sequence (`ESC [ ? 7 h`) or an intermediate byte: the
            // numbers before it are not ones this screen acts on.
            b'?' | b' ' | b'!' | b'"' | b'>' | b'<' | b'=' => {}
            0x40..=0x7e => {
                control_sequence(console, byte);
                console.escape = GROUND;
            }
            _ => console.escape = GROUND,
        },
        _ => console.escape = GROUND,
    }
}

/// Carries out one control sequence, given the byte that ended it.
fn control_sequence(console: &mut Console, final_byte: u8) {
    let (row, col) = crate::drivers::video::console::vga::position();
    let (width, height) = crate::drivers::video::console::vga::size();
    match final_byte {
        // CUP: put the cursor at a row and a column, counted from one.
        b'H' | b'f' => {
            let to_row = parameter(console, 0, 1).saturating_sub(1) as usize;
            let to_col = parameter(console, 1, 1).saturating_sub(1) as usize;
            crate::drivers::video::console::vga::set_position(to_row, to_col);
        }
        // ED: erase the screen from the cursor, to the cursor, or whole.
        b'J' => match parameter(console, 0, 0) {
            0 => crate::drivers::video::console::vga::erase(
                row,
                col,
                width * height - (row * width + col),
            ),
            1 => crate::drivers::video::console::vga::erase(0, 0, row * width + col + 1),
            _ => crate::drivers::video::console::vga::erase(0, 0, width * height),
        },
        // EL: erase part of the line the cursor is on.
        b'K' => match parameter(console, 0, 0) {
            0 => crate::drivers::video::console::vga::erase(row, col, width - col),
            1 => crate::drivers::video::console::vga::erase(row, 0, col + 1),
            _ => crate::drivers::video::console::vga::erase(row, 0, width),
        },
        // CUU, CUD, CUF, CUB: move the cursor without drawing.
        b'A' => crate::drivers::video::console::vga::set_position(
            row.saturating_sub(parameter(console, 0, 1) as usize),
            col,
        ),
        b'B' => crate::drivers::video::console::vga::set_position(
            row + parameter(console, 0, 1) as usize,
            col,
        ),
        b'C' => crate::drivers::video::console::vga::set_position(
            row,
            col + parameter(console, 0, 1) as usize,
        ),
        b'D' => crate::drivers::video::console::vga::set_position(
            row,
            col.saturating_sub(parameter(console, 0, 1) as usize),
        ),
        // DSR: where the cursor is, or what state the terminal is in.
        b'n' => match parameter(console, 0, 0) {
            5 => report(b"\x1b[0n"),
            6 => {
                let mut buffer = [0u8; 16];
                let length = cursor_report(&mut buffer, row + 1, col + 1);
                let (answer, _) = buffer.split_at(length);
                report(answer);
            }
            _ => {}
        },
        // SGR, the mode sets and everything else this screen has no use for.
        _ => {}
    }
}

/// The number a control sequence gave for `index`, or `default` when it gave
/// none.
fn parameter(console: &Console, index: usize, default: u32) -> u32 {
    if index < console.parameter_count && console.parameters[index] >= 0 {
        console.parameters[index] as u32
    } else {
        default
    }
}

/// Writes a cursor report into `buffer` and returns how long it is:
/// `ESC [ row ; column R`, counted from one, the way a terminal reports it.
fn cursor_report(buffer: &mut [u8; 16], row: usize, col: usize) -> usize {
    let mut length = 0;
    for byte in [0x1b, b'['] {
        buffer[length] = byte;
        length += 1;
    }
    length += decimal(row, &mut buffer[length..]);
    buffer[length] = b';';
    length += 1;
    length += decimal(col, &mut buffer[length..]);
    buffer[length] = b'R';
    length + 1
}

/// Writes a number in decimal into `out` and returns how many bytes it took.
fn decimal(value: usize, out: &mut [u8]) -> usize {
    let mut digits = [0u8; 5];
    let mut count = 0;
    let mut left = value;
    loop {
        digits[count] = b'0' + (left % 10) as u8;
        left /= 10;
        count += 1;
        if left == 0 || count == digits.len() {
            break;
        }
    }
    for index in 0..count {
        out[index] = digits[count - 1 - index];
    }
    count
}

/// Answers a program's question. The answer goes into its input ahead of
/// whatever it has not read yet: a line editor waits for it before it hands a
/// line over, so it has to come first, and the characters typed while the
/// previous command was running follow it.
fn report(answer: &[u8]) {
    let console = unsafe { &mut *core::ptr::addr_of_mut!(CONSOLE) };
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
    console.stop = false;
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
    if !console.interrupt {
        return;
    }
    console.interrupt = false;
    // A program that asked to be called gets called: the handler runs on the
    // program's own stack, and the code the kernel puts under its return
    // address brings the program back to where it was interrupted.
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

/// Whether a program can read something right now without waiting.
pub fn available() -> bool {
    poll();
    let console = unsafe { &*core::ptr::addr_of!(CONSOLE) };
    console.complete && console.length > console.taken
}

/// Turns the scancodes the keyboard queued into characters.
pub fn poll() {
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
            _ => {
                push(byte);
                if console.echo {
                    write(&[byte]);
                }
            }
        }
    }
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
                if console.echo {
                    write(b"^Z\n");
                }
            }
            // Ctrl-C is the interrupt: the terminal never hands the character
            // to the program, it signals the job in front of it.
            C if console.control => {
                console.interrupt = true;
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
        crate::drivers::video::console::vga::write_byte(*byte);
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
