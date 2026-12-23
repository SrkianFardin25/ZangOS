//! Per-process address spaces.
//!
//! The kernel keeps its own identity mapping: the first 64 MiB of physical
//! memory is mapped straight through, so the kernel can touch page tables and
//! a program's memory by address. A process gets a window of its own, mapped at
//! the address its program was linked at, which is why two programs can both
//! think they live at 4 MiB.
//!
//! The window's frames are taken in one run, so the kernel can reach any page of
//! it by its physical address, but the pages themselves are not mapped until a
//! program touches one: the page tables for the window start empty, and a touch
//! faults the page in (linux-7.3.10/mm/memory.c:5481, `do_anonymous_page`).

pub const WINDOW: u64 = 0x40_0000; // where a program is linked
pub const WINDOW_BYTES: u64 = 0x80_0000;
pub(crate) const WINDOW_SIZE: u64 = WINDOW_BYTES; // 8 MiB behind that address: the
                                                  // program, its heap and its mmap

const PRESENT: u64 = 0x1;
const WRITABLE: u64 = 0x2;
const USER: u64 = 0x4;
const LARGE: u64 = 0x80;

/// How many page tables the window needs: one for every 2 MiB of it.
const WINDOW_TABLES: u64 = WINDOW_SIZE / 0x20_0000;

// A freed run of frames, kept as a list: the first word of the run is the next
// run, the second how many frames this one is. Without it a program that forks
// a hundred times runs the machine out of memory, because nothing ever came
// back.
use crate::mm::page_alloc::{frames, release, zero, FRAME_END, PAGE};
#[derive(Clone, Copy)]
pub struct Space {
    pub pml4: u64,
    window: u64,
}

impl Space {
    /// The space a process has before it has one: no page table, no window.
    pub const NONE: Space = Space { pml4: 0, window: 0 };

    /// The page table that holds the page an address lives on.
    fn table(&self, address: u64) -> Option<u64> {
        if !(WINDOW..WINDOW + WINDOW_BYTES).contains(&address) {
            return None;
        }
        let slot = (address - WINDOW) / 0x20_0000;
        let pd = self.pml4 + 2 * PAGE;
        let entry = unsafe {
            core::ptr::read_volatile((pd + (WINDOW / 0x20_0000 + slot) * 8) as *const u64)
        };
        Some(entry & !0xFFF)
    }

    /// The entry for one page of the window.
    fn entry(&self, address: u64) -> Option<*mut u64> {
        let table = self.table(address)?;
        let index = ((address - WINDOW) % 0x20_0000) / PAGE;
        Some((table + index * 8) as *mut u64)
    }

    /// Where one page of the window sits in physical memory. The frames of a
    /// window are one run, so this is the same arithmetic the identity map
    /// uses.
    fn page_at(&self, address: u64) -> u64 {
        self.window + (address - WINDOW) / PAGE * PAGE
    }
}

/// Builds an address space: the kernel mapped straight through, and one window
/// of real memory for the program, with none of the window's pages mapped yet.
pub fn create() -> Option<Space> {
    // The three tables sit in one run so the whole space can be given back.
    let tables = frames(3)?;
    let pml4 = tables;
    let pdpt = tables + PAGE;
    let pd = tables + 2 * PAGE;
    let mut window_tables = [0u64; WINDOW_TABLES as usize];
    for slot in 0..window_tables.len() {
        match frames(1) {
            Some(at) => window_tables[slot] = at,
            None => {
                for taken in window_tables[..slot].iter() {
                    release(*taken, 1);
                }
                release(tables, 3);
                return None;
            }
        }
    }
    let Some(window) = frames(WINDOW_SIZE / PAGE) else {
        for taken in window_tables.iter() {
            release(*taken, 1);
        }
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
        // The window replaces the identity-mapped pages that cover the program,
        // its heap and its mmap region. Its own page tables start empty: a page
        // is mapped when a program touches it.
        let first = WINDOW / 0x20_0000;
        for slot in 0..WINDOW_TABLES {
            write(
                pd + (first + slot) * 8,
                window_tables[slot as usize] | PRESENT | WRITABLE | USER,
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

/// Whether a program has touched a page, and where it is.
pub fn mapped(space: &Space, address: u64) -> Option<u64> {
    let entry = space.entry(address)?;
    let value = unsafe { core::ptr::read_volatile(entry) };
    if value & PRESENT == 0 {
        return None;
    }
    Some(value & !0xFFF)
}

/// Maps the page a program touched, and returns where it now is. A page that is
/// already mapped is left as it is.
pub fn map(space: &Space, address: u64) -> Option<u64> {
    let entry = space.entry(address)?;
    let value = unsafe { core::ptr::read_volatile(entry) };
    if value & PRESENT != 0 {
        return Some(value & !0xFFF);
    }
    let at = space.page_at(address);
    unsafe {
        write(entry as u64, at | PRESENT | WRITABLE | USER);
    }
    Some(at)
}

/// Takes a page back out of a program's address space. The page is wiped before
/// it goes, so a mapping that lands there later never starts out holding what
/// the last one wrote.
pub fn unmap(space: &Space, address: u64) -> bool {
    let Some(entry) = space.entry(address) else {
        return false;
    };
    let value = unsafe { core::ptr::read_volatile(entry) };
    if value & PRESENT == 0 {
        return false;
    }
    zero(space.page_at(address), PAGE);
    unsafe {
        write(entry as u64, 0);
    }
    true
}

/// The physical address behind a program address, for the kernel's own writes:
/// a page the program has not touched yet is mapped on the way, the same page a
/// fault would have mapped.
pub fn physical(space: &Space, address: u64) -> u64 {
    let _ = map(space, address);
    space.window + address.saturating_sub(WINDOW)
}

/// Maps every page a range touches. The kernel writes a program's memory by its
/// physical address, so a write that crosses a page boundary has to find the
/// next page mapped too.
pub fn map_range(space: &Space, address: u64, size: u64) {
    if size == 0 {
        return;
    }
    let mut at = address & !(PAGE - 1);
    let end = address + size;
    while at < end {
        let _ = map(space, at);
        at += PAGE;
    }
}

/// Copies the pages a program has touched into another address space, and
/// leaves the rest unmapped: the copy faults a page in when it touches one, the
/// way the original did (linux-7.3.10/mm/memory.c:1604, `copy_page_range`).
pub fn copy_window(from: &Space, to: &Space) {
    let mut at = 0;
    while at < WINDOW_BYTES {
        let address = WINDOW + at;
        if let Some(page) = mapped(from, address) {
            let target = to.page_at(address);
            let mut offset = 0;
            while offset < PAGE {
                let value = unsafe { core::ptr::read_volatile((page + offset) as *const u64) };
                unsafe {
                    core::ptr::write_volatile((target + offset) as *mut u64, value);
                }
                offset += 8;
            }
            if let Some(entry) = to.entry(address) {
                unsafe {
                    write(entry as u64, target | PRESENT | WRITABLE | USER);
                }
            }
        }
        at += PAGE;
    }
}

/// Gives a whole address space back: its window, its page tables and the page
/// table run.
pub fn destroy(space: Space) {
    let pd = space.pml4 + 2 * PAGE;
    for slot in 0..WINDOW_TABLES {
        let entry = unsafe {
            core::ptr::read_volatile((pd + (WINDOW / 0x20_0000 + slot) * 8) as *const u64)
        };
        release(entry & !0xFFF, 1);
    }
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
