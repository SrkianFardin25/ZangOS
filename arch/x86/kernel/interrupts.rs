//! The interrupt descriptor table and the fault path.
//!
//! Every exception vector has its own assembly stub that pushes the vector
//! number (and a dummy error code when the CPU does not push one) and lands in
//! one common handler. The handler reports the fault instead of letting the
//! machine triple-fault.

use core::arch::{asm, global_asm};

pub const VECTORS: usize = 256;

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct Entry {
    offset_low: u16,
    selector: u16,
    ist: u8,
    attributes: u8,
    offset_mid: u16,
    offset_high: u32,
    reserved: u32,
}

impl Entry {
    const EMPTY: Self = Self {
        offset_low: 0,
        selector: 0,
        ist: 0,
        attributes: 0,
        offset_mid: 0,
        offset_high: 0,
        reserved: 0,
    };

    fn handler(address: u64) -> Self {
        Self::gate(address, 0x8E)
    }

    fn user_handler(address: u64) -> Self {
        Self::gate(address, 0xEE) // ring 3 may call this one
    }

    fn gate(address: u64, attributes: u8) -> Self {
        Self {
            offset_low: address as u16,
            selector: 0x18, // our 64-bit code segment
            ist: 0,
            attributes,
            offset_mid: (address >> 16) as u16,
            offset_high: (address >> 32) as u32,
            reserved: 0,
        }
    }
}

#[repr(C, packed)]
struct Pointer {
    limit: u16,
    base: u64,
}

static mut TABLE: [Entry; VECTORS] = [Entry::EMPTY; VECTORS];

/// The stack the common handler passes to Rust, in the order the pushes leave
/// it: the registers the handler saved, then the vector, the error code, and
/// what the CPU pushed.
#[repr(C)]
pub struct Frame {
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64,
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rbp: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rdx: u64,
    pub rcx: u64,
    pub rbx: u64,
    pub rax: u64,
    pub vector: u64,
    pub error: u64,
    pub rip: u64,
    pub cs: u64,
    pub rflags: u64,
    pub rsp: u64,
    pub ss: u64,
}

/// Lets the processor take interrupts.
pub fn enable() {
    unsafe { asm!("sti", options(nomem, nostack)) };
}

/// Stops the processor until the next interrupt arrives.
pub fn halt() {
    unsafe { asm!("hlt", options(nomem, nostack)) };
}

/// Stops the processor until the next interrupt arrives, with interrupts on.
pub fn wait_for_interrupt() {
    unsafe { asm!("sti", "hlt", "cli", options(nomem, nostack)) };
}

/// Stops the machine: no interrupts, no work, nothing to return to.
pub fn stop() -> ! {
    loop {
        unsafe { asm!("cli", "hlt", options(nomem, nostack)) };
    }
}

/// Breaks into the fault handler on purpose, which the boot test uses to show
/// what a fault reports.
pub fn breakpoint() {
    unsafe { asm!("int3", options(nomem, nostack)) };
}

pub fn init() {
    unsafe {
        let table = &mut *core::ptr::addr_of_mut!(TABLE);
        for (vector, entry) in table.iter_mut().enumerate() {
            *entry = match vector {
                0..=31 => Entry::handler(EXCEPTION_STUBS[vector] as *const () as usize as u64),
                32..=47 => Entry::handler(IRQ_STUBS[vector - 32] as *const () as usize as u64),
                128 => Entry::user_handler(stubs::int80 as *const () as usize as u64),
                _ => Entry::EMPTY,
            };
        }
        let pointer = Pointer {
            limit: (core::mem::size_of::<[Entry; VECTORS]>() - 1) as u16,
            base: table.as_ptr() as u64,
        };
        asm!("lidt [{}]", in(reg) &pointer, options(nostack, preserves_flags));
    }
}

type Stub = unsafe extern "C" fn();

/// One entry per exception vector, in vector order.
static EXCEPTION_STUBS: [Stub; 32] = [
    stubs::isr0,
    stubs::isr1,
    stubs::isr2,
    stubs::isr3,
    stubs::isr4,
    stubs::isr5,
    stubs::isr6,
    stubs::isr7,
    stubs::isr8,
    stubs::isr9,
    stubs::isr10,
    stubs::isr11,
    stubs::isr12,
    stubs::isr13,
    stubs::isr14,
    stubs::isr15,
    stubs::isr16,
    stubs::isr17,
    stubs::isr18,
    stubs::isr19,
    stubs::isr20,
    stubs::isr21,
    stubs::isr22,
    stubs::isr23,
    stubs::isr24,
    stubs::isr25,
    stubs::isr26,
    stubs::isr27,
    stubs::isr28,
    stubs::isr29,
    stubs::isr30,
    stubs::isr31,
];

/// One entry per hardware interrupt vector (32..47), in vector order.
static IRQ_STUBS: [Stub; 16] = [
    stubs::irq0,
    stubs::irq1,
    stubs::irq2,
    stubs::irq3,
    stubs::irq4,
    stubs::irq5,
    stubs::irq6,
    stubs::irq7,
    stubs::irq8,
    stubs::irq9,
    stubs::irq10,
    stubs::irq11,
    stubs::irq12,
    stubs::irq13,
    stubs::irq14,
    stubs::irq15,
];

/// Names the assembly stubs so Rust can take their addresses.
mod stubs {
    extern "C" {
        pub fn isr0();
        pub fn isr1();
        pub fn isr2();
        pub fn isr3();
        pub fn isr4();
        pub fn isr5();
        pub fn isr6();
        pub fn isr7();
        pub fn isr8();
        pub fn isr9();
        pub fn isr10();
        pub fn isr11();
        pub fn isr12();
        pub fn isr13();
        pub fn isr14();
        pub fn isr15();
        pub fn isr16();
        pub fn isr17();
        pub fn isr18();
        pub fn isr19();
        pub fn isr20();
        pub fn isr21();
        pub fn isr22();
        pub fn isr23();
        pub fn isr24();
        pub fn isr25();
        pub fn isr26();
        pub fn isr27();
        pub fn isr28();
        pub fn isr29();
        pub fn isr30();
        pub fn isr31();
        pub fn irq0();
        pub fn irq1();
        pub fn irq2();
        pub fn irq3();
        pub fn irq4();
        pub fn irq5();
        pub fn irq6();
        pub fn irq7();
        pub fn irq8();
        pub fn irq9();
        pub fn irq10();
        pub fn irq11();
        pub fn irq12();
        pub fn irq13();
        pub fn irq14();
        pub fn irq15();
        pub fn int80();
    }
}

/// Called from the `int 0x80` stub, with the frame the stub saved.
#[no_mangle]
pub extern "C" fn syscall_dispatch(frame: &Frame) {
    match frame.rax {
        crate::arch::usermode::SYS_WRITE => {
            let buffer = frame.rsi as *const u8;
            for index in 0..frame.rdx as usize {
                let byte = unsafe { core::ptr::read_volatile(buffer.add(index)) };
                crate::drivers::tty::serial::write_byte(byte);
                crate::drivers::video::console::vga::write_byte(byte);
            }
        }
        crate::arch::usermode::SYS_EXIT => {
            crate::lib::print_line(&format_args!("SYSCALL: exit({}) from ring 3", frame.rdi));
            loop {
                unsafe {
                    core::arch::asm!("cli", "hlt", options(nomem, nostack));
                }
            }
        }
        number => {
            crate::lib::print_line(&format_args!("SYSCALL: unknown number {}", number));
            loop {
                unsafe {
                    core::arch::asm!("cli", "hlt", options(nomem, nostack));
                }
            }
        }
    }
}

/// Called from the interrupt stub. Runs with interrupts disabled.
#[no_mangle]
pub extern "C" fn irq_dispatch(vector: u64, frame: &mut Frame) {
    match vector {
        32 => {
            crate::arch::timer::tick();
            // The line is drained here as well as at a program's system call:
            // a program that is waiting for a byte, and a shell waiting for a
            // child, still have to hear the interrupt a person typed. What the
            // interrupt does is left to the scheduler's own loop, which runs in
            // a process's context rather than in this one.
            crate::drivers::tty::n_tty::poll_line();
            // The clock is where a sleep ends: a process that asked to be
            // woken at a moment that has come is woken here.
            crate::kernel::sched::wake_due(crate::arch::timer::ticks());
        }
        33 => {
            let scancode = unsafe { crate::arch::port::inb(0x60) };
            crate::drivers::input::keyboard::push(scancode);
        }
        _ => {}
    }
    crate::arch::pic::acknowledge(vector);
    // A timer tick that caught a program in ring 3 is where the machine gets
    // handed to the next process: that is what makes a program that never
    // yields give up the machine anyway.
    if vector == 32 && frame.cs & 3 == 3 {
        let context = crate::arch::Context {
            rax: frame.rax,
            rbx: frame.rbx,
            rcx: frame.rcx,
            rdx: frame.rdx,
            rsi: frame.rsi,
            rdi: frame.rdi,
            rbp: frame.rbp,
            r8: frame.r8,
            r9: frame.r9,
            r10: frame.r10,
            r11: frame.r11,
            r12: frame.r12,
            r13: frame.r13,
            r14: frame.r14,
            r15: frame.r15,
            rip: frame.rip,
            rsp: frame.rsp,
            rflags: frame.rflags,
        };
        if let Some((space, index)) = crate::kernel::sched::preempt(context) {
            // The switch is one step: `preempt` has already named the next
            // process as the current one, so a tick that lands between that and
            // `resume_at` saves the registers of the process being put aside
            // into the slot of the one taking the machine. A parent waiting for
            // a child comes back with the child's registers that way, and its
            // `wait4` answers without an answer. Interrupts stay off until
            // `resume_at`, which restores the flag from the context it resumes.
            // Linux runs the switch the same way: `finish_task_switch` is the
            // half that runs on the new task after the switch
            // (linux-7.3.10/kernel/sched/core.c:5377).
            unsafe {
                core::arch::asm!("cli", options(nomem, nostack));
            }
            crate::arch::paging::enter(&space);
            // `resume_at` gives the process its own kernel stack and thread
            // pointer as well as its registers.
            crate::kernel::sched::resume_at(index);
        }
    }
}

/// Called from the common stub with the frame it built on the stack.
/// The first bytes of the instruction that faulted, which is often the only
/// way to tell what the machine objected to.
/// A word of a program's memory, for a fault report.
fn word(at: u64) -> u64 {
    // The pointer the dump reads from may be the very page that faulted, and a
    // blind read of it faults again - this time inside the kernel, while it is
    // reporting a fault the program caused. A page that is not mapped for the
    // program reads as zero instead.
    let space = crate::kernel::process::space();
    if crate::arch::paging::mapped(&space, at).is_none() {
        return 0;
    }
    unsafe { core::ptr::read_volatile(at as *const u64) }
}

fn fault_bytes(at: u64) -> u64 {
    let mut value = 0u64;
    for index in 0..8u64 {
        let byte = unsafe { core::ptr::read_volatile((at + index) as *const u8) };
        value |= (byte as u64) << (index * 8);
    }
    value
}

/// The address a page fault was about.
fn fault_address() -> u64 {
    let address: u64;
    unsafe {
        asm!("mov {}, cr2", out(reg) address, options(nomem, nostack, preserves_flags));
    }
    address
}

#[no_mangle]
pub extern "C" fn fault_dispatch(frame: &Frame) {
    // A page of a program's window that is not mapped yet is not a fault in the
    // program: the page is mapped and the instruction that touched it runs
    // again. Linux does the same from its page-fault handler
    // (linux-7.3.10/arch/x86/mm/fault.c:1216, `do_user_addr_fault`).
    if frame.vector == 14 {
        let address = fault_address();
        let process = crate::kernel::process::entry(crate::kernel::process::running());
        unsafe {
            (*process).fault = (address, frame.error);
        }
        let space = crate::kernel::process::space();
        if frame.error & 0x1 == 0 {
            // A page of the window nobody has mapped yet: map it, and the
            // instruction that touched it runs again.
            if crate::arch::paging::map(&space, address).is_some() {
                // Only a page a program touched itself is counted: a page the
                // kernel maps to write into on the program's behalf is not the
                // program asking for memory.
                if frame.cs & 3 == 3 {
                    let process = crate::kernel::process::entry(crate::kernel::process::running());
                    unsafe {
                        (*process).demand += 1;
                    }
                }
                return;
            }
        } else if frame.error & 0x2 == 2
            && crate::arch::paging::copy_on_write(&space, address).is_some()
        {
            // A write to a page two processes share: the writer has a page of
            // its own now (or was the last owner and got it back), and the
            // instruction runs again.
            return;
        }
    }
    crate::lib::print_line(&format_args!(
        "FAULT: {} (vector {}, error 0x{:x}) at rip 0x{:016x} address 0x{:016x} rsp 0x{:016x} code 0x{:016x} last call {}",
        vector_name(frame.vector),
        frame.vector,
        frame.error,
        frame.rip,
        fault_address(),
        frame.rsp,
        fault_bytes(frame.rip),
        unsafe { crate::kernel::syscall::LAST }
    ));
    crate::kernel::syscall::dump_fds();
    crate::kernel::syscall::dump_recent();
    // The registers say which pointer was null: the fault address alone only
    // says where it was stored.
    crate::lib::print_line(&format_args!(
        "REGS: rax 0x{:x} rbx 0x{:x} rcx 0x{:x} rdx 0x{:x} rsi 0x{:x} rdi 0x{:x} rbp 0x{:x}",
        frame.rax, frame.rbx, frame.rcx, frame.rdx, frame.rsi, frame.rdi, frame.rbp
    ));
    crate::lib::print_line(&format_args!(
        "REGS: r8 0x{:x} r9 0x{:x} r10 0x{:x} r11 0x{:x} r12 0x{:x} r13 0x{:x} r14 0x{:x} r15 0x{:x}",
        frame.r8, frame.r9, frame.r10, frame.r11, frame.r12, frame.r13, frame.r14, frame.r15
    ));
    crate::lib::print_line(&format_args!(
        "STACK: 0x{:x} 0x{:x} 0x{:x} 0x{:x} 0x{:x} 0x{:x} 0x{:x} 0x{:x}",
        word(frame.rsp),
        word(frame.rsp + 8),
        word(frame.rsp + 16),
        word(frame.rsp + 24),
        word(frame.rsp + 32),
        word(frame.rsp + 40),
        word(frame.rsp + 48),
        word(frame.rsp + 56)
    ));
    // A fault in a program ends that program, the way a signal ends it: the
    // machine goes on to another process, and the parent that was waiting for
    // this one is told how it ended. A fault in the kernel itself stops the
    // machine, because there is nothing left to run.
    if frame.cs & 3 == 3 {
        crate::lib::print_line(&format_args!(
            "PROCESS: {} ended with 139, a fault in ring 3",
            crate::kernel::process::current()
        ));
        crate::kernel::exit::exit(139);
    }
    loop {
        unsafe {
            core::arch::asm!("cli", "hlt", options(nomem, nostack));
        }
    }
}

pub fn vector_name(vector: u64) -> &'static str {
    match vector {
        0 => "divide error",
        1 => "debug",
        2 => "non-maskable interrupt",
        3 => "breakpoint",
        4 => "overflow",
        5 => "bound range exceeded",
        6 => "invalid opcode",
        7 => "device not available",
        8 => "double fault",
        10 => "invalid TSS",
        11 => "segment not present",
        12 => "stack-segment fault",
        13 => "general protection fault",
        14 => "page fault",
        16 => "x87 floating-point",
        17 => "alignment check",
        18 => "machine check",
        19 => "SIMD floating-point",
        20 => "virtualization",
        21 => "control protection",
        32..=47 => "hardware interrupt",
        _ => "reserved",
    }
}

global_asm!(
    r#"
    .section .text
    .code64

    .macro ISR_NO_ERROR number
    .globl isr\number
isr\number:
    pushq $0
    pushq $\number
    jmp isr_common
    .endm

    .macro ISR_ERROR number
    .globl isr\number
isr\number:
    pushq $\number
    jmp isr_common
    .endm

    ISR_NO_ERROR 0
    ISR_NO_ERROR 1
    ISR_NO_ERROR 2
    ISR_NO_ERROR 3
    ISR_NO_ERROR 4
    ISR_NO_ERROR 5
    ISR_NO_ERROR 6
    ISR_NO_ERROR 7
    ISR_ERROR    8
    ISR_NO_ERROR 9
    ISR_ERROR    10
    ISR_ERROR    11
    ISR_ERROR    12
    ISR_ERROR    13
    ISR_ERROR    14
    ISR_NO_ERROR 15
    ISR_NO_ERROR 16
    ISR_ERROR    17
    ISR_NO_ERROR 18
    ISR_NO_ERROR 19
    ISR_NO_ERROR 20
    ISR_ERROR    21
    ISR_NO_ERROR 22
    ISR_NO_ERROR 23
    ISR_NO_ERROR 24
    ISR_NO_ERROR 25
    ISR_NO_ERROR 26
    ISR_NO_ERROR 27
    ISR_NO_ERROR 28
    ISR_ERROR    29
    ISR_ERROR    30
    ISR_NO_ERROR 31

    .macro IRQ number
    .globl irq\number
irq\number:
    pushq $0
    pushq $(\number + 32)
    jmp irq_common
    .endm

    IRQ 0
    IRQ 1
    IRQ 2
    IRQ 3
    IRQ 4
    IRQ 5
    IRQ 6
    IRQ 7
    IRQ 8
    IRQ 9
    IRQ 10
    IRQ 11
    IRQ 12
    IRQ 13
    IRQ 14
    IRQ 15

irq_common:
    push %rax
    push %rbx
    push %rcx
    push %rdx
    push %rsi
    push %rdi
    push %rbp
    push %r8
    push %r9
    push %r10
    push %r11
    push %r12
    push %r13
    push %r14
    push %r15
    mov 120(%rsp), %rdi
    mov %rsp, %rsi
    call irq_dispatch
    pop %r15
    pop %r14
    pop %r13
    pop %r12
    pop %r11
    pop %r10
    pop %r9
    pop %r8
    pop %rbp
    pop %rdi
    pop %rsi
    pop %rdx
    pop %rcx
    pop %rbx
    pop %rax
    add $16, %rsp
    iretq

    .globl int80
int80:
    pushq $0
    pushq $128
    jmp syscall_common

syscall_common:
    push %rax
    push %rbx
    push %rcx
    push %rdx
    push %rsi
    push %rdi
    push %rbp
    push %r8
    push %r9
    push %r10
    push %r11
    push %r12
    push %r13
    push %r14
    push %r15
    mov %rsp, %rdi
    call syscall_dispatch
    pop %r15
    pop %r14
    pop %r13
    pop %r12
    pop %r11
    pop %r10
    pop %r9
    pop %r8
    pop %rbp
    pop %rdi
    pop %rsi
    pop %rdx
    pop %rcx
    pop %rbx
    pop %rax
    add $16, %rsp
    iretq

isr_common:
    push %rax
    push %rbx
    push %rcx
    push %rdx
    push %rsi
    push %rdi
    push %rbp
    push %r8
    push %r9
    push %r10
    push %r11
    push %r12
    push %r13
    push %r14
    push %r15
    mov %rsp, %rdi
    call fault_dispatch
    pop %r15
    pop %r14
    pop %r13
    pop %r12
    pop %r11
    pop %r10
    pop %r9
    pop %r8
    pop %rbp
    pop %rdi
    pop %rsi
    pop %rdx
    pop %rcx
    pop %rbx
    pop %rax
    add $16, %rsp
    iretq
    "#,
    options(att_syntax)
);
