//! Running a program.
//!
//! Linux keeps this in `linux-7.3.10/fs/exec.c`: `execve` builds the new
//! program's image in its own address space and starts it, and the heap and the
//! memory the old program asked for are given back.

#[allow(unused_imports)]
use crate::kernel::syscall::{
    c_string, resolve_path, EACCES, EIO, ENOENT, ENOEXEC, ENOMEM, HEAP_START, MMAP_END, MMAP_START,
};

/// Replaces the running program with the one at `path`, and enters it. This
/// does not return: the old program is gone.
pub(crate) fn execve(path: *const u8, length: usize, argv: u64) -> u64 {
    // The name lives in the program's memory, which the new program overwrites,
    // so it is copied out before the load.
    let mut buffer = [0u8; 64];
    let length = length.min(63);
    unsafe {
        core::ptr::copy_nonoverlapping(path, buffer.as_mut_ptr(), length);
    }
    let name = core::str::from_utf8(&buffer[..length]).unwrap_or("");
    let full = name;
    let name = name.strip_prefix('/').unwrap_or(name);
    // The arguments live in the same memory, so they are copied out first too.
    let mut arguments = [[0u8; 64]; 8];
    let mut count = 0;
    while count < arguments.len() && argv != 0 {
        let pointer =
            unsafe { core::ptr::read_unaligned((argv + (count as u64) * 8) as *const u64) };
        if pointer == 0 {
            break;
        }
        let (bytes, length) = c_string(pointer as *const u8);
        let take = length.min(63);
        arguments[count][..take].copy_from_slice(&bytes[..take]);
        count += 1;
    }
    let Some(index) = resolve_path(full) else {
        crate::lib::print_line(&format_args!("EXEC: no program called {}", full));
        return ENOENT as u64;
    };
    // A program may only run a file whose mode says it can be run, the check
    // Linux makes before it reads the first byte of the image
    // (linux-7.3.10/fs/exec.c, `do_open_execat`: `inode_permission(...,
    // MAY_EXEC)`).
    if !crate::fs::may(
        index,
        crate::fs::MAY_EXEC,
        crate::kernel::process::uid(),
        crate::kernel::process::gid(),
    ) {
        crate::lib::print_line(&format_args!(
            "EXEC: {} is not a program this user may run",
            full
        ));
        return crate::kernel::syscall::EACCES as u64;
    }
    let mut list: [&str; 8] = [""; 8];
    for (slot, argument) in arguments.iter().take(count).enumerate() {
        list[slot] = core::str::from_utf8(argument).unwrap_or("");
    }
    let args: &[&str] = &list[..count.max(1)];
    // The new image is built in a space of its own: if anything goes wrong the
    // program that called execve keeps the memory it had, instead of running on
    // in a half-written window.
    let Some(fresh) = crate::arch::paging::create() else {
        return ENOMEM as u64;
    };
    match crate::fs::binfmt_elf::load(index, &fresh) {
        Ok(loaded) => {
            let old = crate::kernel::process::replace_space(fresh);
            crate::arch::paging::enter(&fresh);
            crate::arch::paging::destroy(old);
            reset();
            // The old program's thread pointer points into memory the new
            // program has just overwritten. A new program starts with none and
            // sets its own, which is what a fresh start looks like.
            crate::arch::usermode::set_fs_base(0);
            let space = crate::kernel::process::space();
            let stack = crate::fs::binfmt_elf::build(
                Some(&space),
                &crate::fs::binfmt_elf::Start {
                    entry: loaded.entry,
                    phdr: loaded.phdr,
                    phentsize: loaded.phentsize,
                    phnum: loaded.phnum,
                    name,
                },
                args,
            );
            crate::lib::print_line(&format_args!(
                "EXEC: {} at entry 0x{:x}, stack 0x{:x}, {} argument(s)",
                name, loaded.entry, stack, count
            ));
            crate::arch::usermode::enter_at(loaded.entry, stack)
        }
        Err(reason) => {
            crate::arch::paging::destroy(fresh);
            crate::lib::print_line(&format_args!("EXEC: {}", reason));
            // The reason decides what the caller is told: a file that is not a
            // program is not the same as a disk that could not be read, and
            // neither of them is "not found".
            let code = match reason {
                "no such file" => ENOENT,
                "a read past the end of the file" => EIO,
                _ => ENOEXEC,
            };
            code as u64
        }
    }
}

/// A new program starts with an empty heap and no memory it asked for. Its
/// open files stay open across the exec, the way they do on Linux: a shell that
/// opens a file and puts it on descriptor 1 before running a command expects
/// the command to write into that file, not into the terminal.
pub(crate) fn reset() {
    crate::kernel::process::set_heap_top(HEAP_START);
    crate::kernel::process::set_mmap_top(MMAP_START);
    // A program is promised that the memory it asks for is zero. The heap and
    // the mmap region were the old program's, and it wrote in them, so they are
    // cleared before the new program can ask.
    let space = crate::kernel::process::space();
    let heap = crate::arch::paging::physical(&space, HEAP_START) as *mut u8;
    unsafe {
        core::ptr::write_bytes(heap, 0, (MMAP_END - HEAP_START) as usize);
    }
}
