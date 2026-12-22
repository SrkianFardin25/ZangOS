//! The serial port.
//!
//! Linux keeps a serial port in `linux-7.3.10/drivers/tty/serial/`: the shared
//! core in `serial_core.c` and each UART driver under its own folder, such as
//! `8250/8250_port.c`. This kernel has one COM1 port and no UART driver layer,
//! so the port itself sits here as `port`.

pub mod port;

pub use port::*;
