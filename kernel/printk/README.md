# kernel/printk

The kernel's own printing: one place that decides where a line goes (the screen, the serial port, a log buffer) and at what level. Linux keeps this in `linux-7.3.10/kernel/printk/`; `kernel/lib` prints a line to the serial port today.
