//! A small filesystem on the disk.
//!
//! The layout is deliberately small: one sector holding a superblock (magic
//! `ZFS1`, a file count, then one 24-byte entry per file) and the file data in
//! the sectors after it. The image builder writes it; the kernel reads it and
//! can write a file's sectors back.

use crate::disk;

const SUPERBLOCK_LBA: u32 = 201;
/// The directory takes six sectors; the first one holds the magic and the
/// count, and the rest hold the entries.
const DIRECTORY_SECTORS: u32 = 6;
const MAGIC: &[u8; 4] = b"ZFS1";
const NAME_SIZE: usize = 16;
const ENTRY_SIZE: usize = 40;
/// The parent of an entry at the top of the tree.
const ROOT: u32 = u32::MAX;
/// The root itself has no entry of its own; a path that names only the root
/// resolves to this, and a directory listing reads it as the top.
pub const ROOT_INDEX: usize = usize::MAX;
pub const ROOT_ID: u32 = ROOT;
/// A directory entry's kind; a file is 0.
pub const KIND_DIRECTORY: u32 = 1;
/// A link: the entry's data is the path it stands for.
const KIND_SYMLINK: u32 = 2;
pub const MAX_FILES: usize = 64;
/// The largest program the loader can hold. A static busybox is around a
/// megabyte, so this is well above what the loader needed before.
const MAX_CONTENTS: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy)]
pub struct File {
    name: [u8; NAME_SIZE],
    name_len: usize,
    pub lba: u32,
    pub size: u32,
    /// The directory this entry lives in; `ROOT` is the top.
    pub parent: u32,
    kind: u32,
    /// Who may read, write and run it, the way a Unix mode says it.
    pub mode: u32,
    /// The user that owns it. Everything is made by root, so it is 0 until a
    /// program says otherwise.
    pub uid: u32,
}

impl File {
    const EMPTY: Self = Self {
        name: [0; NAME_SIZE],
        name_len: 0,
        lba: 0,
        size: 0,
        parent: ROOT,
        kind: 0,
        mode: 0o644,
        uid: 0,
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

static mut FILES: [File; MAX_FILES] = [File::EMPTY; MAX_FILES];
static mut COUNT: usize = 0;

/// Reads the superblock and the directory. Returns how many files there are.
pub fn mount() -> Result<usize, &'static str> {
    let mut superblock = [0u8; disk::SECTOR_SIZE * DIRECTORY_SECTORS as usize];
    for index in 0..DIRECTORY_SECTORS {
        let sector = disk::read_sector(SUPERBLOCK_LBA + index)?;
        let at = index as usize * disk::SECTOR_SIZE;
        superblock[at..at + disk::SECTOR_SIZE].copy_from_slice(&sector);
    }
    if &superblock[0..4] != MAGIC {
        return Err("no filesystem on the disk");
    }
    let count =
        u32::from_le_bytes([superblock[4], superblock[5], superblock[6], superblock[7]]) as usize;
    if count > MAX_FILES {
        return Err("the directory is larger than this kernel can hold");
    }
    unsafe {
        for index in 0..count {
            let base = 8 + index * ENTRY_SIZE;
            let mut file = File::EMPTY;
            file.name
                .copy_from_slice(&superblock[base..base + NAME_SIZE]);
            file.name_len = file
                .name
                .iter()
                .position(|byte| *byte == 0)
                .unwrap_or(NAME_SIZE);
            file.lba = u32::from_le_bytes([
                superblock[base + NAME_SIZE],
                superblock[base + NAME_SIZE + 1],
                superblock[base + NAME_SIZE + 2],
                superblock[base + NAME_SIZE + 3],
            ]);
            file.size = u32::from_le_bytes([
                superblock[base + NAME_SIZE + 4],
                superblock[base + NAME_SIZE + 5],
                superblock[base + NAME_SIZE + 6],
                superblock[base + NAME_SIZE + 7],
            ]);
            file.parent = u32::from_le_bytes([
                superblock[base + NAME_SIZE + 8],
                superblock[base + NAME_SIZE + 9],
                superblock[base + NAME_SIZE + 10],
                superblock[base + NAME_SIZE + 11],
            ]);
            file.kind = u32::from_le_bytes([
                superblock[base + NAME_SIZE + 12],
                superblock[base + NAME_SIZE + 13],
                superblock[base + NAME_SIZE + 14],
                superblock[base + NAME_SIZE + 15],
            ]);
            file.mode = u32::from_le_bytes([
                superblock[base + NAME_SIZE + 16],
                superblock[base + NAME_SIZE + 17],
                superblock[base + NAME_SIZE + 18],
                superblock[base + NAME_SIZE + 19],
            ]);
            file.uid = u32::from_le_bytes([
                superblock[base + NAME_SIZE + 20],
                superblock[base + NAME_SIZE + 21],
                superblock[base + NAME_SIZE + 22],
                superblock[base + NAME_SIZE + 23],
            ]);
            let files = core::ptr::addr_of_mut!(FILES) as *mut File;
            files.add(index).write(file);
        }
        core::ptr::write(core::ptr::addr_of_mut!(COUNT), count);
    }
    Ok(count)
}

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

/// Finds an entry by name at the top of the tree.
pub fn find(name: &str) -> Option<usize> {
    resolve(name)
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

/// The sectors a file's contents take up. An empty file still has one, so its
/// first byte has somewhere to go.
fn sectors_of(file: &File) -> u32 {
    let sector = disk::SECTOR_SIZE as u32;
    file.size.max(1).div_ceil(sector)
}

/// The first sector a file's data may live in.
fn data_start() -> u32 {
    SUPERBLOCK_LBA + DIRECTORY_SECTORS
}

/// Whether a run of sectors is inside the disk and belongs to nobody else.
fn run_is_free(index: usize, start: u32, count: u32) -> bool {
    if start < data_start() {
        return false;
    }
    if let Some(total) = disk::sectors() {
        if start.saturating_add(count) > total {
            return false;
        }
    }
    for at in 0..unsafe { COUNT } {
        if at == index {
            continue;
        }
        let Some(other) = get(at) else { continue };
        if other.is_dir() {
            continue;
        }
        let begin = other.lba;
        let end = begin + sectors_of(other);
        if start < end && begin < start + count {
            return false;
        }
    }
    true
}

/// The first free run of `count` sectors, so a file that shrank leaves room the
/// next file can have.
fn find_run(index: usize, count: u32) -> Option<u32> {
    // A drive that will not say how big it is gets the benefit of the doubt:
    // the write itself says whether the sector is there.
    let total = disk::sectors().unwrap_or(data_start() + 4096);
    let mut start = data_start();
    while start.saturating_add(count) <= total {
        if run_is_free(index, start, count) {
            return Some(start);
        }
        start += 1;
    }
    None
}

/// Makes room for `need` sectors of a file's contents, moving them when the
/// sectors after them are taken. How much room a file has is worked out from
/// its size, so a file that is emptied gives its sectors back.
fn reserve(index: usize, need: u32) -> Result<(), &'static str> {
    let file = get(index).ok_or("no such file")?;
    if file.is_dir() {
        return Err("that is a directory");
    }
    let have = sectors_of(file);
    if have >= need && run_is_free(index, file.lba, need) {
        return Ok(());
    }
    let target = find_run(index, need).ok_or("the disk is full")?;
    // The contents move with the entry: the sectors are copied before the
    // directory says the file is there, so a failure leaves it where it was.
    for step in 0..have.min(need) {
        let sector = disk::read_sector(file.lba + step)?;
        disk::write_sector(target + step, &sector)?;
    }
    unsafe {
        let files = core::ptr::addr_of_mut!(FILES) as *mut File;
        (*files.add(index)).lba = target;
    }
    Ok(())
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
    file.mode = match kind {
        KIND_DIRECTORY => 0o755,
        KIND_SYMLINK => 0o777,
        _ => 0o644,
    };
    file.uid = 0;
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

/// Sets what a file's owner, its group and everyone else may do with it.
pub fn chmod(index: usize, mode: u32) -> Result<(), &'static str> {
    let Some(file) = get(index) else {
        return Err("no such file");
    };
    if file.is_dir() && index == ROOT_INDEX {
        return Err("no such file");
    }
    unsafe {
        let files = core::ptr::addr_of_mut!(FILES) as *mut File;
        (*files.add(index)).mode = mode & 0o7777;
    }
    save_directory()
}

/// Sets who owns a file.
pub fn chown(index: usize, uid: u32) -> Result<(), &'static str> {
    if get(index).is_none() {
        return Err("no such file");
    }
    unsafe {
        let files = core::ptr::addr_of_mut!(FILES) as *mut File;
        (*files.add(index)).uid = uid;
    }
    save_directory()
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

/// Writes the directory sector back, so a changed size survives a reboot.
fn save_directory() -> Result<(), &'static str> {
    let mut superblock = [0u8; disk::SECTOR_SIZE * DIRECTORY_SECTORS as usize];
    for sector_index in 0..DIRECTORY_SECTORS {
        let sector = disk::read_sector(SUPERBLOCK_LBA + sector_index)?;
        let at = sector_index as usize * disk::SECTOR_SIZE;
        superblock[at..at + disk::SECTOR_SIZE].copy_from_slice(&sector);
    }
    // The count comes first: a directory that gains an entry and does not say
    // how many it has loses that entry when the machine starts again.
    superblock[4..8].copy_from_slice(&(unsafe { COUNT } as u32).to_le_bytes());
    for index in 0..unsafe { COUNT } {
        let Some(file) = get(index) else { continue };
        let base = 8 + index * ENTRY_SIZE;
        // The whole entry is written, not only the parts that change when a
        // file grows: an entry that a program created has a name and a place on
        // the disk that the build never wrote.
        superblock[base..base + NAME_SIZE].fill(0);
        let name = file.name();
        superblock[base..base + name.len()].copy_from_slice(name.as_bytes());
        superblock[base + NAME_SIZE..base + NAME_SIZE + 4].copy_from_slice(&file.lba.to_le_bytes());
        superblock[base + NAME_SIZE + 4..base + NAME_SIZE + 8]
            .copy_from_slice(&file.size.to_le_bytes());
        superblock[base + NAME_SIZE + 8..base + NAME_SIZE + 12]
            .copy_from_slice(&file.parent.to_le_bytes());
        superblock[base + NAME_SIZE + 12..base + NAME_SIZE + 16]
            .copy_from_slice(&file.kind.to_le_bytes());
        superblock[base + NAME_SIZE + 16..base + NAME_SIZE + 20]
            .copy_from_slice(&file.mode.to_le_bytes());
        superblock[base + NAME_SIZE + 20..base + NAME_SIZE + 24]
            .copy_from_slice(&file.uid.to_le_bytes());
    }
    for sector_index in 0..DIRECTORY_SECTORS {
        let at = sector_index as usize * disk::SECTOR_SIZE;
        let mut sector = [0u8; disk::SECTOR_SIZE];
        sector.copy_from_slice(&superblock[at..at + disk::SECTOR_SIZE]);
        disk::write_sector(SUPERBLOCK_LBA + sector_index, &sector)?;
    }
    Ok(())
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
