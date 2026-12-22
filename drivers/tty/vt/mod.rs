//! The virtual terminal: the screen and the keyboard behind it.
//!
//! Linux keeps this in `drivers/tty/vt/`, where `vt.c` is the terminal a program
//! sees and `keyboard.c` is the keys that feed it. This kernel has both in one
//! file, `console`, because they share the same line discipline and the same
//! buffer.

pub mod console;
