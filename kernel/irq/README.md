# kernel/irq

Interrupt handling: the descriptor for each line, the handlers a driver registers, and the work an interrupt hands off to run later. Linux keeps this in `linux-7.3.10/kernel/irq/`; the x86 side of it is in `arch/x86_64/kernel/interrupts.rs` today.
