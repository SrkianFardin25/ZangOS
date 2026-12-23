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
/// The page a program's stack may not grow into. The stack starts just below
/// the heap and grows down; without a floor it grows over the program's own
/// text at `WINDOW`, and the process dies running what the stack left there
/// instead of dying at the edge of its stack. Linux keeps the same kind of
/// space below a stack: a gap it will not let another mapping take
/// (linux-7.3.10/mm/mmap.c:955, `stack_guard_gap`), and a stack that may not
/// grow past its limit (`expand_downwards`, mm/mmap.c:995).
pub const STACK_GUARD: u64 = 0x5F_F000;
pub const WINDOW_BYTES: u64 = 0x80_0000;
pub(crate) const WINDOW_SIZE: u64 = WINDOW_BYTES; // 8 MiB behind that address: the
                                                  // program, its heap and its mmap

const PRESENT: u64 = 0x1;
const WRITABLE: u64 = 0x2;
const USER: u64 = 0x4;
const LARGE: u64 = 0x80;
/// A page two address spaces share, and that has to be copied when one of them
/// writes to it. The hardware does not know this bit; the kernel keeps it.
const COW: u64 = 0x200;
/// Whether a page two spaces share was writable before it was shared. The copy
/// a writer gets keeps the protection the program asked for: a page made
/// read-only stays read-only in the copy.
const WAS_WRITABLE: u64 = 0x400;

/// How many page tables the window needs: one for every 2 MiB of it.
const WINDOW_TABLES: u64 = WINDOW_SIZE / 0x20_0000;

// A freed run of frames, kept as a list: the first word of the run is the next
// run, the second how many frames this one is. Without it a program that forks
// a hundred times runs the machine out of memory, because nothing ever came
// back.
use crate::mm::page_alloc::{drop_frame, frames, hold, owners, release, zero, FRAME_END, PAGE};
#[derive(Clone, Copy)]
pub struct Space {
    pub pml4: u64,
}

impl Space {
    /// The space a process has before it has one: no page table, no window.
    pub const NONE: Space = Space { pml4: 0 };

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
}

/// Builds an address space: the kernel mapped straight through, and one window
/// of its own for the program. None of the window's pages has a frame yet: a
/// page gets one when the program first touches it, so a copy that shares its
/// parent's pages costs its page tables and nothing else.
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
    Some(Space { pml4 })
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
    // The guard page below the stack is never mapped, so the instruction that
    // reaches it faults and the process ends there, with the fault address on
    // the guard instead of somewhere inside the program.
    if (STACK_GUARD..STACK_GUARD + PAGE).contains(&address) {
        return None;
    }
    let entry = space.entry(address)?;
    let value = unsafe { core::ptr::read_volatile(entry) };
    if value & PRESENT != 0 {
        return Some(value & !0xFFF);
    }
    let at = frames(1)?;
    unsafe {
        write(entry as u64, at | PRESENT | WRITABLE | USER | WAS_WRITABLE);
    }
    flush(address);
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
    let page = value & !0xFFF;
    zero(page, PAGE);
    unsafe {
        write(entry as u64, 0);
    }
    flush(address);
    drop_frame(page);
    true
}

/// The physical address behind a program address, for the kernel's own writes:
/// a page the program has not touched yet is mapped on the way, the same page a
/// fault would have mapped. A page the program wrote to after a fork lives in a
/// frame of its own, outside the window's run, so the page table is what says
/// where the bytes are.
pub fn physical(space: &Space, address: u64) -> u64 {
    // A page two processes share is copied before the kernel writes into it,
    // for the same reason a program's own write copies it: the other owner must
    // not see what this one wrote.
    if let Some(entry) = space.entry(address) {
        let value = unsafe { core::ptr::read_volatile(entry) };
        if value & COW != 0 {
            let _ = copy_on_write(space, address);
        }
    }
    let page = match mapped(space, address) {
        Some(page) => page,
        None => match map(space, address) {
            Some(page) => page,
            None => return 0,
        },
    };
    page + (address & (PAGE - 1))
}

/// Makes one page of a program's window writable or read-only. A page two
/// processes share is copied for this one first, the way a write would copy it:
/// making it writable here must not make it writable for the other owner too
/// (linux-7.3.10/mm/mprotect.c, `do_mprotect_pkey`, and the copy-on-write case
/// in `mm/memory.c:4417`, `do_wp_page`).
pub fn protect(space: &Space, address: u64, writable: bool) -> bool {
    let Some(entry) = space.entry(address) else {
        return false;
    };
    let value = unsafe { core::ptr::read_volatile(entry) };
    if value & PRESENT == 0 {
        return false;
    }
    if address >= crate::kernel::syscall::MMAP_START {
        crate::lib::print_line(&format_args!(
            "PROT: addr 0x{:x} entry 0x{:x} writable {}",
            address, value, writable
        ));
    }
    if writable {
        if value & COW != 0 && copy_on_write(space, address).is_none() {
            return false;
        }
        let value = unsafe { core::ptr::read_volatile(entry) };
        unsafe {
            write(entry as u64, value | WRITABLE | WAS_WRITABLE);
        }
    } else {
        unsafe {
            write(entry as u64, value & !WRITABLE & !WAS_WRITABLE);
        }
    }
    flush(address);
    true
}

/// Writes a word where a program asked for it. The four bytes may land on two
/// pages, and each page has a frame of its own, so each byte asks where its own
/// page is; going through the page table also means a page two processes share
/// is copied for the writer first.
pub fn write_word(space: &Space, address: u64, value: u64) {
    if !(WINDOW..WINDOW + WINDOW_BYTES).contains(&address) {
        return;
    }
    for byte in 0..4u64 {
        let at = physical(space, address + byte);
        if at == 0 {
            return;
        }
        unsafe {
            core::ptr::write_volatile(at as *mut u8, (value >> (byte * 8)) as u8);
        }
    }
}

/// Shares the pages a program has touched with a copy of it, and leaves the
/// rest unmapped: a page two processes share is made read-only in both, and the
/// one that writes to it gets a copy of its own then
/// (linux-7.3.10/mm/memory.c:1604, `copy_page_range`).
pub fn share_window(from: &Space, to: &Space) -> u64 {
    let mut shared = 0;
    let mut at = 0;
    while at < WINDOW_BYTES {
        let address = WINDOW + at;
        if let (Some(page), Some(source), Some(target)) = (
            mapped(from, address),
            from.entry(address),
            to.entry(address),
        ) {
            // A page that is already shared carries the answer in the bit that
            // remembers it, not in the one the hardware reads.
            let was_writable =
                unsafe { core::ptr::read_volatile(source) } & (WRITABLE | WAS_WRITABLE) != 0;
            let mut bits = page | PRESENT | USER | COW;
            if was_writable {
                bits |= WAS_WRITABLE;
            }
            if address >= crate::kernel::syscall::MMAP_START {
                crate::lib::print_line(&format_args!(
                    "SHARE: addr 0x{:x} parent 0x{:x} child 0x{:x} was_writable {}",
                    address,
                    unsafe { core::ptr::read_volatile(source) },
                    bits,
                    was_writable
                ));
            }
            unsafe {
                write(source as u64, bits);
                write(target as u64, bits);
            }
            // The parent is the space the machine is running in, and it may
            // still remember this page as writable.
            flush(address);
            hold(page);
            shared += 1;
        }
        at += PAGE;
    }
    shared
}

/// A write to a page two address spaces share. The writer gets a page of its
/// own, unless it is the last owner left, in which case the page is simply made
/// writable again: there is nobody to share it with any more
/// (linux-7.3.10/mm/memory.c:4417, `do_wp_page`, and its `wp_page_reuse`).
/// Returns whether a page was copied.
pub fn copy_on_write(space: &Space, address: u64) -> Option<bool> {
    let entry = space.entry(address)?;
    let value = unsafe { core::ptr::read_volatile(entry) };
    if value & PRESENT == 0 || value & COW == 0 {
        return None;
    }
    let page = value & !0xFFF;
    let was_writable = value & WAS_WRITABLE != 0;
    if address >= crate::kernel::syscall::MMAP_START {
        crate::lib::print_line(&format_args!(
            "COWDBG: addr 0x{:x} entry 0x{:x} was_writable {} owners {}",
            address,
            value,
            was_writable,
            owners(page)
        ));
    }
    if owners(page) <= 1 {
        let mut again = page | PRESENT | USER;
        if was_writable {
            again |= WRITABLE | WAS_WRITABLE;
        }
        unsafe {
            write(entry as u64, again);
        }
        flush(address);
        // The log line is for the memory a program asks for, its heap and its
        // mmap region: a copy of the stack, which every fork takes as soon as
        // it runs, would fill the log and tell nobody anything.
        // The log line is for the memory a program asks for, its heap and its
        // mmap region: a copy of the stack, which every fork takes as soon as
        // it runs, would fill the log and tell nobody anything.
        if address >= crate::kernel::syscall::MMAP_START {
            crate::lib::print_line(&format_args!("COW: page 0x{:x} reused", address));
        }
        return Some(false);
    }
    let fresh = frames(1)?;
    let mut offset = 0;
    while offset < PAGE {
        let word = unsafe { core::ptr::read_volatile((page + offset) as *const u64) };
        unsafe {
            core::ptr::write_volatile((fresh + offset) as *mut u64, word);
        }
        offset += 8;
    }
    let mut copy = fresh | PRESENT | USER;
    if was_writable {
        copy |= WRITABLE | WAS_WRITABLE;
    }
    unsafe {
        write(entry as u64, copy);
    }
    flush(address);
    // EXPERIMENT: reload the whole table as well as the one page, to see
    // whether the translation the retry uses is the stale one.
    unsafe {
        let mut current: u64;
        core::arch::asm!("mov {}, cr3", out(reg) current, options(nostack, preserves_flags));
        core::arch::asm!("mov cr3, {}", in(reg) current, options(nostack, preserves_flags));
    }
    drop_frame(page);
    if address >= crate::kernel::syscall::MMAP_START {
        crate::lib::print_line(&format_args!("COW: page 0x{:x} copied", address));
    }
    Some(true)
}

/// Gives a whole address space back: its window, its page tables and the page
/// table run.
pub fn destroy(space: Space) {
    // Every page the program has mapped owns a frame of its own, and a frame
    // another address space also holds stays until the last owner lets go.
    let mut at = 0;
    while at < WINDOW_BYTES {
        if let Some(page) = mapped(&space, WINDOW + at) {
            drop_frame(page);
        }
        at += PAGE;
    }
    let pd = space.pml4 + 2 * PAGE;
    for slot in 0..WINDOW_TABLES {
        let entry = unsafe {
            core::ptr::read_volatile((pd + (WINDOW / 0x20_0000 + slot) * 8) as *const u64)
        };
        release(entry & !0xFFF, 1);
    }
    release(space.pml4, 3);
}

/// Drops what the machine remembers about one page, so the next touch reads the
/// page table again. Without it a page whose entry has just changed keeps
/// behaving the way it did: a process would write through an entry that now says
/// read-only, and the copy it should have made would never happen.
fn flush(address: u64) {
    unsafe {
        core::arch::asm!("invlpg [{0}]", in(reg) address, options(nostack, preserves_flags));
    }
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
