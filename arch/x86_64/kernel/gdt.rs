//! Our own GDT and a task state segment, so the CPU has somewhere to switch to
//! when a ring 3 program enters the kernel.

use core::arch::{asm, global_asm};

pub const KERNEL_DATA: u16 = 0x20;
pub const TSS: u16 = 0x28;
pub const USER_DATA: u16 = 0x38;
pub const USER_CODE: u16 = 0x40;

global_asm!(
    r#"
    .section .text
    .code64
    .globl reload_cs
reload_cs:
    pushq $0x18
    leaq 1f(%rip), %rax
    pushq %rax
    lretq
1:
    ret
    "#,
    options(att_syntax)
);

extern "C" {
    fn reload_cs();
}

#[repr(C, packed)]
struct Tss {
    reserved0: u32,
    rsp: [u64; 3],
    reserved1: u64,
    ist: [u64; 7],
    reserved2: u64,
    reserved3: u16,
    iomap_base: u16,
}

impl Tss {
    const EMPTY: Self = Self {
        reserved0: 0,
        rsp: [0; 3],
        reserved1: 0,
        ist: [0; 7],
        reserved2: 0,
        reserved3: 0,
        iomap_base: core::mem::size_of::<Self>() as u16,
    };
}

static mut TSS_ENTRY: Tss = Tss::EMPTY;

#[repr(C, align(16))]
struct Table([u64; 9]);

static mut GDT: Table = Table([
    0x0000000000000000, // 0x00 null
    0x00AF9A000000FFFF, // 0x08 kernel code, 64-bit
    0x00CF92000000FFFF, // 0x10 kernel data
    0x00AF9A000000FFFF, // 0x18 kernel code, 64-bit (the IDT uses this one)
    0x00CF92000000FFFF, // 0x20 kernel data
    0x0000000000000000, // 0x28 TSS, filled in at run time
    0x0000000000000000,
    0x00CFF2000000FFFF, // 0x38 user data, ring 3
    0x00AFFA000000FFFF, // 0x40 user code, ring 3
]);

#[repr(C, packed)]
struct Pointer {
    limit: u16,
    base: u64,
}

/// Gives the TSS the stack the CPU switches to when ring 3 calls in. Every
/// process has one of its own, so a process that is in the kernel cannot have
/// its frames written over by another one that comes in after it.
pub fn set_kernel_stack(top: u64) {
    unsafe {
        let tss = &mut *core::ptr::addr_of_mut!(TSS_ENTRY);
        tss.rsp[0] = top;
    }
}

/// Installs the table, points the task register at the TSS, and gives the TSS
/// the stack the CPU switches to when ring 3 calls in.
pub fn init(kernel_stack_top: u64) {
    unsafe {
        let tss = &mut *core::ptr::addr_of_mut!(TSS_ENTRY);
        tss.rsp[0] = kernel_stack_top;

        let base = tss as *mut Tss as u64;
        let limit = core::mem::size_of::<Tss>() as u64 - 1;
        let low = (limit & 0xFFFF)
            | ((base & 0xFFFFFF) << 16)
            | (0x89u64 << 40)
            | (((limit >> 16) & 0x0F) << 48)
            | (((base >> 24) & 0xFF) << 56);
        let high = base >> 32;

        let table = &mut *core::ptr::addr_of_mut!(GDT);
        table.0[5] = low;
        table.0[6] = high;

        let pointer = Pointer {
            limit: (core::mem::size_of::<Table>() - 1) as u16,
            base: table.0.as_ptr() as u64,
        };
        asm!("lgdt [{}]", in(reg) &pointer, options(nostack, preserves_flags));

        // Reload the segment registers onto the new table. The code segment
        // needs a far return; the data segments can just be written.
        reload_cs();
        asm!(
            "mov ds, {data:x}",
            "mov es, {data:x}",
            "mov fs, {data:x}",
            "mov gs, {data:x}",
            "mov ss, {data:x}",
            data = in(reg) KERNEL_DATA,
            options(nostack, preserves_flags),
        );
        asm!("ltr {selector:x}", selector = in(reg) TSS, options(nostack, preserves_flags));
    }
}
