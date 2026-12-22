# Contributing to ZangOS

`AGENTS.md` is the contract for this repository: our own Rust only, Linux as the specification and
not the source, and every claim proved by `./x test`. This file is the practical part: what to
install, which commands work today, and what a change has to come with.

## What you need

- Linux on x86_64. The test programs are built for `x86_64-unknown-linux-gnu`, the host target.
- `rustup`. `rust-toolchain.toml` pins the channel (`stable`), the `x86_64-unknown-none` target and
  the `rustfmt` and `clippy` components, so the first `./x build` installs them.
- `qemu-system-x86_64` (the `qemu-system-x86` package on Debian and Ubuntu).
- `python3`, for the image builder and the boot test.
- Network for the first build: `scripts/fetch-busybox.py` downloads a pinned busybox into `target/`
  and checks its SHA-256 before the image is built.

Checked on 2026-12-22 with rustc 1.100.1 and QEMU 6.2: every command below ran on a clean clone.

## Commands that work today

```sh
./x build        # the kernel: cargo build --release --target x86_64-unknown-none
./x image        # the kernel, the test programs and busybox, packed into zangos.img
./x run          # build the image, then boot it in QEMU with the serial port on this terminal
./x test         # build the image, then the boot test: 39 QEMU sessions, about twelve minutes
./x fmt --check  # the format check CI runs first
./x clippy       # warnings are errors here, as they are in CI
```

`./x` with no argument does a build. `./x clean` removes the build output, `zangos.img` and
`artifacts/`.

## What `./x test` actually does

`scripts/boot-test.py` runs one QEMU session per entry in `SESSIONS`. Each session:

1. copies `zangos.img` to a file of its own, so a session that writes to the disk cannot change what
   the next one boots from;
2. boots it with the serial port on a file and the QEMU monitor on a unix socket, headless;
3. waits for `ZANGOS-READY`, then types keys through the monitor with `sendkey`;
4. requires every line in `expect` to appear in the serial log after the keys were typed, and every
   line in `absent` to stay out of it;
5. leaves `artifacts/<session>-serial.log` and a screenshot, `artifacts/<session>-screen.ppm`.

A session that sets `reboot` boots the same disk a second time and checks what a program wrote
survives it (`persist`, `grow`). A session fails when a line it needs is missing, a line it forbids
appears, or the kernel never announces itself.

Adding a session: append an entry to `SESSIONS` in `scripts/boot-test.py`. `keys` are the keys typed
and the line each one must produce, `type` is a sequence typed slowly, `expect` is the proof,
`absent` is what must not appear.

## The rule that matters most: a test that fails without the change

A green pipeline is not proof that something works. This repository had a green pipeline and a
broken pipe: the `interactive` session typed `ls /docs | cat`, and all it looked for was
`EXEC: bin/cat at entry`. That line proves the kernel loaded the second program. It says nothing
about a byte arriving through the pipe. Both programs ran, printed nothing, exited 0, and the test
passed. `PROGRESS.md` (2026-12-21) records it.

So:

- A change that adds or fixes behaviour comes with a check that is red on the commit before it and
  green on it. Paste the failing run in the pull request.
- Say which line is the proof, and why that line cannot be true if the change is wrong.
- A test that only sees that a program was loaded, that a call returned 0, or that a string appears
  somewhere in the log is not a test of the behaviour. `munmap` returning 0 today is the same trap:
  nothing is unmapped and nothing fails.

## Commits and pull requests

- One piece of work per commit. The message says what changed and why; a bug fix says what was
  wrong.
- The author and the committer are your own account. No `Co-authored-by` trailer, and no tool or
  agent name in the author, the committer, the message, the pull request title or its body
  (`AGENTS.md`, section 7).
- `main` is protected: no direct pushes, no force pushes, no deletions. Every change lands through a
  branch and a pull request whose `verify` check is green, and the head branch deletes itself on
  merge.
- `verify` runs `./x fmt --check`, `./x clippy`, the tree report and `./x test`. A red run stays
  public and is fixed in the same pull request.
- Do not commit build output. `target/`, `zangos.img` and `artifacts/` are ignored.

## Secrets

The repository is public. No token, key, password, private URL or personal data in a commit, a
message, an issue, a pull request, or a serial log or screenshot pasted into one. If a secret lands
in a commit, say so in the pull request so it can be rotated, and take it out of the history.

## What is open, and what is not, right now

Open now, with an issue each. They are small, they are in one file, and each has the test it needs
written down: calls that report success and do no work.

- `munmap` returns 0 and frees nothing.
- `setpgid` returns 0 and stores nothing.
- `fcntl` with `F_SETFD` does not keep `FD_CLOEXEC`.
- `getppid` always answers 1.
- `getuid`, `geteuid`, `getgid` and `getegid` always answer 0.

Anything else in `ROADMAP.md` is not started yet. Open an issue to propose it before writing code,
so the shape of the change is agreed before the work.

Not open right now, because a change there lands in lines another branch is already changing:

- The kernel core: the descriptor table, pipes, `exec`, signals (`sigaction`, `rt_sigprocmask`,
  `kill` and delivery), and `mmap`.
- The permission model, open as pull request #53.

Comment on the issue before starting in a closed area, so two changes do not land in the same lines.
A pull request there will need a rebase, and its test may pass against code that has already changed
underneath it.
