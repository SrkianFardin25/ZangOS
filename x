#!/usr/bin/env bash
# Build, run and check ZangOS. Every claim the README makes is a command here.
set -euo pipefail
cd "$(dirname "$0")"

TARGET_DIR="target/x86_64-unknown-none/release"
KERNEL="$TARGET_DIR/zangos-kernel"
IMAGE="zangos.img"
USER_BIN="target/hello-linux"
PROBE_BIN="target/probe-linux"
CHAIN_BIN="target/chain-linux"
FORKER_BIN="target/forker-linux"
SCHED_BIN="target/sched-linux"
WRITER_BIN="target/writer-linux"
DIRS_BIN="target/dirs-linux"
BIG_BIN="target/big-linux"
LS_BIN="target/ls-linux"
SIGNALS_BIN="target/signals-linux"
PLAIN_BIN="target/plain-linux"
DUP_BIN="target/dup-linux"
TTY_BIN="target/tty-linux"
GROW_BIN="target/grow-linux"
SLEEPY_BIN="target/sleepy-linux"
ACCESS_BIN="target/access-linux"
USERCOPY_BIN="target/usercopy-linux"
WRITEV_BIN="target/writev-linux"
CHMOD_BIN="target/chmod-linux"
PRIORITY_BIN="target/priority-linux"
WAITQ_BIN="target/waitq-linux"
STOPKILL_BIN="target/stopkill-linux"
FORKROUND_BIN="target/forkround-linux"
DEMAND_BIN="target/demand-linux"
COWFORK_BIN="target/cowfork-linux"
FRAMES_BIN="target/frames-linux"
GUARD_BIN="target/guard-linux"
PROTECT_BIN="target/protect-linux"
STACKALIGN_BIN="target/stackalign-linux"
GUARDSTACK_BIN="target/guardstack-linux"
BUSYBOX="target/busybox"

build() {
    # Cargo's freshness check has missed a tree that was rebased or checked out
    # under it, and an image built from a stale kernel is a test that proves
    # nothing: the source changes, the build says "Finished", and the image still
    # carries the kernel from before. The kernel links in a couple of seconds, so
    # the binary is removed first and always built again.
    cargo clean --release --target x86_64-unknown-none -p zangos-kernel 2>/dev/null || true
    cargo build --release --target x86_64-unknown-none
}

# The program that runs on both systems: built for Linux, with the Linux
# system-call ABI and no libc.
build_user() {
    for program in hello probe chain forker sched writer dirs big ls signals plain dup tty grow sleepy access usercopy writev chmod priority waitq stopkill forkround demand cowfork frames guard protect stackalign guardstack; do
        rustc --edition 2021 --target x86_64-unknown-linux-gnu -O -C panic=abort \
            -C link-arg=-nostartfiles -C link-arg=-nostdlib -C link-arg=-static \
            -C link-arg=-Ttext=0x400000 -o "target/$program-linux" "user/$program.rs"
    done
}

image() {
    build
    build_user
    python3 scripts/fetch-busybox.py
    python3 scripts/mkimage.py "$KERNEL" "$IMAGE" "$USER_BIN" "$PROBE_BIN" "$CHAIN_BIN" "$FORKER_BIN" "$SCHED_BIN" "$WRITER_BIN" "$DIRS_BIN" "$BIG_BIN" "$LS_BIN" "$SIGNALS_BIN" "$PLAIN_BIN" "$DUP_BIN" "$TTY_BIN" "$GROW_BIN" "$SLEEPY_BIN" "$ACCESS_BIN" "$USERCOPY_BIN" "$WRITEV_BIN" "$CHMOD_BIN" "$PRIORITY_BIN" "$WAITQ_BIN" "$STOPKILL_BIN" "$FORKROUND_BIN" "$DEMAND_BIN" "$COWFORK_BIN" "$FRAMES_BIN" "$GUARD_BIN" "$PROTECT_BIN" "$STACKALIGN_BIN" "$GUARDSTACK_BIN" "$BUSYBOX"
}

case "${1:-build}" in
    build)
        build
        ;;
    image)
        image
        ;;
    run)
        image
        exec qemu-system-x86_64 -m 128M -drive "format=raw,file=$IMAGE,if=ide" -serial stdio
        ;;
    test)
        # Extra words go to the boot test: --repeat N runs each chosen session N
        # times, --only a,b,c chooses them. A suite that runs once says nothing
        # about a session that fails one time in ten.
        image
        shift
        python3 scripts/boot-test.py "$IMAGE" artifacts "$@"
        ;;
    tree)
        # How far this tree is from Linux 7.3.10's, level by level.
        shift
        python3 scripts/tree-check.py "$@"
        ;;
    fmt)
        if [ "${2:-}" = "--check" ]; then
            cargo fmt --all -- --check
        else
            cargo fmt --all
        fi
        ;;
    clippy)
        cargo clippy --release --target x86_64-unknown-none -- -D warnings
        ;;
    clean)
        cargo clean
        rm -f "$IMAGE"
        rm -rf artifacts
        ;;
    *)
        echo "usage: ./x {build|image|run|test|tree|fmt [--check]|clippy|clean}" >&2
        exit 2
        ;;
esac
