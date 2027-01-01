//! The screen a program writes to.
//!
//! Linux keeps the VT in `linux-7.3.10/drivers/tty/vt/vt.c`: the escape
//! sequences a program sends are carried out here rather than drawn, and the
//! cursor report a program asks for goes back into its input through the line
//! discipline (`tty_insert_flip_string`).

use crate::drivers::tty::n_tty::{Console, CONTROL_SEQUENCE, ESCAPE, ESCAPE_ONE, GROUND};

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
    let console = crate::drivers::tty::n_tty::state();
    match console.escape {
        GROUND => match byte {
            0x1b => console.escape = ESCAPE,
            0x08 => {
                let (row, col) = crate::drivers::video::console::vgacon::position();
                crate::drivers::video::console::vgacon::set_position(row, col.saturating_sub(1));
            }
            b'\n' => crate::drivers::video::console::vgacon::line_feed(),
            b'\r' => {
                let (row, _) = crate::drivers::video::console::vgacon::position();
                crate::drivers::video::console::vgacon::set_position(row, 0);
            }
            b'\t' => {
                let (row, col) = crate::drivers::video::console::vgacon::position();
                crate::drivers::video::console::vgacon::set_position(row, (col / 8 + 1) * 8);
            }
            0x07 => {}
            0x20..=0x7e => crate::drivers::video::console::vgacon::write_byte(byte),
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
    let (row, col) = crate::drivers::video::console::vgacon::position();
    let (width, height) = crate::drivers::video::console::vgacon::size();
    match final_byte {
        // CUP: put the cursor at a row and a column, counted from one.
        b'H' | b'f' => {
            let to_row = parameter(console, 0, 1).saturating_sub(1) as usize;
            let to_col = parameter(console, 1, 1).saturating_sub(1) as usize;
            crate::drivers::video::console::vgacon::set_position(to_row, to_col);
        }
        // ED: erase the screen from the cursor, to the cursor, or whole.
        b'J' => match parameter(console, 0, 0) {
            0 => crate::drivers::video::console::vgacon::erase(
                row,
                col,
                width * height - (row * width + col),
            ),
            1 => crate::drivers::video::console::vgacon::erase(0, 0, row * width + col + 1),
            _ => crate::drivers::video::console::vgacon::erase(0, 0, width * height),
        },
        // EL: erase part of the line the cursor is on.
        b'K' => match parameter(console, 0, 0) {
            0 => crate::drivers::video::console::vgacon::erase(row, col, width - col),
            1 => crate::drivers::video::console::vgacon::erase(row, 0, col + 1),
            _ => crate::drivers::video::console::vgacon::erase(row, 0, width),
        },
        // CUU, CUD, CUF, CUB: move the cursor without drawing.
        b'A' => crate::drivers::video::console::vgacon::set_position(
            row.saturating_sub(parameter(console, 0, 1) as usize),
            col,
        ),
        b'B' => crate::drivers::video::console::vgacon::set_position(
            row + parameter(console, 0, 1) as usize,
            col,
        ),
        b'C' => crate::drivers::video::console::vgacon::set_position(
            row,
            col + parameter(console, 0, 1) as usize,
        ),
        b'D' => crate::drivers::video::console::vgacon::set_position(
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
    crate::drivers::tty::n_tty::inject(answer);
}
