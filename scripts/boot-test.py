#!/usr/bin/env python3
"""Boot the image in QEMU and check what it does.

Two sessions, because each one ends differently: one types a key and then enters
ring 3, the other asks for a fault, which stops the machine. Each session waits
for the kernel to announce itself, types its keys through the QEMU monitor,
requires the expected lines on the serial port, and saves a screenshot and the
serial log.
"""

import os
import socket
import subprocess
import sys
import time

READY = "ZANGOS-READY"
BOOT_LINES = [
    "ZangOS 0.1",
    "booted from the BIOS into 64-bit long mode",
    "IDT: loaded, 48 vectors (32 exceptions, 16 interrupts)",
    "timer: 100 Hz, keyboard on interrupt",
    "DISK: sector 0 read, signature 55aa at 510",
    "FS: 22 entries on the disk",
    "FS: docs/ is a directory",
    "FS: docs/readme.txt 39 bytes: docs/readme.txt: a file in a directory",
    "FS: hello.txt 18 bytes: hello from ZangOS",
    "FS: hello ",
    "GDT: own table loaded, TSS in place",
]

SESSIONS = [
    {
        "name": "ring3",
        "wait": ["TICKS: 200"],
        "keys": [("z", "KEY: z"), ("u", "USER: entering ring 3")],
        "expect": [
            "hello from ring 3",
            "SYSCALL: exit(0) from ring 3",
        ],
    },
    {
        "name": "elf",
        "wait": ["TICKS: 200"],
        "keys": [("e", "ELF: loaded /hello")],
        "expect": [
            "hello from a Linux binary",
            "SYSCALL: exit(0) from ring 3",
        ],
    },
    {
        "name": "syscalls",
        "wait": ["TICKS: 200"],
        "keys": [("p", "ELF: loaded /probe")],
        "expect": [
            "probe: opened /motd.txt",
            "probe: read 59 bytes",
            "ZangOS 0.1 - read from the disk, not baked into the kernel",
            "probe: heap at 8388608",
            "probe: heap now at 8392704",
            "probe: fstat 0 size 59 mode 33188",
            "probe: mmap 10485760",
            "probe: uname 0 Linux",
            "probe: tid 1",
            "probe: pid 1",
            "probe: ok",
            "SYSCALL: exit(0) from ring 3",
        ],
    },
    {
        "name": "exec",
        "wait": ["TICKS: 200"],
        "keys": [("c", "ELF: loaded /chain")],
        "expect": [
            "chain: exec /hello",
            "EXEC: hello at entry 0x400000",
            "hello from a Linux binary",
            "SYSCALL: exit(0) from ring 3",
        ],
    },
    {
        "name": "fork",
        "wait": ["TICKS: 200"],
        "keys": [("k", "ELF: loaded /forker")],
        "expect": [
            "fork: forking",
            "FORK: 1 forked 2",
            "child: running",
            "SYSCALL: exit(7) from ring 3",
            "parent: child exited with 7",
            "SYSCALL: exit(0) from ring 3",
        ],
    },
    {
        "name": "sched",
        "wait": ["TICKS: 200"],
        "keys": [("s", "ELF: loaded /sched")],
        "expect": [
            "sched: A",
            "sched: B",
            "sched: parent got the first child",
            "SYSCALL: exit(0) from ring 3",
        ],
    },
    {
        "name": "writer",
        "wait": ["TICKS: 200"],
        "keys": [("w", "ELF: loaded /writer")],
        "expect": [
            "writer: wrote 18",
            "writer: read 18",
            "writer: read back: written by ZangOS",
            "SYSCALL: exit(0) from ring 3",
        ],
    },
    {
        "name": "dirs",
        "wait": ["TICKS: 200"],
        "keys": [("d", "ELF: loaded /dirs")],
        "expect": [
            "dirs: read through a directory: docs/readme.txt: a file in a directory",
            "dirs: a missing name in a directory is not found",
            "SYSCALL: exit(0) from ring 3",
        ],
    },
    {
        "name": "big",
        "wait": ["TICKS: 200"],
        "keys": [("b", "ELF: loaded /big")],
        "expect": [
            "big: a large program ran",
            "SYSCALL: exit(0) from ring 3",
        ],
    },
    {
        "name": "ls",
        "wait": ["TICKS: 200"],
        "keys": [("l", "ELF: loaded /ls")],
        "expect": [
            "ls: /docs: readme.txt (1 entries)",
            "ls: both directories listed",
            "SYSCALL: exit(0) from ring 3",
        ],
    },
    {
        "name": "busybox",
        "wait": ["TICKS: 200"],
        "keys": [("y", "ELF: loaded /busybox")],
        "expect": [
            "ELF: loaded /busybox at entry 0x4038b1",
            "BusyBox v1.35.0",
            "SYSCALL: exit",
        ],
    },
    {
        "name": "applet",
        "wait": ["TICKS: 200"],
        "keys": [("o", "ELF: loaded /busybox")],
        "expect": [
            "hello from a busybox applet",
            "SYSCALL: exit",
        ],
    },
    {
        "name": "applets",
        "wait": ["TICKS: 200"],
        "keys": [("x", "ELF: loaded /busybox")],
        "expect": [
            "readme.txt",
        ],
        "absent": [
            "No such file or directory",
            "unknown number",
            "exit_group(1)",
        ],
    },
    {
        "name": "cat",
        "wait": ["TICKS: 200"],
        "keys": [("i", "ELF: loaded /busybox")],
        "expect": [
            "docs/readme.txt: a file in a directory",
            "SYSCALL: exit_group(0)",
        ],
        "absent": [
            "unknown number",
            "read error",
        ],
    },
    {
        "name": "shell",
        "wait": ["TICKS: 200"],
        "keys": [("n", "ELF: loaded /busybox")],
        "expect": [
            "readme.txt",
        ],
        "absent": [
            "unknown number",
            "not found",
            "can't",
        ],
    },
    {
        "name": "applet-argv0",
        "wait": ["TICKS: 200"],
        "keys": [("m", "ELF: loaded /busybox")],
        "expect": [
            "readme.txt",
        ],
    },
    {
        "name": "interactive",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        # Typed one key at a time, the way a person would: nothing tells the
        # shell what to run, so the command has to come from the keyboard.
        "type": [
            "l", "s", "spc", "slash", "d", "o", "c", "s", "ret",
            "c", "a", "t", "spc", "slash", "d", "o", "c", "s", "slash",
            "r", "e", "a", "d", "m", "e", "dot", "t", "x", "t", "ret",
            "e", "c", "h", "o", "spc", "h", "i", "ret",
            "l", "s", "spc", "slash", "ret",
            "l", "s", "spc", "slash", "d", "o", "c", "s", "spc", "shift-backslash",
            "spc", "c", "a", "t", "ret",
        ],
        # Typed slowly, so a race with the editor's own query cannot be what
        # decides whether the command forms.
        "type_delay": 1.0,
        "expect": [
            "readme.txt",
            "docs/readme.txt: a file in a directory",
            "hi",
        ],
        # Four commands in one session, typed at the keyboard, with the shell
        # asking for the terminal and for what is readable before each read.
        # The shell must be able to open the terminal and turn job control on:
        # "can't access tty" is a failure here, not a message to live with.
        "absent": [
            "not found",
            "can't open",
            "can't access tty",
            "Function not implemented",
            "unknown number",
        ],
    },
    {
        # A program that installs its own handler for the interrupt: the kernel
        # has to call it, and the program has to carry on after it returns.
        "name": "handler",
        "wait": ["TICKS: 200"],
        "keys": [("g", "ELF: loaded /signals")],
        "type": ["ctrl-c"],
        "expect": [
            "signals: waiting for an interrupt",
            "SIGNAL: interrupt, calling the handler in process 1",
            "signals: handler called",
            "signals: back in the main program after the handler",
            "SYSCALL: exit(0) from ring 3",
        ],
        "absent": [
            "unknown number",
        ],
    },
    {
        # No handler installed, so the interrupt's default action has to end the
        # program and leave the status a signal would.
        "name": "interrupt",
        "wait": ["TICKS: 200"],
        "keys": [("h", "ELF: loaded /plain")],
        "type": ["ctrl-c"],
        "expect": [
            "plain: waiting with no handler",
            "SIGNAL: interrupt, process 1 ends",
        ],
        "absent": [
            "unknown number",
        ],
    },
    {
        # A descriptor is copied, the copy is read through, the original is
        # closed, and the copy still reads: the copy is a descriptor, not a
        # second open of the file.
        "name": "dupfd",
        "wait": ["TICKS: 200"],
        "keys": [("j", "ELF: loaded /dup")],
        "expect": [
            "dup: opened /motd.txt on 3",
            "dup: the copy is 4",
            "dup: the copy read 20 bytes: ZangOS 0.1 - read fr",
            "dup: after closing the original, the copy read 20 bytes: om the disk, not bak",
            "dup: ok",
            "SYSCALL: exit(0) from ring 3",
        ],
        "absent": [
            "unknown number",
        ],
    },
    {
        "name": "fault",
        "keys": [("f", "KEY: f")],
        "expect": ["FAULT: breakpoint (vector 3"],
    },
]


def wait_for(path: str, needle: str, timeout: float) -> bool:
    deadline = time.time() + timeout
    while time.time() < deadline:
        try:
            with open(path, "r", errors="replace") as handle:
                if needle in handle.read():
                    return True
        except FileNotFoundError:
            pass
        time.sleep(0.1)
    return False


def read(path: str) -> str:
    try:
        with open(path, "r", errors="replace") as handle:
            return handle.read()
    except FileNotFoundError:
        return ""


def session(image: str, artifacts: str, spec: dict) -> tuple:
    name = spec["name"]
    serial_path = os.path.join(artifacts, f"{name}-serial.log")
    socket_path = os.path.join(artifacts, f"{name}-monitor.sock")
    screen_path = os.path.join(artifacts, f"{name}-screen.ppm")
    for path in (serial_path, socket_path, screen_path):
        if os.path.exists(path):
            os.remove(path)

    command = [
        "qemu-system-x86_64",
        "-m", "128M",
        "-drive", f"format=raw,file={image},if=ide",
        "-serial", f"file:{serial_path}",
        "-monitor", f"unix:{socket_path},server,nowait",
        "-display", "none",
        "-no-reboot",
    ]
    print(f"[{name}] $ " + " ".join(command), flush=True)
    process = subprocess.Popen(command)

    failure = ""
    try:
        if not wait_for(serial_path, READY, 20):
            failure = f"the kernel never printed {READY}"
        else:
            log = read(serial_path)
            missing = [line for line in BOOT_LINES if line not in log]
            if missing:
                failure = f"missing from the serial log: {missing}"
            elif not all(wait_for(serial_path, line, 15) for line in spec.get("wait", [])):
                failure = "the timer never reached its mark before the keys were typed"
            else:
                deadline = time.time() + 10
                while not os.path.exists(socket_path) and time.time() < deadline:
                    time.sleep(0.1)
                with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as sock:
                    sock.connect(socket_path)
                    sock.settimeout(5)
                    time.sleep(0.3)
                    for key, expected in spec["keys"]:
                        sock.sendall((f"sendkey {key}\n").encode())
                        time.sleep(0.3)
                        if not wait_for(serial_path, expected, 10):
                            failure = f"the kernel never reported {expected!r}"
                            break
                    if not failure:
                        for key in spec.get("type", []):
                            sock.sendall((f"sendkey {key}\n").encode())
                            time.sleep(spec.get("type_delay", 0.3))
                    if not failure:
                        for line in spec["expect"]:
                            if not wait_for(serial_path, line, 15):
                                failure = f"missing from the serial log: {line!r}"
                                break
                    # An expectation has to hold after the program was started,
                    # not just anywhere in the log: our own boot listing prints
                    # many of the same words.
                    if not failure and spec["keys"]:
                        # The boot listing prints some of the same words, so a
                        # line only counts once it appears after the key, and it
                        # has to be given the time to get there.
                        deadline = time.time() + 15
                        while time.time() < deadline:
                            after = read(serial_path).rsplit("KEY:", 1)[-1]
                            if all(line in after for line in spec["expect"]):
                                break
                            time.sleep(0.1)
                        for line in spec["expect"]:
                            if line not in after:
                                failure = f"missing after the key was typed: {line!r}"
                                break
                    # Lines a session must not contain: an applet that says it
                    # could not find a file has not been shown to work.
                    if not failure:
                        log = read(serial_path)
                        for line in spec.get("absent", []):
                            if line in log:
                                failure = f"should not be in the serial log: {line!r}"
                                break
                    sock.sendall((f"screendump {screen_path}\n").encode())
                    time.sleep(0.5)
                    sock.sendall(b"quit\n")
    finally:
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()

    print(f"[{name}] --- serial log ---")
    print(read(serial_path).rstrip())
    print(f"[{name}] --- end of serial log ---")
    if os.path.exists(screen_path):
        print(f"[{name}] screenshot: {screen_path}")
    return (not failure), failure


def main() -> int:
    if len(sys.argv) not in (2, 3):
        print("usage: boot-test.py <image> [artifacts dir]", file=sys.stderr)
        return 2
    image = os.path.abspath(sys.argv[1])
    artifacts = os.path.abspath(sys.argv[2] if len(sys.argv) == 3 else "artifacts")
    os.makedirs(artifacts, exist_ok=True)

    failed = False
    for spec in SESSIONS:
        ok, failure = session(image, artifacts, spec)
        if not ok:
            failed = True
            print(f"FAIL [{spec['name']}]: {failure}")
        else:
            print(f"PASS [{spec['name']}]")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
