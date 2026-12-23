# Where code goes

The tree follows Linux 7.3.10's arrangement, folder by folder and file by file.
The point is not to look like Linux; it is that anyone who knows Linux can find
a piece of this kernel without asking. These are the rules, and the checks that
hold them.

## 1. A new file goes where Linux keeps that job

Find the Linux file that does the same job in `linux-7.3.10/`, and put ours in
that folder with that name. Not a folder that sounds right: the one the job
lives in.

The line discipline is `drivers/tty/n_tty.c`, so ours is `drivers/tty/n_tty.rs`.
Building the first user stack is `create_elf_tables` in `fs/binfmt_elf.c`, so it
lives in `fs/binfmt_elf.rs`, not under `arch/`.

A folder is created when code is going into it. A folder with a README and no
code is a placeholder, and placeholders are what this rule exists to stop; the
two exceptions are the kernel and arch passes, where the folder was asked for
explicitly.

## 2. The file name is Linux's name, unless Rust refuses it

Take Linux's name, minus the `.c`. Where Rust reserves the word, add the
smallest honest suffix and say why in the header:

- `fs/super.c` becomes `fs/superblock.rs`, because `super` cannot be a module
  name (`pub mod r#super;` is rejected: "`super` cannot be a raw identifier").
- `drivers/tty/serial/8250/8250_port.c` becomes `drivers/tty/serial/port.rs`.

## 3. Every file says where it comes from

The header of a file that mirrors a Linux file names it, with the line of the
function that does the work:

    //! Linux keeps this in `linux-7.3.10/kernel/exit.c`: `kernel_wait4`,
    //! `do_exit`, and the exit-code encoding.

    //! Linux 7.3.10 answers `nanosleep` in `kernel/time/hrtimer.c:2507`
    //! (`SYSCALL_DEFINE2(nanosleep, ...)`).

Cite what was read in the tarball, never what is remembered. A line number that
cannot be checked is worse than no line number.

## 4. When a file is ours by design

Write "ours by design" only when Linux has no single file for that job:

- `kernel/syscall.rs` — the dispatch table; Linux has no one file for it.
- `kernel/process.rs` — the process table: a fixed array with no allocator, so
  the slots, the id counter and the current pointer stay together, while Linux
  spreads them over `fork.c`, `exit.c` and `sched/core.c`.
- `main.rs` — our entry point. `user/*.rs` — the programs built into the image.

Everything else is expected to name a Linux file.

## 5. One file, one Linux file's job

If a file holds what two Linux files do, split it. This is how the tree got to
where it is: the console gave up its line discipline to `n_tty.rs`, `syscall.rs`
gave up `execve`, `poll`, `ioctl` and the descriptor table to `fs/`, and
`fs/mod.rs` gave up its filesystem to `superblock.rs` and `inode.rs`.

A split is a pure move. Only visibility (`pub`, `pub(crate)`) and call paths
change; the bodies stay byte for byte. Check that before opening the PR: extract
each moved function from both sides and compare.

## 6. The gate every change passes

1. `python3 scripts/tree-check.py --strict` and
   `python3 scripts/tree-check.py --files --listing <listing>`.
   **`wrong place 0` is the pass mark.** A PR does not open without it.
2. `cargo build --release --target x86_64-unknown-none` and `./x image`.
3. `cargo clippy --release --target x86_64-unknown-none`: zero warnings.
4. `cargo fmt --check`.
5. The boot sessions (`scripts/boot-test.py`) and CI green.

`--strict` reads `Documentation/linux-folders.txt`, which is committed: every
folder in the Linux 7.3.10 tarball, one per line, with the command that
regenerates it in the file's own header. That is why the same command gives the
same answer on any machine - an extracted tree is only a fallback, and the
check refuses one that is missing a top-level folder we have, because a partial
tree answers a different question. `--files` compares file names, so it needs
the whole tarball listing once:
`tar -tJf linux-ref/linux-7.3.10.tar.xz > /tmp/linux-listing.txt`. `--files`
says where each of our files sits against Linux; `--strict` says whether a
folder is at a path Linux has. Both are cheap; run them before every move, and
CI runs `--strict` on every push.
