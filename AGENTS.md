# How ZangOS is worked on

ZangOS is our own operating system, written from scratch in Rust, with the current Linux stable line
(7.3.10)
as the compatibility target: a real Linux program should run on it without being rebuilt. These
rules are the contract for anyone, human or agent, committing here.

## 1. Our own Rust only

Every line is written for this project. No vendored code, no snippets pasted from a blog, a textbook
or another kernel, no generated code committed without the generator in the repository.

## 2. Linux is the specification, not the source

Linux is the reference for interfaces and behaviour: system-call numbers and semantics, structure
layouts fixed by an ABI, hardware register meanings, the ELF format. Reading it to answer "what does
this interface actually do" is expected.

It is not there to be translated. Copying its C into Rust, or renaming it line by line, is
forbidden. Where a structure has to match a documented ABI, write our own definition from the
documented field order and say in the commit message which document fixes it. Never place Linux
source, or a copy of any part of it, inside this clone.

## 3. License

MIT, copyright Shaikh Fardin, in `LICENSE`. A dependency whose license is not compatible with MIT
(GPL, AGPL, SSPL, or no license at all) cannot be added.

## 4. Dependencies

The kernel has none today: `core` and the toolchain, nothing else. A dependency is added only when
the work cannot reasonably be done without it, and the commit message says why.

## 5. Every claim is proved by `./x test`

The boot test builds the image, boots it in QEMU, waits for the kernel to announce itself, types
keys through the monitor, and fails unless the expected lines appear on the serial port. A piece of
work is finished when the test requires it, and a change is not "done" without a green run on the
runner. A screenshot or a summary is never a substitute for the test.

## 6. `main` is protected

No direct pushes, no force pushes, no deletions. Every change lands through a branch and a pull
request whose `verify` check is green. The head branch deletes itself on merge.

## 7. Commits

One piece of work per commit. The message says what changed and why; a bug fix says what was wrong.
The author and committer are the repository owner's account, and no tool or agent name appears in
the author, the committer, the message or a pull request.

A commit has one author and no co-author: no `Co-authored-by` trailer, and no other name in the
author, the committer, the message, the title of a pull request or its body. A tool that helped
write a change is not part of who wrote it, and a name beside the owner's on a commit says
otherwise to everyone who reads the history.

## 8. Honest status

`README.md` says what works today and what does not, `PROGRESS.md` records what each milestone
proved and the command that proves it, and `ROADMAP.md` says what is next. A failing run stays
public. Nothing is described as working before the test shows it.

## 9. Scope

Do what was asked, and nothing else. An idea that is not in the task goes in `ROADMAP.md`, not into
the change.

## 10. Folders that are ours, and the ones that hold no code yet

`user/` holds our test programs (the small Linux binaries the boot test runs). It
is not a folder Linux has: it is ours, and it stays.

Every other folder is named after the one Linux keeps that code in, and
`Documentation/where-code-goes.md` says which file belongs where. A folder this
kernel has no code for yet is not empty and not a `.gitkeep`: it holds a
`README.md` that says what Linux keeps there and what will land in it. 184
folders exist today; 26 hold code and 158 hold only that README.

## 11. The tree is checked before every pull request

Two commands, run on the branch, before the pull request goes up:

```sh
python3 scripts/tree-check.py --files
python3 scripts/tree-check.py --strict
```

The first says how many of our files sit at the path Linux keeps them at, and
how many are somewhere else. The second says whether each file's job matches the
Linux file it is named after. `wrong place 0` is the pass mark; a file that is
deliberately ours (`user/`, `scripts/`, the image builder) is listed as ours by
design, not as a failure. The counts in the pull request body are the output of
these two commands, not a memory of the last run.
