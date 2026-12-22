#!/usr/bin/env python3
"""Turn the linked kernel ELF into a BIOS-bootable disk image.

The image is sector 0 (the 512-byte boot sector, linked at 0x7C00) followed by
the rest of the kernel, which the boot sector loads at 0x7E00. The image is
padded to the sectors the boot sector reads.
"""

import os
import struct
import sys

SECTORS = 1152
SECTOR = 512
BASE = 0x7C00
PT_LOAD = 1

# The filesystem sits after the sectors the boot sector loads, so the kernel has
# to read it off the disk with its own driver.
FS_LBA = 1153
FS_MAGIC = b"ZFS1"
NAME = 16
ENTRY = 48  # name, first sector, size, parent directory, kind, mode, uid, gid, spare
ROOT = 0xFFFFFFFF  # the parent of everything at the top
KIND_FILE = 0
KIND_DIRECTORY = 1
KIND_SYMLINK = 2
# Every entry carries a mode and an owner, the way an inode does on Linux
# (include/linux/fs.h, struct inode: i_mode, i_uid, i_gid). The files on the
# image belong to the one identity this system runs its programs as, which is
# the identity the kernel reports for a process: a file the image carries is
# readable and writable by it, and a program it carries can be run by it.
MODE_FILE = 0o100644
MODE_PROGRAM = 0o100755
MODE_DIRECTORY = 0o040755
MODE_SYMLINK = 0o120777
OWNER = 1000
GROUP = 1000
# The directory is six sectors: room for every entry the kernel can hold
# (MAX_FILES is 48: 8 + 48 * 48 = 2312 bytes, inside the 3072 of six sectors)
# and for the ones a session makes while it runs. The kernel keeps the same
# number in fs/mod.rs.
DIRECTORY_SECTORS = 6
DIRECTORY_BYTES = DIRECTORY_SECTORS * SECTOR
# Sectors after the last file that belong to no file, for files a program
# creates while the system is running.
SPARE_SECTORS = 64
FILES = [
    ("hello.txt", b"hello from ZangOS\n"),
    ("motd.txt", b"ZangOS 0.1 - read from the disk, not baked into the kernel\n"),
    ("scratch.txt", b""),
]
# A directory and a file inside it, so a path with a directory in it resolves,
# and a directory of links to the one multi-call binary, so a shell can find an
# applet by name the way it expects to.
DIRECTORIES = [
    ("docs", ROOT, [("readme.txt", b"docs/readme.txt: a file in a directory\n", KIND_FILE)]),
    (
        "bin",
        ROOT,
        [
            ("ls", b"/busybox", KIND_SYMLINK),
            ("cat", b"/busybox", KIND_SYMLINK),
            ("echo", b"/busybox", KIND_SYMLINK),
            ("mkdir", b"/busybox", KIND_SYMLINK),
            ("rmdir", b"/busybox", KIND_SYMLINK),
            ("rm", b"/busybox", KIND_SYMLINK),
            ("mv", b"/busybox", KIND_SYMLINK),
            ("wc", b"/busybox", KIND_SYMLINK),
            ("ln", b"/busybox", KIND_SYMLINK),
        ],
    ),
]


def add_filesystem(image: bytearray) -> int:
    """Appends the superblock and the file data at FS_LBA."""
    needed = FS_LBA * SECTOR
    if len(image) > needed:
        raise SystemExit(f"the kernel is {len(image)} bytes, the filesystem starts at {needed}")
    image.extend(b"\0" * (needed - len(image)))

    # One flat table, with each entry pointing at the directory it lives in.
    entries = [(name, contents, ROOT, KIND_FILE) for name, contents in FILES]
    for name, parent, children in DIRECTORIES:
        entries.append((name, b"", parent, KIND_DIRECTORY))
        here = len(entries) - 1
        for child, contents, kind in children:
            entries.append((child, contents, here, kind))
    if 8 + len(entries) * ENTRY > DIRECTORY_BYTES:
        raise SystemExit(f"{len(entries)} entries do not fit in the directory sector")

    directory = bytearray(DIRECTORY_BYTES)
    directory[0:4] = FS_MAGIC
    directory[4:8] = len(entries).to_bytes(4, "little")
    data_lba = FS_LBA + DIRECTORY_BYTES // SECTOR
    for index, (name, contents, parent, kind) in enumerate(entries):
        base = 8 + index * ENTRY
        encoded = name.encode()
        if len(encoded) >= NAME:
            raise SystemExit(f"{name}: the name does not fit in {NAME} bytes")
        directory[base : base + len(encoded)] = encoded
        if kind != KIND_DIRECTORY:
            directory[base + NAME : base + NAME + 4] = data_lba.to_bytes(4, "little")
            data_lba += max(1, -(-len(contents) // SECTOR))
        directory[base + NAME + 4 : base + NAME + 8] = len(contents).to_bytes(4, "little")
        directory[base + NAME + 8 : base + NAME + 12] = parent.to_bytes(4, "little")
        directory[base + NAME + 12 : base + NAME + 16] = kind.to_bytes(4, "little")
        if kind == KIND_DIRECTORY:
            mode = MODE_DIRECTORY
        elif kind == KIND_SYMLINK:
            mode = MODE_SYMLINK
        elif contents[:4] == b"\x7fELF":
            # A program is a file someone may run, so it carries the bit that
            # says so; a data file does not.
            mode = MODE_PROGRAM
        else:
            mode = MODE_FILE
        directory[base + NAME + 16 : base + NAME + 20] = mode.to_bytes(4, "little")
        directory[base + NAME + 20 : base + NAME + 24] = OWNER.to_bytes(4, "little")
        directory[base + NAME + 24 : base + NAME + 28] = GROUP.to_bytes(4, "little")

    image.extend(directory)
    for name, contents, _parent, kind in entries:
        if kind == KIND_DIRECTORY:
            continue
        image.extend(contents)
        sectors = max(1, -(-len(contents) // SECTOR))
        image.extend(b"\0" * (sectors * SECTOR - len(contents)))
    # Room to grow: sectors that belong to no file, so a program can create one
    # at run time. Without this the disk ends where the last file ends.
    image.extend(b"\0" * (SPARE_SECTORS * SECTOR))
    return len(entries)


def newest_source(root: str) -> float:
    newest = 0.0
    for folder, _directories, files in os.walk(root):
        if "/target" in folder or "/.git" in folder:
            continue
        for name in files:
            if name.endswith(".rs"):
                at = os.path.join(folder, name)
                newest = max(newest, os.path.getmtime(at))
    return newest


def main() -> int:
    if len(sys.argv) < 3:
        print("usage: mkimage.py <kernel.elf> <image> [linux binary ...]", file=sys.stderr)
        return 2
    elf_path, image_path = sys.argv[1], sys.argv[2]
    # A kernel binary older than its sources means the build did not happen, and
    # an image packed from it would be tested as if it were the new code.
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    newest = newest_source(root)
    if newest and os.path.getmtime(elf_path) < newest:
        print(
            f"{elf_path} is older than the sources it was built from: build the kernel first",
            file=sys.stderr,
        )
        return 1
    for path in sys.argv[3:]:
        name = os.path.basename(path).removesuffix("-linux")
        with open(path, "rb") as handle:
            FILES.append((name, handle.read()))
    elf = open(elf_path, "rb").read()
    if elf[:4] != b"\x7fELF" or elf[4] != 2:
        print(f"{elf_path}: not a 64-bit ELF", file=sys.stderr)
        return 1

    entry = struct.unpack_from("<Q", elf, 0x18)[0]
    phoff = struct.unpack_from("<Q", elf, 0x20)[0]
    phentsize = struct.unpack_from("<H", elf, 0x36)[0]
    phnum = struct.unpack_from("<H", elf, 0x38)[0]

    segments = []
    for index in range(phnum):
        offset = phoff + index * phentsize
        p_type, _flags, p_offset, _vaddr, p_paddr, p_filesz, _memsz, _align = struct.unpack_from(
            "<IIQQQQQQ", elf, offset
        )
        if p_type == PT_LOAD and p_filesz and p_paddr >= BASE:
            segments.append((p_paddr, p_offset, p_filesz))
    if not segments:
        print("no loadable segment at or above 0x7C00", file=sys.stderr)
        return 1

    image = bytearray()
    for paddr, offset, filesz in sorted(segments):
        start = paddr - BASE
        if len(image) < start:
            image.extend(b"\0" * (start - len(image)))
        end = start + filesz
        if len(image) < end:
            image.extend(b"\0" * (end - len(image)))
        image[start:end] = elf[offset : offset + filesz]

    if len(image) < SECTOR:
        print("kernel is shorter than the boot sector", file=sys.stderr)
        return 1
    if image[510:512] != b"\x55\xaa":
        print("boot sector does not end in 0xAA55", file=sys.stderr)
        return 1
    if len(image) > SECTORS * SECTOR:
        print(
            f"kernel is {len(image)} bytes, the boot sector loads only {SECTORS * SECTOR}",
            file=sys.stderr,
        )
        return 1

    # The boot sector reads SECTORS sectors starting at sector 2, so the file
    # has to hold the boot sector plus those sectors.
    total = (SECTORS + 1) * SECTOR
    image.extend(b"\0" * (total - len(image)))
    count = add_filesystem(image)
    with open(image_path, "wb") as handle:
        handle.write(image)
    # Read it back: the image has to carry this kernel, byte for byte, or every
    # test that boots it is a test of something else.
    written = open(image_path, "rb").read(total)
    if written != bytes(image[:total]):
        print(f"{image_path}: the kernel in the image is not the one just built", file=sys.stderr)
        return 1
    print(f"filesystem: {count} entries at sector {FS_LBA}")
    print(
        f"{image_path}: {len(image)} bytes, entry 0x{entry:04x}, "
        f"{len(segments)} segments, boot sector {image[510:512].hex()}, "
        f"image {len(image) // SECTOR} sectors"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
