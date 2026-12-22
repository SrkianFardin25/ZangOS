//! The superblock: where the filesystem starts on the disk, and the free space
//! it keeps track of.
//!
//! Linux keeps this in `linux-7.3.10/fs/super.c`; the file here is called
//! `superblock` because Rust reserves the name `super`.

use crate::drivers::ata::disk;
use crate::fs::inode::{get, File, COUNT, ENTRY_SIZE, FILES, NAME_SIZE};

pub(crate) const SUPERBLOCK_LBA: u32 = 1153;

/// The directory takes four sectors; the first one holds the magic and the
/// count, and the rest hold the entries.
pub(crate) const DIRECTORY_SECTORS: u32 = 6;

pub(crate) const MAGIC: &[u8; 4] = b"ZFS1";

pub const MAX_FILES: usize = 48;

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
            file.gid = u32::from_le_bytes([
                superblock[base + NAME_SIZE + 24],
                superblock[base + NAME_SIZE + 25],
                superblock[base + NAME_SIZE + 26],
                superblock[base + NAME_SIZE + 27],
            ]);
            let files = core::ptr::addr_of_mut!(FILES) as *mut File;
            files.add(index).write(file);
        }
        core::ptr::write(core::ptr::addr_of_mut!(COUNT), count);
    }
    Ok(count)
}

/// The first sector a file's data may live in.
pub(crate) fn data_start() -> u32 {
    SUPERBLOCK_LBA + DIRECTORY_SECTORS
}

/// The sectors a file's contents take up. An empty file still has one, so its
/// first byte has somewhere to go.
pub(crate) fn sectors_of(file: &File) -> u32 {
    let sector = disk::SECTOR_SIZE as u32;
    file.size.max(1).div_ceil(sector)
}

/// Whether a run of sectors is inside the disk and belongs to nobody else.
pub(crate) fn run_is_free(index: usize, start: u32, count: u32) -> bool {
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
pub(crate) fn find_run(index: usize, count: u32) -> Option<u32> {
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
pub(crate) fn reserve(index: usize, need: u32) -> Result<(), &'static str> {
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

/// Writes the directory sector back, so a changed size survives a reboot.
pub(crate) fn save_directory() -> Result<(), &'static str> {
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
        superblock[base + NAME_SIZE + 24..base + NAME_SIZE + 28]
            .copy_from_slice(&file.gid.to_le_bytes());
    }
    for sector_index in 0..DIRECTORY_SECTORS {
        let at = sector_index as usize * disk::SECTOR_SIZE;
        let mut sector = [0u8; disk::SECTOR_SIZE];
        sector.copy_from_slice(&superblock[at..at + disk::SECTOR_SIZE]);
        // A drive that is busy when it is asked says so once in a while. The
        // directory is the one thing that must not be lost, so it is written
        // again before it is called a failure.
        let mut attempts = 0;
        loop {
            match disk::write_sector(SUPERBLOCK_LBA + sector_index, &sector) {
                Ok(()) => break,
                Err(reason) => {
                    attempts += 1;
                    if attempts == 4 {
                        return Err(reason);
                    }
                }
            }
        }
    }
    Ok(())
}
