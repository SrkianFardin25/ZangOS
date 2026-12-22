//! Per-process address spaces.
//!
//! The kernel keeps its own identity mapping: the first 64 MiB of physical
//! memory is mapped straight through, so the kernel can touch page tables and
//! a program's memory by address. A process gets a window of its own, mapped at
//! the address its program was linked at, which is why two programs can both
//! think they live at 4 MiB.

pub const WINDOW: u64 = 0x40_0000; // where a program is linked
pub const WINDOW_BYTES: u64 = 0x80_0000;
pub(crate) const WINDOW_SIZE: u64 = WINDOW_BYTES; // 8 MiB behind that address: the
                                                  // program, its heap and its mmap
                                                  // Frames start above the kernel and are allocated a whole window at a time, so
                                                  // a window never lands inside the 4-12 MiB range a program occupies: the kernel
                                                  // can still reach a window's memory by its physical address, which is what the
                                                  // loader copies through.
                                                  // 24 MiB: above the kernel and its stack
                                                  // 120 MiB of the 128 MiB the machine has

const PRESENT: u64 = 0x1;
const WRITABLE: u64 = 0x2;
const USER: u64 = 0x4;
const LARGE: u64 = 0x80;

// A freed run of frames, kept as a list: the first word of the run is the next
// run, the second how many frames this one is. Without it a program that forks
// a hundred times runs the machine out of memory, because nothing ever came
use crate::mm::page_alloc::{frames, release, FRAME_END, PAGE};
// back.
#[derive(Clone, Copy)]
pub struct Space {
    pub pml4: u64,
    pub window: u64,
}

/// Builds an address space: the kernel mapped straight through, and one window
/// of real memory for the program.
pub fn create() -> Option<Space> {
    // The three tables sit in one run so the whole space can be given back.
    let tables = frames(3)?;
    let pml4 = tables;
    let pdpt = tables + PAGE;
    let pd = tables + 2 * PAGE;
    let Some(window) = frames(WINDOW_SIZE / PAGE) else {
        release(tables, 3);
        return None;
    };
    unsafe {
        // The user bit has to be set at every level of the walk, not only on
        // the page the program touches.
        write(pml4, pdpt | PRESENT | WRITABLE | USER);
        write(pdpt, pd | PRESENT | WRITABLE | USER);
        // The kernel reaches frames by their own address, so the identity map
        // has to cover every frame the allocator hands out.
        for index in 0..(FRAME_END / 0x20_0000) {
            write(
                pd + index * 8,
                (index * 0x20_0000) | PRESENT | WRITABLE | LARGE,
            );
        }
        // The window replaces the identity-mapped pages that cover the
        // program, its heap and its mmap region.
        let first = WINDOW / 0x20_0000;
        for slot in first..first + WINDOW_SIZE / 0x20_0000 {
            write(
                pd + slot * 8,
                (window + (slot - first) * 0x20_0000) | PRESENT | WRITABLE | USER | LARGE,
            );
        }
    }
    Some(Space { pml4, window })
}

/// Switches the machine to an address space.
pub fn enter(space: &Space) {
    unsafe {
        core::arch::asm!("mov cr3, {0}", in(reg) space.pml4, options(nostack, preserves_flags));
    }
}

/// Whether a program's buffer is memory the program owns: every byte from
/// `address` to `address + size` has to be inside its window. Linux asks the
/// same question before it copies anything for a program, and refuses the whole
/// range unless both ends are below the user limit
/// (linux-7.3.10/include/asm-generic/access_ok.h:35-36). A length that would
/// carry the end past the address space is not inside anything, and neither is
/// a range that starts below the window: that memory is the kernel's.
pub fn access_ok(address: u64, size: u64) -> bool {
    if size == 0 {
        return true;
    }
    let end = WINDOW + WINDOW_BYTES;
    size <= WINDOW_BYTES && address >= WINDOW && address <= end - size
}

/// The physical address behind a program address, for the loader.
pub fn physical(space: &Space, address: u64) -> u64 {
    // An address below the program is not the program's memory: saying so with
    // the base of the window keeps a stale or wrong address from turning into a
    // write somewhere else in the machine.
    space.window + address.saturating_sub(WINDOW)
}

/// Gives a whole address space back: its window and its page tables.
pub fn destroy(space: Space) {
    release(space.window, WINDOW_SIZE / PAGE);
    release(space.pml4, 3);
}

unsafe fn write(at: u64, value: u64) {
    unsafe {
        core::ptr::write_volatile(at as *mut u64, value);
    }
}

/// One page table: 512 entries of 8 bytes, on a page of its own.
#[repr(C, align(4096))]
pub struct PageTable(pub [u64; 512]);

/// The tables the boot code in `boot.s` switches to before any Rust runs. They
/// map the kernel straight through and the window a program lives in; the
/// names are the ones the assembly loads.
#[no_mangle]
pub static mut PML4: PageTable = PageTable([0; 512]);
#[no_mangle]
pub static mut PDPT: PageTable = PageTable([0; 512]);
#[no_mangle]
pub static mut PD: PageTable = PageTable([0; 512]);
