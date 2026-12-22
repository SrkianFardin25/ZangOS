//! The filesystem on the disk, and the programs loaded out of it.
//!
//! The loader for an ELF program is `binfmt_elf`, which is the name Linux gives
//! it in `fs/binfmt_elf.c`. The superblock and the entries are `superblock` and
//! `inode`, the names Linux gives them in `fs/super.c` and `fs/inode.c`.

pub mod binfmt_elf;
pub mod exec;
pub mod file;
pub mod fs_struct;
pub mod inode;
pub mod ioctl;
pub mod select;
pub mod superblock;

pub use inode::{
    contents, count, create, find, find_in, get, may, path, path_of, read_all, read_at, remove,
    rename, resolve, resolve_in, set_mode, set_owner, symlink, truncate, write, KIND_DIRECTORY,
    MAY_EXEC, MAY_READ, MAY_WRITE, ROOT_ID, ROOT_INDEX,
};
pub use superblock::mount;
