//! The directory a program is in, the thread pointer it set, and the files it
//! has open.
//!
//! Linux keeps this in `linux-7.3.10/fs/fs_struct.c` (`cwd`, `fs_base` through
//! `arch_prctl`) and `fs/file.c` (the descriptor table).

use crate::kernel::process::{entry, running};

/// The thread pointer of the running process.
pub fn fs_base() -> u64 {
    unsafe { (*entry(running())).fs_base }
}

/// The directory the running process is working in.
pub fn cwd() -> u32 {
    unsafe { (*entry(running())).cwd }
}

pub fn set_cwd(at: u32) {
    unsafe {
        (*entry(running())).cwd = at;
    }
}

/// Remembers the thread pointer of the running process, so it survives a
/// switch to another one.
pub fn set_fs_base(base: u64) {
    unsafe {
        (*entry(running())).fs_base = base;
    }
    crate::arch::usermode::set_fs_base(base);
}

/// The running process's open files.
pub fn fds() -> *mut crate::kernel::syscall::OpenFile {
    unsafe { (*entry(running())).fds.as_mut_ptr() }
}
