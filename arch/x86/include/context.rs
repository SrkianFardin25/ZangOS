//! The registers the kernel saves when it takes the machine away from a
//! program, and puts back when the program runs again.

/// The registers a program comes back to. The layout matches the frame the
/// system-call entry stub builds and the one `resume_user` reads, so the
/// offsets in the assembly are the fields below in order.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Context {
    pub rax: u64,
    pub rbx: u64,
    pub rcx: u64,
    pub rdx: u64,
    pub rsi: u64,
    pub rdi: u64,
    pub rbp: u64,
    pub r8: u64,
    pub r9: u64,
    pub r10: u64,
    pub r11: u64,
    pub r12: u64,
    pub r13: u64,
    pub r14: u64,
    pub r15: u64,
    pub rip: u64,
    pub rsp: u64,
    pub rflags: u64,
}
