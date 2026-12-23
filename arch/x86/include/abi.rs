//! The Linux system-call ABI as this machine numbers it.
//!
//! The numbers and the registers the arguments arrive in are properties of the
//! machine's ABI, not of the kernel: another architecture supplies its own
//! table here, and `kernel/src/syscall.rs` asks for it through this module.

use super::context::Context;

pub const SYS_READ: u64 = 0;
pub const SYS_WRITE: u64 = 1;
pub const SYS_POLL: u64 = 7;
pub const SYS_PIPE: u64 = 22;
pub const SYS_PIPE2: u64 = 293;
pub const SYS_NANOSLEEP: u64 = 35;
pub const SYS_OPEN: u64 = 2;
pub const SYS_CLOSE: u64 = 3;
pub const SYS_FSTAT: u64 = 5;
pub const SYS_MMAP: u64 = 9;
/// Says which of a program's pages it may write (linux-7.3.10/arch/x86/entry/syscalls/syscall_64.tbl).
pub const SYS_MPROTECT: u64 = 10;
pub const SYS_LSEEK: u64 = 8;
pub const SYS_IOCTL: u64 = 16;
pub const SYS_DUP2: u64 = 33;
pub const SYS_UNAME: u64 = 63;
pub const SYS_GETUID: u64 = 102;
pub const SYS_SETUID: u64 = 105;
pub const SYS_SETGID: u64 = 106;
pub const SYS_SETEUID: u64 = 122;
pub const SYS_SETEGID: u64 = 123;
pub const SYS_GETGID: u64 = 104;
pub const SYS_GETEUID: u64 = 107;
pub const SYS_GETEGID: u64 = 108;
pub const SYS_RT_SIGACTION: u64 = 13;
pub const SYS_RT_SIGRETURN: u64 = 15;
pub const SYS_RT_SIGPROCMASK: u64 = 14;
pub const SYS_ARCH_PRCTL: u64 = 158;
pub const SYS_GETTID: u64 = 186;
pub const SYS_SET_TID_ADDRESS: u64 = 218;
pub const SYS_SET_ROBUST_LIST: u64 = 273;
pub const SYS_EXIT_GROUP: u64 = 231;
pub const SYS_BRK: u64 = 12;
pub const SYS_GETPID: u64 = 39;
pub const SYS_STAT: u64 = 4;
pub const SYS_LSTAT: u64 = 6;
pub const SYS_MUNMAP: u64 = 11;
pub const SYS_GETCWD: u64 = 79;
pub const SYS_CHDIR: u64 = 80;
pub const SYS_MKDIR: u64 = 83;
pub const SYS_RMDIR: u64 = 84;
pub const SYS_UNLINK: u64 = 87;
pub const SYS_SYMLINK: u64 = 88;
pub const SYS_READLINK: u64 = 89;
pub const SYS_RENAME: u64 = 82;
pub const SYS_RENAMEAT: u64 = 264;
pub const SYS_RENAMEAT2: u64 = 316;
pub const SYS_MKDIRAT: u64 = 258;
pub const SYS_UNLINKAT: u64 = 263;
pub const SYS_GETTIMEOFDAY: u64 = 96;
pub const SYS_NEWFSTATAT: u64 = 262;
pub const SYS_CLOCK_GETTIME: u64 = 228;
pub const SYS_OPENAT: u64 = 257;
pub const SYS_SENDFILE: u64 = 40;
pub const SYS_WRITEV: u64 = 20;
pub const SYS_FCNTL: u64 = 72;
pub const SYS_GETPPID: u64 = 110;
pub const SYS_KILL: u64 = 62;
pub const SYS_SETPGID: u64 = 109;
pub const SYS_GETPGRP: u64 = 111;
pub const SYS_GETPGID: u64 = 121;
pub const SYS_GETSID: u64 = 124;
pub const SYS_GETDENTS64: u64 = 217;
pub const SYS_FORK: u64 = 57;
pub const SYS_EXECVE: u64 = 59;
pub const SYS_EXIT: u64 = 60;

/// The arguments of a call, in the order this ABI passes them: the system-call
/// number is in rax and the six arguments follow in rdi, rsi, rdx, r10, r8, r9.
pub fn arguments(context: &Context) -> [u64; 6] {
    [
        context.rdi,
        context.rsi,
        context.rdx,
        context.r10,
        context.r8,
        context.r9,
    ]
}
