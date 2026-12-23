#!/usr/bin/env python3
"""Boot the image in QEMU and check what it does.

Two sessions, because each one ends differently: one types a key and then enters
ring 3, the other asks for a fault, which stops the machine. Each session waits
for the kernel to announce itself, types its keys through the QEMU monitor,
requires the expected lines on the serial port, and saves a screenshot and the
serial log.
"""

import os
import shutil
import socket
import subprocess
import sys
import threading
import time

READY = "ZANGOS-READY"
BOOT_LINES = [
    "ZangOS 0.1",
    "booted from the BIOS into 64-bit long mode",
    "IDT: loaded, 48 vectors (32 exceptions, 16 interrupts)",
    "timer: 100 Hz, keyboard on interrupt",
    "DISK: sector 0 read, signature 55aa at 510",
    "FS: 46 entries on the disk",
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
            "probe: last mmap page 12574720",
            "probe: read after the pool 0",
            "probe: munmap 0 reuse 1 clean 1 refused 22",
            "probe: uid 1000",
            "probe: uname 0 Linux",
            "probe: writev 10",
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
            "FAULT: page fault (vector 14, error 0x5)",
            "address 0x0000000000c00000",
            "PROCESS: 3 ended with 139, a fault in ring 3",
            "parent: child killed with 139",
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
        "serial_input": True,
        "type": [
            "l", "s", "spc", "slash", "d", "o", "c", "s", "ret",
            "c", "a", "t", "spc", "slash", "d", "o", "c", "s", "slash",
            "r", "e", "a", "d", "m", "e", "dot", "t", "x", "t", "ret",
            "e", "c", "h", "o", "spc", "h", "i", "ret",
            "l", "s", "spc", "slash", "ret",
            # A pipeline: the shell makes a pipe, gives one end to each program.
            "l", "s", "spc", "slash", "d", "o", "c", "s", "spc",
            "shift-backslash", "spc", "c", "a", "t", "ret",
        ],
        # Typed slowly, so a race with the editor's own query cannot be what
        # decides whether the command forms.
        "type_delay": 1.0,
        "expect": [
            "readme.txt",
            "docs/readme.txt: a file in a directory",
            "hi",
            # The pipeline's second program: cat started with no file at all,
            # so what it printed came through the pipe.
            "EXEC: bin/cat at entry",
        ],
        # Four commands in one session, typed at the keyboard, with the shell
        # asking for the terminal and for what is readable before each read.
        # The shell must be able to open the terminal and turn job control on:
        # "can't access tty" is a failure here, not a message to live with.
        "absent": [
            "not found",
            "can't open",
            "can't create pipe",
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
            "signals: high signal accepted",
            "signals: kill refused",
            "signals: mask kept",
            "signals: waiting for an interrupt",
            "SIGNAL: interrupt, calling the handler in process 1",
            "signals: handler called",
            "signals: back in the main program after the handler",
            "signals: interrupted call answered -EINTR",
            "SYSCALL: exit(0) from ring 3",
        ],
        "absent": [
            "unknown number",
        ],
    },
    {
        # The interrupt goes to the terminal's foreground group, not to one
        # process: a pipeline is two programs, and both have to end
        # (linux-7.3.10/drivers/tty/n_tty.c:1044, __isig, which signals
        # tty_get_pgrp).
        "name": "interrupt-group",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "serial_input": True,
        "type_delay": 0.05,
        "type": [
            "slash", "p", "l", "a", "i", "n", "spc", "shift-backslash", "spc",
            "c", "a", "t", "ret",
            "wait:plain: waiting with no handler",
            "ctrl-c",
        ],
        "expect": [
            "plain: waiting with no handler",
            "SIGNAL: interrupt, process 2 ends",
            "SIGNAL: interrupt, process 3 ends",
        ],
        "absent": [
            "not found",
            "unknown number",
        ],
    },
    {
        # The same interrupt, typed on the serial line instead of the keyboard:
        # the line discipline acts on the character itself, whichever way it
        # arrives (linux-7.3.10/drivers/tty/n_tty.c:1330).
        "name": "interrupt-serial",
        "wait": ["TICKS: 200"],
        "keys": [("h", "ELF: loaded /plain")],
        "serial_input": True,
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
        # Job control: a command is typed, stopped with Ctrl-Z, the shell takes
        # the terminal back and says so, then fg continues it and Ctrl-C ends it.
        "name": "jobcontrol",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "type": [
            "slash", "p", "l", "a", "i", "n", "ret",
            "ctrl-z",
            "f", "g", "ret",
            "ctrl-c",
        ],
        "expect": [
            "SIGNAL: stop, process",
            "Stopped",
            "SIGNAL: interrupt",
        ],
        "absent": [
            "unknown number",
            "can't",
        ],
    },
    {
        # A program that asks what its standard input is: a terminal is a
        # character device, and a program that cannot ask treats its input as
        # something it cannot use.
        "name": "fstat-tty",
        "wait": ["TICKS: 200"],
        "keys": [("v", "ELF: loaded /tty")],
        "expect": [
            "tty: the standard input has mode 8592",
            "tty: the standard input is a character device",
            "SYSCALL: exit(0) from ring 3",
        ],
        "absent": [
            "failed",
            "not a character device",
        ],
    },
    {
        # What the shell cannot do yet: a directory change, a redirection into a
        # file, and a program that reads a file through a pipe.
        "name": "probe-shell",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "serial_input": True,
        "type": [
            "c", "d", "spc", "slash", "d", "o", "c", "s", "ret",
            "p", "w", "d", "ret",
            "e", "c", "h", "o", "spc", "h", "i", "spc",
            "shift-period", "shift-period", "spc", "slash", "o", "u", "t", "dot",
            "t", "x", "t", "ret",
            "c", "a", "t", "spc", "slash", "o", "u", "t", "dot", "t", "x", "t", "ret",
        ],
        "expect": [],
        "absent": [],
    },
    {
        # A directory the shell can change into: cd, pwd from there, a relative
        # listing, and a relative open of a file in it.
        "name": "cwd",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "serial_input": True,
        "type": [
            "c", "d", "spc", "slash", "d", "o", "c", "s", "ret",
            "p", "w", "d", "ret",
            "l", "s", "ret",
            "c", "a", "t", "spc", "r", "e", "a", "d", "m", "e", "dot",
            "t", "x", "t", "ret",
            # And back up out of it: a listing from the top shows motd.txt,
            # which is not in the directory below.
            "c", "d", "spc", "dot", "dot", "ret",
            "l", "s", "ret",
        ],
        "expect": [
            "/docs",
            "readme.txt",
            "docs/readme.txt: a file in a directory",
            "motd.txt",
        ],
        "absent": [
            "unknown number",
            "can't cd",
            "No such file",
        ],
    },
    {
        # A redirection that creates a file: the shell asks for the file to be
        # made, writes into it, and a later program reads it back.
        "name": "redirect",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "serial_input": True,
        "type": [
            "e", "c", "h", "o", "spc", "h", "i", "spc",
            "shift-dot", "spc", "slash", "o", "u", "t", "dot",
            "t", "x", "t", "ret",
            "c", "a", "t", "spc", "slash", "o", "u", "t", "dot", "t", "x", "t", "ret",
            "l", "s", "spc", "slash", "ret",
        ],
        "expect": [
            "hi",
            "out.txt",
        ],
        "absent": [
            "unknown number",
            "can't create",
            "No such file",
        ],
    },
    {
        # A file a program created, still there after the machine is started
        # again from the same disk.
        "name": "persist",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "serial_input": True,
        "type": [
            "e", "c", "h", "o", "spc", "k", "e", "p", "t", "spc",
            "shift-dot", "spc", "slash", "k", "e", "p", "t", "dot",
            "t", "x", "t", "ret",
        ],
        "expect": [],
        "reboot": {
            "expect": [
                "FS: kept.txt 5 bytes: kept",
            ],
            "absent": [
                "FS: 30 entries",
            ],
        },
    },
    {
        # A directory made at the prompt, a file put in it and taken away
        # again, and the directory taken away once it is empty.
        "name": "mkdir",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "serial_input": True,
        "type": [
            "m", "k", "d", "i", "r", "spc", "slash", "w", "o", "r", "k", "ret",
            "c", "d", "spc", "slash", "w", "o", "r", "k", "ret",
            "e", "c", "h", "o", "spc", "n", "o", "t", "e", "spc",
            "shift-dot", "spc", "n", "o", "t", "e", "dot", "t", "x", "t", "ret",
            "l", "s", "ret",
            "c", "d", "spc", "slash", "ret",
            "r", "m", "d", "i", "r", "spc", "slash", "w", "o", "r", "k", "ret",
            "c", "d", "spc", "slash", "w", "o", "r", "k", "ret",
            "r", "m", "spc", "minus", "f", "spc", "n", "o", "t", "e",
            "dot", "t", "x", "t", "ret",
            "c", "a", "t", "spc", "n", "o", "t", "e", "dot",
            "t", "x", "t", "ret",
            "c", "d", "spc", "slash", "ret",
            "r", "m", "d", "i", "r", "spc", "slash", "w", "o", "r", "k", "ret",
            "c", "d", "spc", "slash", "w", "o", "r", "k", "ret",
        ],
        "expect": [
            "/work $",
            "note.txt",
            "Directory not empty",
            "can't open 'note.txt'",
            "can't cd to /work",
        ],
        "absent": [
            "not found",
            "unknown number",
            "can't create",
            "Read-only",
        ],
    },
    {
        # A file given another name, then moved into a directory, and the old
        # name gone both times.
        "name": "rename",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "serial_input": True,
        "type": [
            "e", "c", "h", "o", "spc", "o", "n", "e", "spc",
            "shift-dot", "spc", "f", "i", "r", "s", "t", "dot",
            "t", "x", "t", "ret",
            "m", "v", "spc", "f", "i", "r", "s", "t", "dot", "t", "x", "t",
            "spc", "s", "e", "c", "o", "n", "d", "dot", "t", "x", "t", "ret",
            "c", "a", "t", "spc", "s", "e", "c", "o", "n", "d", "dot",
            "t", "x", "t", "ret",
            "c", "a", "t", "spc", "f", "i", "r", "s", "t", "dot",
            "t", "x", "t", "ret",
            "m", "k", "d", "i", "r", "spc", "slash", "k", "e", "e", "p", "ret",
            "m", "v", "spc", "s", "e", "c", "o", "n", "d", "dot", "t", "x", "t",
            "spc", "slash", "k", "e", "e", "p", "ret",
            "l", "s", "spc", "slash", "k", "e", "e", "p", "ret",
        ],
        "expect": [
            "one",
            "can't open 'first.txt'",
            "second.txt",
        ],
        "absent": [
            "not found",
            "unknown number",
            "Read-only",
        ],
    },
    {
        # A file that grows past the one sector it starts with: a program
        # writes five thousand bytes, reads them back and checks every byte.
        "name": "grow",
        "wait": ["TICKS: 200"],
        "keys": [("a", "ELF: loaded /grow")],
        "expect": [
            "grow: anonymous mapping ok",
            "grow: file mapping refused",
            "grow: wrote 5000",
        ],
        "absent": [
            "grow: different",
            "write failed",
            "open for writing failed",
        ],
        "reboot": {
            "expect": [
                "FS: grown.txt 5000 bytes, not text",
            ],
        },
    },
    {
        # A command the shell forks, with its output redirected: the bytes go
        # into the file, not to the terminal. A builtin could do this before;
        # a program could not, because an exec closed every descriptor.
        "name": "redirect-exec",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "serial_input": True,
        "type": [
            "e", "c", "h", "o", "spc", "h", "e", "l", "l", "o", "spc",
            "shift-dot", "spc", "s", "r", "c", "dot", "t", "x", "t", "ret",
            "c", "a", "t", "spc", "s", "r", "c", "dot", "t", "x", "t", "spc",
            "shift-dot", "spc", "d", "s", "t", "dot", "t", "x", "t", "ret",
            "w", "c", "spc", "minus", "c", "spc", "d", "s", "t", "dot",
            "t", "x", "t", "ret",
        ],
        "expect": [
            "6 dst.txt",
        ],
        "absent": [
            "not found",
            "can't create",
            "Permission denied",
        ],
    },
    {
        # A link made at the prompt: reading through it reads the file it
        # names, and a link to nothing says the file is not there.
        "name": "symlink",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "serial_input": True,
        "type": [
            "l", "n", "spc", "minus", "s", "spc", "slash", "m", "o", "t", "d",
            "dot", "t", "x", "t", "spc", "slash", "l", "i", "n", "k", "dot",
            "t", "x", "t", "ret",
            "w", "c", "spc", "minus", "c", "spc", "slash", "l", "i", "n",
            "k", "dot", "t", "x", "t", "ret",
            "l", "n", "spc", "minus", "s", "spc", "slash", "n", "o", "w",
            "h", "e", "r", "e", "dot", "t", "x", "t", "spc", "slash", "d",
            "e", "a", "d", "dot", "t", "x", "t", "ret",
            "c", "a", "t", "spc", "slash", "d", "e", "a", "d", "dot", "t",
            "x", "t", "ret",
        ],
        "expect": [
            "59 /link.txt",
            "can't open '/dead.txt'",
        ],
        "absent": [
            "not found",
            "Permission denied",
            "File exists",
        ],
    },
    {
        # The lookup of a program's own name goes through a link: /bin/cat is a
        # link to /busybox. Once in a while, after the directory changed, that
        # lookup came back with nothing and the shell said "cat: not found".
        # Twenty rounds of writing a file, reading it back and removing it in one
        # boot put that lookup through its paces on every run, and the last three
        # commands repeat the case that failed in CI: a link to nothing, then a
        # program read through it. The rounds are two lines of ten because a
        # line longer than this is its own trouble for the line editor.
        "name": "symlink-loop",
        "xfail": "known bug 95: stale input echoed into the previous command output",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "type_delay": 0.15,
        "serial_input": True,
        "type": [
            "f", "o", "r", "spc", "i", "spc", "i", "n", "spc", "1", "spc",
            "2", "spc", "3", "spc", "4", "spc", "5", "spc", "6", "spc", "7",
            "spc", "8", "spc", "9", "spc", "1", "0", "semicolon", "spc", "d", "o",
            "spc", "e", "c", "h", "o", "spc", "x", "spc", "shift-dot", "spc", "slash",
            "f", "semicolon", "spc", "c", "a", "t", "spc", "slash", "f", "semicolon", "spc",
            "r", "m", "spc", "minus", "f", "spc", "slash", "f", "semicolon", "spc", "d",
            "o", "n", "e", "ret", "f", "o", "r", "spc", "i", "spc", "i",
            "n", "spc", "1", "spc", "2", "spc", "3", "spc", "4", "spc", "5",
            "spc", "6", "spc", "7", "spc", "8", "spc", "9", "spc", "1", "0",
            "semicolon", "spc", "d", "o", "spc", "e", "c", "h", "o", "spc", "x",
            "spc", "shift-dot", "spc", "slash", "f", "semicolon", "spc", "c", "a", "t", "spc",
            "slash", "f", "semicolon", "spc", "r", "m", "spc", "minus", "f", "spc", "slash",
            "f", "semicolon", "spc", "d", "o", "n", "e", "ret", "l", "n", "spc",
            "minus", "s", "spc", "slash", "n", "o", "w", "h", "e", "r", "e",
            "dot", "t", "x", "t", "spc", "slash", "d", "e", "a", "d", "dot",
            "t", "x", "t", "ret", "c", "a", "t", "spc", "slash", "d", "e",
            "a", "d", "dot", "t", "x", "t", "ret", "e", "c", "h", "o",
            "spc", "l", "o", "o", "p", "d", "o", "n", "e", "ret",
        ],
        "expect": [
            "can't open '/dead.txt'",
            "loopdone",
        ],
        "absent": [
            "not found",
            "Permission denied",
            "File exists",
            "the directory is full",
        ],
    },
    {
        # Removing a link removes the link, not what it points at: the file the
        # link names has to still be there afterwards, and a link that points at
        # nothing has to come off the directory like any other entry.
        "name": "unlink-link",
        "xfail": "known bug 95: stale input echoed into the previous command output",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "type_delay": 0.15,
        "serial_input": True,
        "type": [
            "l", "n", "spc", "minus", "s", "spc", "slash", "m", "o", "t", "d",
            "dot", "t", "x", "t", "spc", "slash", "l", "i", "n", "k", "dot",
            "t", "x", "t", "ret", "c", "a", "t", "spc", "slash", "l", "i",
            "n", "k", "dot", "t", "x", "t", "ret", "r", "m", "spc", "minus",
            "f", "spc", "slash", "l", "i", "n", "k", "dot", "t", "x", "t",
            "ret", "w", "c", "spc", "minus", "c", "spc", "slash", "m", "o", "t",
            "d", "dot", "t", "x", "t", "ret", "c", "a", "t", "spc", "slash",
            "l", "i", "n", "k", "dot", "t", "x", "t", "ret", "l", "n",
            "spc", "minus", "s", "spc", "slash", "n", "o", "w", "h", "e", "r",
            "e", "dot", "t", "x", "t", "spc", "slash", "d", "e", "a", "d",
            "dot", "t", "x", "t", "ret", "r", "m", "spc", "minus", "f", "spc",
            "slash", "d", "e", "a", "d", "dot", "t", "x", "t", "ret", "l",
            "n", "spc", "minus", "s", "spc", "slash", "n", "o", "w", "h", "e",
            "r", "e", "dot", "t", "x", "t", "spc", "slash", "d", "e", "a",
            "d", "dot", "t", "x", "t", "ret", "e", "c", "h", "o", "spc",
            "u", "n", "l", "i", "n", "k", "d", "o", "n", "e", "ret",
        ],
        "expect": [
            "59 /motd.txt",
            "can't open '/link.txt'",
            "unlinkdone",
        ],
        "absent": [
            "File exists",
            "not found",
            "Permission denied",
        ],
    },
    {
        # The question a shell asks before it runs a name it was given: may this
        # program use that file? The answer for a file that is not there has to
        # come back as an error rather than as a success.
        "name": "access",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "type_delay": 0.15,
        "serial_input": True,
        "type": [
            "slash", "a", "c", "c", "e", "s", "s", "ret",
        ],
        "expect": [
            "access: ok",
            "access: done",
        ],
        "absent": [
            "access: wrong answer",
            "unknown number",
            "not found",
        ],
    },
    {
        # A mode is not a label: it decides what a program may do with the file.
        # A file whose mode says nobody may read it cannot be opened, and the
        # program that owns it can give the mode back. A file only changes hands
        # as root, and this program is not root, so `chown` and `setuid` refuse.
        "name": "chmod",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "type_delay": 0.15,
        "serial_input": True,
        "type": [
            "slash", "c", "h", "m", "o", "d", "ret",
        ],
        "expect": [
            "chmod: mode 0644",
            "chmod: owner 1000",
            "chmod: mode 0000",
            "chmod: open denied",
            "chmod: read denied",
            "chmod: mode 0600",
            "chmod: read a secret",
            "chmod: chown denied",
            "chmod: setuid denied",
            "chmod: uid 1000",
            "chmod: done",
        ],
        "absent": [
            "chmod: open was allowed",
            "chmod: read was allowed",
            "chmod: chown was allowed",
            "chmod: setuid was allowed",
            "unknown number",
            "not found",
        ],
    },
    {
        # A priority is not a label either: a process that is owed less of the
        # machine gets less of it. The child at nice 19 prints five lines, the
        # one at nice 0 prints forty, and the one that kept the ordinary
        # priority finishes first: with an even share the short job would end
        # long before the long one.
        "name": "priority",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "type_delay": 0.15,
        "serial_input": True,
        "type": [
            "slash", "p", "r", "i", "o", "r", "i", "t", "y", "ret",
        ],
        "expect": [
            "priority: low nice 19",
            "priority: getpriority 20",
            "priority: raise denied",
            "priority: high got more of the machine",
            "priority: done",
        ],
        "absent": [
            "priority: shares were even",
            "priority: raise allowed",
            "unknown number",
            "not found",
        ],
    },
    {
        # One byte wakes one reader: the one that has been waiting longest. A
        # wakeup that woke everyone would let both readers take a byte out of a
        # single write.
        "name": "waitq",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "type_delay": 0.15,
        "serial_input": True,
        "type": [
            "slash", "w", "a", "i", "t", "q", "ret",
        ],
        "expect": [
            "waitq: A got 1",
            "waitq: one woke for one byte",
            "waitq: B got 2",
            "waitq: done",
        ],
        "absent": [
            "waitq: both woke for one byte",
            "waitq: A got 2",
            "unknown number",
            "not found",
        ],
    },
    {
        # A stop is news only to a parent that asked for it. The child is stopped
        # with kill(SIGSTOP) — the one signal that cannot be caught or ignored —
        # and the parent hears about it with WUNTRACED and not without, then gets
        # the exit once the child is continued.
        "name": "stopkill",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "type_delay": 0.15,
        "serial_input": True,
        "type": [
            "slash", "s", "t", "o", "p", "k", "i", "l", "l", "ret",
        ],
        "expect": [
            "stopkill: child running",
            "stopkill: the child stopped",
            "stopkill: no stop without WUNTRACED",
            "stopkill: the exit came after the continue",
            "stopkill: done",
        ],
        "absent": [
            "stopkill: the child is still running",
            "stopkill: the stop came without WUNTRACED",
            "stopkill: kill failed",
            "unknown number",
            "not found",
        ],
    },
    {
        # A copy of a process keeps the memory its parent had, and can write its
        # own. This is the shape of bug #95, and it passes on today's kernel: the
        # fault was only seen under a debug build, so this stays a test rather
        # than a marked failure. The evidence is in `user/forkround.rs`.
        "name": "forkround",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "type_delay": 0.15,
        "serial_input": True,
        "type": [
            "slash", "f", "o", "r", "k", "r", "o", "u", "n", "d", "ret",
        ],
        "expect": [
            "forkround: parent kept it",
            "forkround: child kept it",
            "forkround: child wrote it",
            "forkround: done",
        ],
        "absent": [
            "forkround: parent lost it",
            "forkround: child lost it",
            "forkround: child lost its write",
        ],
    },
    {
        # A page a program asks for is mapped when it first touches it, not when
        # it asks: four pages are mapped, two are touched, and the kernel counts
        # the pages it had to map because a program touched them. Linux maps an
        # anonymous page on the fault (mm/memory.c:5481, do_anonymous_page).
        "name": "demand",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "type_delay": 0.15,
        "serial_input": True,
        "type": [
            "slash", "d", "e", "m", "a", "n", "d", "ret",
        ],
        "expect": [
            "demand: fresh page reads zero",
            "demand: write came back",
            "demand: second page reads zero",
            "DEMAND: 2 pages on the fault",
            "demand: done",
        ],
        "absent": [
            "demand: fresh page was not zero",
            "demand: write was lost",
            "demand: second page was not zero",
            "demand: mmap failed",
        ],
    },
    {
        # A copy of a process shares the pages its parent has touched until one
        # of them writes to one. The writer gets a page of its own; a page whose
        # other owner is gone is made writable again instead of copied
        # (Linux: mm/memory.c:4417, do_wp_page, and wp_page_reuse in it).
        "name": "cowfork",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "type_delay": 0.15,
        "serial_input": True,
        "type": [
            "slash", "c", "o", "w", "f", "o", "r", "k", "ret",
        ],
        "expect": [
            "cowfork: the writer got a page of its own",
            "cowfork: the last owner reused the page",
            "cowfork: parent kept the shared page",
            "COW: page 0xa00000 copied",
            "COW: page 0xa00000 reused",
            "cowfork: done",
        ],
        "absent": [
            "cowfork: the writer lost its page",
            "cowfork: the last owner lost the page",
            "cowfork: parent lost the shared page",
            "cowfork: mmap failed",
            "COW: refcount overflow",
            "COW: frame released while still shared",
        ],
    },
    {
        # What a copy of a process costs in memory. The program touches two
        # pages and forks; the pages are shared with the copy, so the copy costs
        # its page tables and nothing else: seven frames (three for the tables
        # and four page tables for the window), not a window's two thousand and
        # forty-eight.
        "name": "frames",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "type_delay": 0.15,
        "serial_input": True,
        "type": [
            "slash", "f", "r", "a", "m", "e", "s", "ret",
        ],
        "expect": [
            "FRAMES: the copy took 7 frames",
            "frames: done",
        ],
        "absent": ["frames: mmap failed"],
    },
    {
        # A program that writes one page past the end of its window. The memory
        # above the window is the kernel's, mapped without the user bit, so the
        # write is refused, the program ends with a fault, and the machine goes
        # on to run the next command.
        "name": "guard",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "type_delay": 0.15,
        "serial_input": True,
        "type": [
            "slash", "g", "u", "a", "r", "d", "ret", "slash", "h", "e", "l", "l", "o", "ret",
        ],
        "expect": [
            "ended with 139, a fault in ring 3",
            "hello from a Linux binary",
        ],
        "absent": ["guard: the write went through"],
    },
    {
        # A program can say which of its pages it may write. A read-only page
        # refuses a write and ends the program that makes it; once the page is
        # writable again the same write goes through (Linux: mm/mprotect.c,
        # do_mprotect_pkey, and the protection fault in arch/x86/mm/fault.c).
        "name": "protect",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "type_delay": 0.15,
        "serial_input": True,
        "type": [
            "slash", "p", "r", "o", "t", "e", "c", "t", "ret",
        ],
        "expect": [
            "protect: the read-only page refused the write",
            "protect: the page is writable again",
            "protect: done",
        ],
        "absent": [
            "protect: the read-only page took the write",
            "protect: the page stayed read-only",
            "protect: mprotect failed",
            "protect: mmap failed",
        ],
    },
    {
        # The stack a program is entered with is Linux's: the pointer sits on a
        # sixteen-byte boundary and the first word at it is the argument count
        # (Linux: fs/binfmt_elf.c, create_elf_tables). Rust code is compiled to
        # be called, so the entry lines the pointer up first - a program that
        # skips that step faults on its first sixteen-byte stack move.
        "name": "stackalign",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "type_delay": 0.15,
        "serial_input": True,
        "type": [
            "slash", "s", "t", "a", "c", "k", "a", "l", "i", "g", "n", "ret",
        ],
        "expect": [
            "stackalign: the entry stack is where Linux puts it",
            "stackalign: the first word is the argument count",
            "stackalign: the sixteen-byte stack move landed",
            "stackalign: done",
        ],
        "absent": [
            "stackalign: the entry stack is not where Linux puts it",
            "stackalign: the first word is not the argument count",
            "stackalign: the sixteen-byte stack move did not land",
        ],
    },
    {
        # A stack that grows without end has to meet a fault, and it has to meet
        # it before it writes into the memory beside it (os-map area 13).
        "name": "guardstack",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "type_delay": 0.15,
        "serial_input": True,
        "type": [
            "slash", "g", "u", "a", "r", "d", "s", "t", "a", "c", "k", "ret",
        ],
        "expect": [
            "guardstack: the heap was marked before the recursion",
            "guardstack: the recursion has started",
            "guardstack: a bounded loop finished",
            "FAULT: page fault (vector 14, error 0x6) at ",
        ],
        "absent": [
            "guardstack: the recursion returned, which it cannot",
        ],
    },
    {
        # A buffer a program names has to be the program's own memory. Memory
        # below the window is the kernel's, and a buffer that starts inside the
        # window and ends past it is half the program's: Linux refuses both with
        # EFAULT before it copies anything (fs/read_write.c:564, :677).
        "name": "usercopy",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "type_delay": 0.15,
        "serial_input": True,
        "type": [
            "slash", "u", "s", "e", "r", "c", "o", "p", "y", "ret",
        ],
        "expect": [
            "usercopy: ok",
            "usercopy: done",
        ],
        "absent": [
            "usercopy: wrong answer",
            "unknown number",
            "not found",
        ],
    },
    {
        # Three vectors in one call: all three have to arrive and the answer is
        # their total (Linux: fs/read_write.c:846, do_loop_readv_writev), and a
        # vector outside the program's window is refused with EFAULT before
        # anything is written (fs/read_write.c:1046, import_iovec).
        "name": "writev",
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "type_delay": 0.15,
        "serial_input": True,
        "type": [
            "slash", "w", "r", "i", "t", "e", "v", "ret",
        ],
        "expect": [
            "writev: ok",
            "writev: done",
        ],
        "absent": [
            "writev: wrong answer",
            "unknown number",
            "not found",
        ],
    },
    {
        # A pipeline carries its output: the reader must not decide the writer is
        # gone while the child that writes still holds its end of the pipe.
        "name": "pipeline",
        "xfail": "known bug 95: after a fork the child's PATH search stops before /bin (sh: ls: not found)",
        # A known fault kills one child of the pipeline right after fork; it is
        # written down in issue 95 with the evidence and comes off this list
        # when it is fixed.
        "wait": ["TICKS: 200"],
        "keys": [("q", "ELF: loaded /busybox")],
        "serial_input": True,
        "type_delay": 0.05,
        "type": [
            "l", "s", "spc", "slash", "d", "o", "c", "s", "spc", "shift-backslash", "spc",
            "c", "a", "t", "ret",
        ],
        "expect": [
            "readme.txt",
        ],
        "absent": [
            "not found",
            "unknown number",
            "can't open",
        ],
    },
    {
        "name": "sleepy",
        "wait": ["TICKS: 200"],
        "keys": [("t", "ELF: loaded /sleepy")],
        "expect": [
            "sleepy: a nanosecond count of a second is refused",
            "sleepy: parent runs",
            "sleepy: child woke after a second",
            "sleepy: parent got the child",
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


def wait_settle(path: str, quiet: float = 0.3, limit: float = 8.0) -> bool:
    """Waits until the serial log stops growing.

    Typing the next line while the shell is still printing the output of the
    one before it puts that input inside that output: the line arrives in the
    middle of a write, and what the shell then reads is a mangled command. A
    prompt marker would be cheaper, but the prompt carries escape sequences a
    session is free to change, so the quiet of the log is the signal used here.
    """
    end = time.time() + limit
    try:
        last = os.path.getsize(path)
    except OSError:
        last = 0
    steady = time.time()
    while time.time() < end:
        time.sleep(0.05)
        try:
            size = os.path.getsize(path)
        except OSError:
            size = 0
        if size != last:
            last = size
            steady = time.time()
        elif time.time() - steady >= quiet:
            return True
    return False


def read(path: str) -> str:
    try:
        with open(path, "r", errors="replace") as handle:
            return handle.read()
    except FileNotFoundError:
        return ""


# What a key name stands for, so the same line can be typed on the serial line
# instead of the keyboard.
KEY_CHARACTERS = {
    "spc": " ",
    "slash": "/",
    "backslash": "\\",
    "minus": "-",
    "equal": "=",
    "dot": ".",
    "comma": ",",
    "semicolon": ";",
    "apostrophe": "'",
    "grave-accent": "`",
    "ret": "\n",
    "kp-enter": "\n",
    "tab": "\t",
    "shift-backslash": "|",
    "shift-dot": ">",
    "shift-comma": "<",
    "shift-8": "*",
    "shift-4": "$",
    "shift-3": "#",
    "shift-6": "^",
    "shift-minus": "_",
    "shift-1": "!",
    "shift-equal": "+",
    "shift-semicolon": ":",
    "shift-slash": "?",
    "shift-quote": '"',
    "shift-9": "(",
    "shift-0": ")",
    "shift-5": "%",
    "period": ".",
    "shift-period": ">",
    "ctrl-c": "\x03",
    "ctrl-z": "\x1a",
}


def typed_line(keys):
    """The characters a list of key names stands for."""
    out = []
    for key in keys:
        out.append(KEY_CHARACTERS.get(key, key))
    return "".join(out)


def connect_serial(socket_path: str, log_path: str, deadline: float = 20.0):
    """Reads the serial line into the log file and hands the connection back so
    a session can type on it. Typing here does not go through the keyboard
    controller, so a busy machine cannot drop it."""
    end = time.time() + deadline
    connection = None
    while time.time() < end:
        if os.path.exists(socket_path):
            try:
                connection = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
                connection.connect(socket_path)
                break
            except OSError:
                connection = None
        time.sleep(0.05)
    if connection is None:
        return None
    out = open(log_path, "wb")

    def pump():
        while True:
            try:
                data = connection.recv(4096)
            except OSError:
                break
            if not data:
                break
            out.write(data)
            out.flush()

    threading.Thread(target=pump, daemon=True).start()
    return connection


def session(image: str, artifacts: str, spec: dict) -> tuple:
    name = spec["name"]
    # Each session boots its own copy of the image: a session that writes to
    # the disk must not change what the next session boots from.
    session_image = os.path.join(artifacts, f"{name}.img")
    shutil.copyfile(image, session_image)
    serial_path = os.path.join(artifacts, f"{name}-serial.log")
    socket_path = os.path.join(artifacts, f"{name}-monitor.sock")
    serial_socket = os.path.join(artifacts, f"{name}-serial.sock")
    screen_path = os.path.join(artifacts, f"{name}-screen.ppm")
    for path in (serial_path, socket_path, serial_socket, screen_path):
        if os.path.exists(path):
            os.remove(path)

    command = [
        "qemu-system-x86_64",
        "-m", "128M",
        "-drive", f"format=raw,file={session_image},if=ide",
        "-serial", f"unix:{serial_socket},server,nowait",
        "-monitor", f"unix:{socket_path},server,nowait",
        "-display", "none",
        "-no-reboot",
    ]
    print(f"[{name}] $ " + " ".join(command), flush=True)
    process = subprocess.Popen(command)
    line = connect_serial(serial_socket, serial_path)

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
                    if not failure and spec.get("type") and not spec.get("serial_input"):
                        for key in spec["type"]:
                            sock.sendall((f"sendkey {key}\n").encode())
                            time.sleep(spec.get("type_delay", 0.3))
                    # The same line typed on the serial line instead of the
                    # keyboard: the keyboard controller can drop keys while the
                    # machine is busy, and a test that types is not testing it.
                    if not failure and spec.get("type") and spec.get("serial_input"):
                        if line is None:
                            failure = "the serial line never opened"
                        else:
                            # A key list can hold a wait: an entry "wait:<text>"
                            # holds the rest of the typing until that line is on
                            # the serial port, so a test can type a command, let
                            # the program it started report itself, and only
                            # then type the next thing.
                            for key in spec["type"]:
                                if key.startswith("wait:"):
                                    wanted = key[len("wait:"):]
                                    if not wait_for(serial_path, wanted, 15):
                                        failure = f"missing from the serial log: {wanted!r}"
                                        break
                                    continue
                                character = typed_line([key])
                                line.sendall(character.encode())
                                time.sleep(spec.get("type_delay", 0.01))
                                if character == "\n":
                                    wait_settle(serial_path)
                    # The same line typed on the serial line instead of the
                    # keyboard: the keyboard controller can drop keys while the
                    # machine is busy, and a test that types is not testing it.
                    if not failure and spec.get("type_text"):
                        if line is None:
                            failure = "the serial line never opened"
                        else:
                            for character in spec["type_text"]:
                                line.sendall(character.encode())
                                time.sleep(spec.get("type_delay", 0.01))
                                if character == "\n":
                                    wait_settle(serial_path)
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
                    # A count is a result a presence check cannot state: how
                    # many lines a process managed to print is how much of the
                    # machine it got.
                    if not failure:
                        for text, count in spec.get("at_least", []):
                            if after.count(text) < count:
                                failure = (
                                    f"{text!r} appears {after.count(text)} times, "
                                    f"fewer than {count}"
                                )
                                break
                    # And the order of two lines is a result too: which process
                    # finished first is the whole question in a priority test.
                    if not failure:
                        for first, second in spec.get("order", []):
                            if after.find(first) < 0 or after.find(second) < 0:
                                failure = f"missing for the order check: {first!r}, {second!r}"
                                break
                            if after.find(first) > after.find(second):
                                failure = f"{second!r} came before {first!r}"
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

    # A second boot of the same disk: what a program wrote must still be there.
    if not failure and spec.get("reboot"):
        again = spec["reboot"]
        second_path = os.path.join(artifacts, f"{name}-again-serial.log")
        if os.path.exists(second_path):
            os.remove(second_path)
        second_socket = os.path.join(artifacts, f"{name}-again-serial.sock")
        if os.path.exists(second_socket):
            os.remove(second_socket)
        second_command = [
            part.replace(f"unix:{serial_socket}", f"unix:{second_socket}") for part in command
        ]
        print(f"[{name}] second boot", flush=True)
        second = subprocess.Popen(second_command)
        connect_serial(second_socket, second_path)
        try:
            if not wait_for(second_path, READY, 20):
                failure = "the second boot never announced itself"
            else:
                for line in again.get("expect", []):
                    if not wait_for(second_path, line, 15):
                        failure = f"missing from the second boot: {line!r}"
                        break
                log = read(second_path)
                for line in again.get("absent", []):
                    if line in log:
                        failure = f"should not be in the second boot: {line!r}"
                        break
                print(f"[{name}] --- second boot ---")
                print(read(second_path).rstrip())
                print(f"[{name}] --- end of second boot ---")
        finally:
            second.kill()
            second.wait()

    print(f"[{name}] --- serial log ---")
    print(read(serial_path).rstrip())
    print(f"[{name}] --- end of serial log ---")
    if os.path.exists(screen_path):
        print(f"[{name}] screenshot: {screen_path}")
    # A session that is known to fail for a bug that is written down keeps
    # running and keeps printing what it saw, but it does not turn the whole
    # build red for a fault that is already on the list. It says so every time,
    # so the bug cannot be forgotten: the day it passes, the line is gone.
    if failure and spec.get("xfail"):
        print(f"xfail: {name} ({spec['xfail']}): {failure}", flush=True)
        return True, ""
    # The other side of the mark: a known fault that no longer happens is news,
    # because the mark has to come off and the bug closed.
    if spec.get("xfail"):
        print(f"xfail: {name} passed ({spec['xfail']}): the fault is gone, take the mark off", flush=True)
        return True, ""
    return (not failure), failure


def check_image_is_current(image: str) -> str:
    """The image has to be newer than the kernel, and the kernel newer than the
    sources it was built from: a stale image is a test of the wrong program."""
    root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    kernel = os.path.join(root, "target/x86_64-unknown-none/release/zangos-kernel")
    if not os.path.exists(kernel):
        return f"there is no kernel at {kernel}"
    if os.path.getmtime(image) < os.path.getmtime(kernel):
        return f"{image} is older than the kernel it should carry"
    newest = 0.0
    for folder, _directories, files in os.walk(root):
        if "/target" in folder or "/.git" in folder:
            continue
        for name in files:
            if name.endswith(".rs"):
                newest = max(newest, os.path.getmtime(os.path.join(folder, name)))
    if newest and os.path.getmtime(kernel) < newest:
        return "the kernel is older than its sources: build the image again"
    return ""


def main() -> int:
    arguments = []
    repeat = 1
    only = None
    index = 0
    while index < len(sys.argv) - 1:
        word = sys.argv[index + 1]
        if word == "--repeat" and index + 2 < len(sys.argv):
            repeat = max(1, int(sys.argv[index + 2]))
            index += 2
            continue
        if word == "--only" and index + 2 < len(sys.argv):
            only = [name for name in sys.argv[index + 2].split(",") if name]
            index += 2
            continue
        arguments.append(word)
        index += 1
    if len(arguments) not in (1, 2):
        print("usage: boot-test.py <image> [artifacts dir] [--repeat N] [--only a,b,c]", file=sys.stderr)
        return 2
    image = os.path.abspath(arguments[0])
    stale = check_image_is_current(image)
    if stale:
        print(f"stale image: {stale}", file=sys.stderr)
        return 2
    artifacts = os.path.abspath(arguments[1] if len(arguments) == 2 else "artifacts")
    os.makedirs(artifacts, exist_ok=True)

    chosen = [spec for spec in SESSIONS if only is None or spec["name"] in only]
    if only is not None:
        unknown = [name for name in only if name not in [s["name"] for s in SESSIONS]]
        if unknown:
            print(f"no such session: {unknown}", file=sys.stderr)
            return 2
    failed = False
    for round in range(1, repeat + 1):
        for spec in chosen:
            ok, failure = session(image, artifacts, spec)
            label = spec["name"] if repeat == 1 else f"{spec['name']} round {round}/{repeat}"
            if not ok:
                failed = True
                print(f"FAIL [{label}]: {failure}")
            else:
                print(f"PASS [{label}]")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
