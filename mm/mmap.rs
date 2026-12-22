//! Where a program's heap ends and where the memory it asked for starts.
//!
//! Linux keeps this in `linux-7.3.10/mm/mmap.c`: the heap break and the mmap
//! region are the two ends of what a program may grow into.

use crate::kernel::process::{entry, running};

/// Where the running process's heap is up to.
pub fn heap_top() -> u64 {
    unsafe { (*entry(running())).heap_top }
}

pub fn set_heap_top(at: u64) {
    unsafe {
        (*entry(running())).heap_top = at;
    }
}

/// Where the running process's mapped memory is up to.
pub fn mmap_top() -> u64 {
    unsafe { (*entry(running())).mmap_top }
}

pub fn set_mmap_top(at: u64) {
    unsafe {
        (*entry(running())).mmap_top = at;
    }
}
