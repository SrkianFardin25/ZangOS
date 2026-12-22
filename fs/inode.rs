//! The entries of the filesystem: one per file, directory or link.
//!
//! Linux keeps this in `linux-7.3.10/fs/inode.c`: the in-memory record of an
//! entry, the directory lookups, and creating, removing and renaming.

use crate::drivers::ata::disk;
use crate::fs::superblock::{find_run, reserve, save_directory, DIRECTORY_SECTORS, MAX_FILES};

#[derive(Clone, Copy)]
pub struct File {
    pub(crate) name: [u8; NAME_SIZE],
    pub(crate) name_len: usize,
    pub lba: u32,
    pub size: u32,
    /// The directory this entry lives in; `ROOT` is the top.
    pub parent: u32,
    pub(crate) kind: u32,
}

impl File {
    pub(crate) const EMPTY: Self = Self {
        name: [0; NAME_SIZE],
        name_len: 0,
        lba: 0,
        size: 0,
        parent: ROOT,
        kind: 0,
    };

    pub fn is_dir(&self) -> bool {
        self.kind == KIND_DIRECTORY
    }

    pub fn is_link(&self) -> bool {
        self.kind == KIND_SYMLINK
    }

    pub fn name(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_len]).unwrap_or("?")
    }
}
pub(crate) static mut FILES: [File; MAX_FILES] = [File::EMPTY; MAX_FILES];

pub(crate) static mut COUNT: usize = 0;

pub(crate) const NAME_SIZE: usize = 16;

pub(crate) const ENTRY_SIZE: usize = 32;

/// The parent of an entry at the top of the tree.
pub(crate) const ROOT: u32 = u32::MAX;

/// The root itself has no entry of its own; a path that names only the root
/// resolves to this, and a directory listing reads it as the top.
pub const ROOT_INDEX: usize = usize::MAX;

pub const ROOT_ID: u32 = ROOT;

/// A directory entry's kind; a file is 0.
pub const KIND_DIRECTORY: u32 = 1;

/// A link: the entry's data is the path it stands for.
pub(crate) const KIND_SYMLINK: u32 = 2;

/// The largest program the loader can hold. A static busybox is around a
/// megabyte, so this is well above what the loader needed before.
pub(crate) const MAX_CONTENTS: usize = 4 * 1024 * 1024;

/// Finds an entry by path, walking one directory at a time.
pub fn resolve(path: &str) -> Option<usize> {
    resolve_in(path, ROOT)
}

/// Resolves a path as if it started in the directory `start`, which is what a
/// program's working directory means.
pub fn resolve_in(path: &str, start: u32) -> Option<usize> {
    let mut parent = start;
    let mut found = None;
    for part in path.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        // ".." is the directory above: a program that walks up out of a
        // directory ends up where it started from.
        if part == ".." {
            if parent == ROOT {
                continue;
            }
            let entry = get(parent as usize)?;
            parent = entry.parent;
            found = if parent == ROOT {
                None
            } else {
                Some(parent as usize)
            };
            continue;
        }
        let mut index = find_in(part, parent)?;
        // A link is not a place: what it names is.
        let mut hops = 0;
        while let Some(entry) = get(index) {
            if !entry.is_link() || hops == 4 {
                break;
            }
            hops += 1;
            let target = read_all(entry).ok()?;
            let target = core::str::from_utf8(target).ok()?;
            index = resolve(target)?;
        }
        parent = index as u32;
        found = Some(index);
    }
    // A path with no parts in it - "." or "" - is the directory it started in,
    // which is what a program means when it opens its own working directory.
    Some(found.unwrap_or(if parent == ROOT {
        ROOT_INDEX
    } else {
        parent as usize
    }))
}

/// Finds an entry by name at the top of the tree.
pub fn find(name: &str) -> Option<usize> {
    resolve(name)
}

/// Finds a name in one directory.
pub fn find_in(name: &str, parent: u32) -> Option<usize> {
    for index in 0..unsafe { COUNT } {
        let file = get(index)?;
        if file.parent == parent && file.name() == name {
            return Some(index);
        }
    }
    None
}

/// The full path of an entry, built by walking up to the top.
pub fn path(index: usize) -> &'static str {
    static mut BUFFER: [u8; 96] = [0; 96];
    let mut chain = [0usize; 8];
    let mut depth = 0;
    let mut at = index;
    loop {
        if depth == chain.len() {
            break;
        }
        chain[depth] = at;
        depth += 1;
        let Some(file) = get(at) else { break };
        if file.parent == ROOT {
            break;
        }
        at = file.parent as usize;
    }
    let buffer = unsafe { &mut *core::ptr::addr_of_mut!(BUFFER) };
    let mut written = 0;
    for step in (0..depth).rev() {
        let Some(file) = get(chain[step]) else {
            continue;
        };
        if step != depth - 1 && written < buffer.len() {
            buffer[written] = b'/';
            written += 1;
        }
        let name = file.name().as_bytes();
        let take = name.len().min(buffer.len() - written);
        buffer[written..written + take].copy_from_slice(&name[..take]);
        written += take;
    }
    core::str::from_utf8(&buffer[..written]).unwrap_or("?")
}

/// Writes the path of an entry, from the top, and returns how long it is.
pub fn path_of(index: usize, buffer: &mut [u8]) -> Option<usize> {
    let mut names: [&str; 8] = [""; 8];
    let mut depth = 0;
    let mut at = index;
    loop {
        let file = get(at)?;
        if depth == names.len() {
            return None;
        }
        names[depth] = file.name();
        depth += 1;
        if file.parent == ROOT {
            break;
        }
        at = file.parent as usize;
    }
    let mut written = 0;
    if depth == 0 {
        buffer[0] = b'/';
        written = 1;
    }
    for step in (0..depth).rev() {
        buffer[written] = b'/';
        written += 1;
        let name = names[step].as_bytes();
        let take = name.len().min(buffer.len() - written);
        buffer[written..written + take].copy_from_slice(&name[..take]);
        written += take;
    }
    Some(written)
}

/// Creates an entry in a directory, with one sector of space for its contents.
/// The directory is written to the disk, so the file is there after a reboot.
pub fn create(name: &str, parent: u32, kind: u32) -> Result<usize, &'static str> {
    if name.is_empty() || name.len() >= NAME_SIZE {
        return Err("the name does not fit");
    }
    if find_in(name, parent).is_some() {
        return Err("the name is taken");
    }
    let count = unsafe { COUNT };
    let room = disk::SECTOR_SIZE * DIRECTORY_SECTORS as usize;
    if count >= MAX_FILES || 8 + (count + 1) * ENTRY_SIZE > room {
        return Err("the directory is full");
    }
    let mut file = File::EMPTY;
    let bytes = name.as_bytes();
    file.name[..bytes.len()].copy_from_slice(bytes);
    file.name_len = bytes.len();
    file.lba = if kind == KIND_DIRECTORY {
        0
    } else {
        find_run(count, 1).ok_or("the disk is full")?
    };
    file.size = 0;
    file.parent = parent;
    file.kind = kind;
    unsafe {
        let files = core::ptr::addr_of_mut!(FILES) as *mut File;
        files.add(count).write(file);
        COUNT = count + 1;
    }
    save_directory()?;
    Ok(count)
}

/// Removes an entry. A directory that still has something in it is not removed,
/// the way every other system refuses it.
pub fn remove(index: usize) -> Result<(), &'static str> {
    let Some(file) = get(index) else {
        return Err("no such file");
    };
    if file.is_dir() {
        for at in 0..unsafe { COUNT } {
            if at != index && get(at).map(|entry| entry.parent) == Some(index as u32) {
                return Err("the directory is not empty");
            }
        }
    }
    let count = unsafe { COUNT };
    unsafe {
        let files = core::ptr::addr_of_mut!(FILES) as *mut File;
        for at in index..count - 1 {
            files.add(at).write(*files.add(at + 1));
        }
        COUNT = count - 1;
        // The directory is a list of entries whose parents are entry numbers, so
        // everything after the hole moves down by one.
        for at in 0..COUNT {
            let entry = files.add(at);
            if (*entry).parent != ROOT_ID && (*entry).parent > index as u32 {
                (*entry).parent -= 1;
            }
        }
    }
    save_directory()
}

/// Moves an entry to another name, and to another directory when the new name
/// is in one. The entry keeps its contents; only the directory entry changes.
pub fn rename(index: usize, name: &str, parent: u32) -> Result<(), &'static str> {
    if name.is_empty() || name.len() >= NAME_SIZE {
        return Err("the name does not fit");
    }
    let Some(file) = get(index) else {
        return Err("no such file");
    };
    if find_in(name, parent).is_some_and(|other| other != index) {
        return Err("the name is taken");
    }
    if file.is_dir() {
        // A directory cannot be moved inside itself: walking up from the new
        // home would then never reach the top.
        let mut at = parent;
        let mut steps = 0;
        while at != ROOT && steps < MAX_FILES {
            if at == index as u32 {
                return Err("a directory cannot go inside itself");
            }
            let Some(entry) = get(at as usize) else { break };
            at = entry.parent;
            steps += 1;
        }
    }
    let bytes = name.as_bytes();
    unsafe {
        let files = core::ptr::addr_of_mut!(FILES) as *mut File;
        let entry = files.add(index);
        let mut fresh = [0u8; NAME_SIZE];
        fresh[..bytes.len()].copy_from_slice(bytes);
        (*entry).name = fresh;
        (*entry).name_len = bytes.len();
        (*entry).parent = parent;
    }
    save_directory()
}

/// Makes a link: an entry whose contents are the path it stands for.
pub fn symlink(target: &str, name: &str, parent: u32) -> Result<usize, &'static str> {
    if target.is_empty() || target.len() >= disk::SECTOR_SIZE {
        return Err("the target does not fit");
    }
    let index = create(name, parent, KIND_SYMLINK)?;
    write(index, 0, target.as_bytes())?;
    Ok(index)
}

/// Empties a file, for a program that opens it to write it again.
pub fn truncate(index: usize) -> Result<(), &'static str> {
    let Some(file) = get(index) else {
        return Err("no such file");
    };
    if file.is_dir() {
        return Err("that is a directory");
    }
    unsafe {
        let files = core::ptr::addr_of_mut!(FILES) as *mut File;
        (*files.add(index)).size = 0;
    }
    save_directory()
}

/// How many entries the directory holds, all directories together.
pub fn count() -> usize {
    unsafe { COUNT }
}

pub fn get(index: usize) -> Option<&'static File> {
    unsafe {
        if index >= COUNT {
            return None;
        }
        Some(&*core::ptr::addr_of!(FILES[index]))
    }
}

/// Reads a file into a fixed buffer, for the program loader.
/// Reads part of a file into the caller's own memory, a sector at a time. The
/// caller keeps its own buffer, so a process that is stopped half way through a
/// read cannot have its bytes taken by another one.
pub fn read_at(file: &File, offset: usize, out: &mut [u8]) -> Result<(), &'static str> {
    let size = file.size as usize;
    if offset + out.len() > size {
        return Err("a read past the end of the file");
    }
    let mut done = 0;
    while done < out.len() {
        let at = offset + done;
        let sector = disk::read_sector(file.lba + (at / disk::SECTOR_SIZE) as u32)?;
        let within = at % disk::SECTOR_SIZE;
        let take = (out.len() - done).min(disk::SECTOR_SIZE - within);
        out[done..done + take].copy_from_slice(&sector[within..within + take]);
        done += take;
    }
    Ok(())
}

pub fn read_all(file: &File) -> Result<&'static [u8], &'static str> {
    static mut IMAGE: [u8; MAX_CONTENTS] = [0; MAX_CONTENTS];
    let size = file.size as usize;
    if size > MAX_CONTENTS {
        return Err("the file is larger than this kernel can hold");
    }
    let sectors = size.div_ceil(disk::SECTOR_SIZE);
    let mut written = 0;
    for index in 0..sectors {
        let sector = disk::read_sector(file.lba + index as u32)?;
        let take = (size - written).min(disk::SECTOR_SIZE);
        unsafe {
            let buffer = core::ptr::addr_of_mut!(IMAGE) as *mut u8;
            core::ptr::copy_nonoverlapping(sector.as_ptr(), buffer.add(written), take);
        }
        written += take;
    }
    let buffer = unsafe { &*core::ptr::addr_of!(IMAGE) };
    Ok(&buffer[..size])
}

/// Writes bytes into a file at `offset`, inside the sectors the file already
/// owns, and records the new size in the directory so it survives a reboot.
pub fn write(index: usize, offset: usize, bytes: &[u8]) -> Result<usize, &'static str> {
    // A write past the room the file has makes the file bigger: sectors are
    // found for it before a byte is written, so a full disk says so instead of
    // losing the end of the write.
    let sector = disk::SECTOR_SIZE;
    let need = (offset + bytes.len()).div_ceil(sector).max(1) as u32;
    reserve(index, need)?;
    let file = get(index).ok_or("no such file")?;
    let take = bytes.len();
    let mut written = 0;
    while written < take {
        let at = offset + written;
        let sector_index = at / disk::SECTOR_SIZE;
        let inside = at % disk::SECTOR_SIZE;
        let mut sector = disk::read_sector(file.lba + sector_index as u32)?;
        let room = (disk::SECTOR_SIZE - inside).min(take - written);
        sector[inside..inside + room].copy_from_slice(&bytes[written..written + room]);
        // A drive that is busy when it is asked to write says so once in a
        // while. That is not a full disk, so the write is tried again before it
        // is called a failure - a failed write here reads back as a shorter
        // file and looks like a lost byte rather than a busy drive.
        let mut attempts = 0;
        loop {
            match disk::write_sector(file.lba + sector_index as u32, &sector) {
                Ok(()) => break,
                Err(reason) => {
                    attempts += 1;
                    if attempts == 4 {
                        return Err(reason);
                    }
                }
            }
        }
        written += room;
    }
    let end = offset + written;
    if end > file.size as usize {
        unsafe {
            let files = core::ptr::addr_of_mut!(FILES) as *mut File;
            (*files.add(index)).size = end as u32;
        }
        save_directory()?;
    }
    Ok(written)
}

/// Reads a file's contents into a fixed buffer.
pub fn contents(file: &File) -> Result<&'static str, &'static str> {
    static mut BUFFER: [u8; MAX_CONTENTS] = [0; MAX_CONTENTS];
    let size = file.size as usize;
    if size > MAX_CONTENTS {
        return Err("the file is larger than this kernel can hold");
    }
    let sectors = size.div_ceil(disk::SECTOR_SIZE);
    let mut written = 0;
    for index in 0..sectors {
        let sector = disk::read_sector(file.lba + index as u32)?;
        let take = (size - written).min(disk::SECTOR_SIZE);
        unsafe {
            let buffer = core::ptr::addr_of_mut!(BUFFER) as *mut u8;
            core::ptr::copy_nonoverlapping(sector.as_ptr(), buffer.add(written), take);
        }
        written += take;
    }
    let buffer = unsafe { &*core::ptr::addr_of!(BUFFER) };
    core::str::from_utf8(&buffer[..size]).map_err(|_| "the file is not text")
}
