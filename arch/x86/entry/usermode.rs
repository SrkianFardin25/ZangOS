//! Ring 3.
//!
//! The first user program is a handful of machine-code instructions placed in
//! a page marked user-accessible. It calls the kernel through `int 0x80` with
//! the Linux system-call numbers, so the path a real Linux binary will take is
//! already the path this one takes.

use core::arch::{asm, global_asm};

/// 4 MiB: the page-directory entry that covers 4 MiB..6 MiB is marked user.
const PROGRAM: u64 = 0x40_0000;
/// The stack top a program starts with. It is 8 less than a 16-byte boundary
/// because a program is entered as if it had been called: the ABI expects the
/// return address the call would have pushed, and a compiler that aligns a
/// local array to 16 bytes faults if the stack is not where it expects.
const STACK_TOP: u64 = 0x7F_EFF8;
const MESSAGE: &[u8] = b"hello from ring 3\n";

pub const SYS_WRITE: u64 = 1;
pub const SYS_EXIT: u64 = 60;

/// Places the built-in program in a process's window and jumps to it.
pub fn enter(space: &crate::arch::paging::Space) -> ! {
    unsafe {
        let code = program();
        // A page gets a frame when it is first touched, so every byte asks where
        // its own page is: the built-in program is small, but its message and
        // its stack may still cross a page.
        for (index, byte) in code.iter().enumerate() {
            let at = crate::arch::paging::physical(space, PROGRAM + index as u64);
            core::ptr::write_volatile(at as *mut u8, *byte);
        }
        for (index, byte) in MESSAGE.iter().enumerate() {
            let at = crate::arch::paging::physical(space, PROGRAM + (code.len() + index) as u64);
            core::ptr::write_volatile(at as *mut u8, *byte);
        }
        for index in 0..16 {
            let at = crate::arch::paging::physical(space, STACK_TOP + index);
            core::ptr::write_volatile(at as *mut u8, 0);
        }
    }
    enter_at(PROGRAM, STACK_TOP)
}

/// Jumps to `entry` in ring 3. Nothing is placed for the program: it is already
/// in memory, put there by the ELF loader.
pub fn enter_at(entry: u64, stack: u64) -> ! {
    unsafe {
        asm!(
            "push {ss}",
            "push {rsp}",
            "push {rflags}",
            "push {cs}",
            "push {rip}",
            // A program starts with no registers carried over from the one it
            // replaced: a fresh start gets whatever the boot left behind, and
            // an exec'd program must not look different.
            "xor eax, eax",
            "xor ebx, ebx",
            "xor ecx, ecx",
            "xor edx, edx",
            "xor esi, esi",
            "xor edi, edi",
            "xor ebp, ebp",
            "xor r8d, r8d",
            "xor r9d, r9d",
            "xor r10d, r10d",
            "xor r11d, r11d",
            "xor r12d, r12d",
            "xor r13d, r13d",
            "xor r14d, r14d",
            "xor r15d, r15d",
            "iretq",
            ss = in(reg) (crate::arch::gdt::USER_DATA | 3) as u64,
            rsp = in(reg) stack,
            rflags = in(reg) 0x202u64,
            cs = in(reg) (crate::arch::gdt::USER_CODE | 3) as u64,
            rip = in(reg) entry,
            options(noreturn)
        );
    }
}

/// The program: write(1, message, len), then exit(0). The message follows the
/// code, so it is written straight after it.
fn program() -> [u8; 64] {
    let mut code = [0x90u8; 64]; // nop, so unused bytes are harmless
    let message_at = PROGRAM + code.len() as u64;
    let mut at = 0;

    // mov eax, 1 (write)
    code[at] = 0xB8;
    code[at + 1..at + 5].copy_from_slice(&(SYS_WRITE as u32).to_le_bytes());
    at += 5;
    // mov edi, 1 (stdout)
    code[at] = 0xBF;
    code[at + 1..at + 5].copy_from_slice(&1u32.to_le_bytes());
    at += 5;
    // movabs rsi, message
    code[at] = 0x48;
    code[at + 1] = 0xBE;
    code[at + 2..at + 10].copy_from_slice(&message_at.to_le_bytes());
    at += 10;
    // mov edx, length
    code[at] = 0xBA;
    code[at + 1..at + 5].copy_from_slice(&(MESSAGE.len() as u32).to_le_bytes());
    at += 5;
    // int 0x80
    code[at] = 0xCD;
    code[at + 1] = 0x80;
    at += 2;
    // mov eax, 60 (exit)
    code[at] = 0xB8;
    code[at + 1..at + 5].copy_from_slice(&(SYS_EXIT as u32).to_le_bytes());
    at += 5;
    // xor edi, edi (status 0)
    code[at] = 0x31;
    code[at + 1] = 0xFF;
    at += 2;
    // int 0x80
    code[at] = 0xCD;
    code[at + 1] = 0x80;
    at += 2;
    // hlt, in case exit ever returns
    code[at] = 0xF4;

    code
}

// Linux programs do not call the kernel with `int 0x80`; they use the `syscall`
// instruction, which needs the system-call extensions enabled and the entry
// point and segment selectors set up in the MSRs.

const EFER: u32 = 0xC000_0080;
const STAR: u32 = 0xC000_0081;
const LSTAR: u32 = 0xC000_0082;
const FMASK: u32 = 0xC000_0084;

global_asm!(
    r#"
    .section .text
    .code64
    .globl syscall_entry
syscall_entry:
    movq %rsp, SAVED_USER_RSP(%rip)
    movq %rcx, SAVED_USER_RIP(%rip)
    movq %r11, SAVED_USER_RFLAGS(%rip)
    leaq __stack_top(%rip), %rsp
    andq $-16, %rsp
    /* The whole register set goes on the stack in the layout of the context
       the kernel keeps per process, so a fork can copy it and a wait can hand
       it back. The program's own values have to survive the call: Linux leaves
       every register alone except rax, rcx and r11. */
    pushq %r11
    pushq SAVED_USER_RSP(%rip)
    pushq %rcx
    pushq %r15
    pushq %r14
    pushq %r13
    pushq %r12
    pushq %r11
    pushq %r10
    pushq %r9
    pushq %r8
    pushq %rbp
    pushq %rdi
    pushq %rsi
    pushq %rdx
    pushq %rcx
    pushq %rbx
    pushq %rax
    movq %rsp, %rsi
    movq %rax, %rdi
    call syscall_fast
    ud2

    /* Back to a program, with the registers the kernel kept for it. The
       argument is a pointer to its context. */
    .globl resume_user
resume_user:
    pushq 128(%rdi)
    movq %rdi, %rax
    movq 120(%rax), %rcx
    movq 136(%rax), %r11
    movq 8(%rax), %rbx
    movq 24(%rax), %rdx
    movq 32(%rax), %rsi
    movq 48(%rax), %rbp
    movq 56(%rax), %r8
    movq 64(%rax), %r9
    movq 72(%rax), %r10
    movq 88(%rax), %r12
    movq 96(%rax), %r13
    movq 104(%rax), %r14
    movq 112(%rax), %r15
    movq 40(%rax), %rdi
    movq 0(%rax), %rax
    popq %rsp
    sysretq
    "#,
    options(att_syntax)
);

extern "C" {
    fn syscall_entry();
    pub fn resume_user(context: *const crate::arch::Context) -> !;
}

#[no_mangle]
static mut SAVED_USER_RSP: u64 = 0;
#[no_mangle]
static mut SAVED_USER_RIP: u64 = 0;
#[no_mangle]
static mut SAVED_USER_RFLAGS: u64 = 0;

/// Turns on the system-call instruction and points it at the entry stub.
pub fn init_syscall() {
    unsafe {
        let efer = rdmsr(EFER);
        wrmsr(EFER, efer | 1); // SCE: the syscall instruction is available
                               // STAR: on entry CS = 0x18, SS = 0x20; on return CS = 0x40, SS = 0x38.
        wrmsr(STAR, (0x30u64 << 48) | (0x18u64 << 32));
        wrmsr(LSTAR, syscall_entry as *const () as usize as u64);
        wrmsr(FMASK, 0x600); // clear IF and DF on entry
    }
}

/// The system call itself. Arguments follow the Linux convention: the number in
/// rax, then rdi, rsi, rdx. The context is the program's saved registers; the
/// result goes back in its rax, and the program is resumed with them.
#[no_mangle]
pub extern "C" fn syscall_fast(number: u64, context: *mut crate::arch::Context) {
    let context = unsafe { &mut *context };
    let result = crate::kernel::syscall::dispatch(number, context);
    context.rax = result;
    crate::kernel::process::save(context);
    resume_current(context)
}

/// Continues the program that is running now where the kernel left it, in
/// whatever space the caller has already switched to. The kernel stack in the
/// TSS still belongs to this process, because it is the one that came in.
///
/// Running *another* process is `sched::resume_at`, which gives it its own
/// kernel stack and thread pointer first; there is no other way to do it, so a
/// process cannot be started on the stack of the one that was interrupted.
pub fn resume_current(context: &crate::arch::Context) -> ! {
    unsafe { resume_user(context) }
}

/// Sets the base of the FS segment, which is where a program's thread pointer
/// lives: a static musl program asks for it with arch_prctl before it starts.
pub fn set_fs_base(base: u64) {
    unsafe {
        wrmsr(0xC000_0100, base);
    }
}

/// The base of the FS segment, as the machine has it.
pub fn fs_base() -> u64 {
    unsafe { rdmsr(0xC000_0100) }
}

unsafe fn rdmsr(msr: u32) -> u64 {
    let low: u32;
    let high: u32;
    unsafe {
        asm!("rdmsr", in("ecx") msr, out("eax") low, out("edx") high, options(nostack));
    }
    ((high as u64) << 32) | low as u64
}

unsafe fn wrmsr(msr: u32, value: u64) {
    unsafe {
        asm!(
            "wrmsr",
            in("ecx") msr,
            in("eax") value as u32,
            in("edx") (value >> 32) as u32,
            options(nostack, preserves_flags)
        );
    }
}
