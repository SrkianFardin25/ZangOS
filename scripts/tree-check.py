#!/usr/bin/env python3
"""Compare this repository's tree with the Linux 7.3.10 tree.

Linux is the shape this kernel is laid out in, at the top level and inside the
folders where we have code. This prints what matches, what Linux has that we do
not, what we keep in a different place than Linux does, and what is ours alone.

Every line starts with one of:

    MATCH        the same path is in both trees
    MISSING      Linux has this path and we do not
    WRONG PLACE  we have this path, and Linux keeps that name elsewhere
    EXTRA        we have this path, and Linux has no such name anywhere

The comparison is of folders: this is about where code sits, and our files are
Rust where Linux's are C, so comparing file names would say nothing. MATCH is by
path. WRONG PLACE and EXTRA are by folder name, so a folder that moved shows up
with the place Linux gives it. MISSING is reported for the top level and one
level inside the folders we have, which is as far as a comparison stays useful
while most of Linux is not here yet.

The Linux side is a listing of the tarball - `tar -t` output, folders ending in
a slash - and the one committed at `Documentation/linux-folders.txt` is used
unless --listing names another. An extracted tree (--linux, default
$LINUX_TREE or /workspace/linux-ref/linux-7.3.10) is only a fallback for a
checkout that has no committed listing, and it is refused when it is missing a
top-level folder this repository has: a partial tree answers a different
question than the one asked, and a number from it looks like an answer. With no
Linux side at all, this exits 2 and compares nothing: it never guesses.

Two modes:

    --strict   only what we have: every folder of ours is where Linux keeps it,
               and inside a folder of ours the folder names are names Linux
               uses at that level. A folder that is ours by design (user/,
               .github/, .cargo/
               document explains) is allowed and reported as OURS. This is the
               gate: it exits 1 when something is in the wrong place, so a
               commit is caught before it is pushed.
    --gap      the whole Linux tree against ours, as a list of what is missing.
               Information only; it always exits 0.
    --summary  the baseline, top-level folder by top-level folder: how many
               folders Linux has under each, how many of those we have at the
               same path, and the share. Information only; it always exits 0.
    --missing FOLDER
               every folder Linux has under FOLDER that we do not have at the
               same path, one per line, ready for `xargs mkdir -p`.
    --files    where each of our source files sits against the file Linux keeps
               there: same path, elsewhere (with the place Linux gives it), or
               ours. --all also lists the ones that are already in place.

Usage: tree-check.py [--strict | --gap | --summary | --missing FOLDER | --files] [--linux PATH | --listing FILE] [--repo PATH]
Exit: 0 when the comparison ran, 1 when --strict found something in the wrong
place, 2 when the Linux side is not there.
"""

import argparse
import os
import sys

SKIP = {".git", "target", "artifacts", "node_modules", "__pycache__"}

# Folders that are ours and have no place in Linux's tree: the test programs
# (Linux has no user/) and the repository's own machinery.
OURS = {"user", ".github", ".cargo"}


def linux_from_tree(root):
    """Every folder under an extracted Linux tree, relative to it."""
    paths = set()
    for directory, folders, _ in os.walk(root):
        folders[:] = [f for f in folders if f not in SKIP]
        for name in folders:
            paths.add(os.path.relpath(os.path.join(directory, name), root))
    return paths


def linux_from_listing(path):
    """Every folder in a `tar -t` listing of the Linux tarball.

    A listing marks a folder with a trailing slash, and a symlink to a folder
    with none, so only the entries written as folders are taken.
    """
    paths = set()
    with open(path, "r", errors="replace") as handle:
        for line in handle:
            line = line.strip()
            # A listing that lives in the repository carries a header saying
            # where it came from and how to regenerate it; the lines of that
            # header are not paths.
            if not line or line.startswith("#"):
                continue
            if not line.endswith("/"):
                continue
            parts = line.rstrip("/").split("/")
            if parts and parts[0].startswith("linux-"):
                # The tarball's own top folder is not a folder of the tree, and
                # leaving it in made the comparison ask for a folder named after
                # the release.
                parts = parts[1:]
            line = "/".join(parts)
            if line and line not in SKIP:
                paths.add(line)
    return paths


def ours(root):
    """Every folder of ours, relative to the repository root."""
    paths = set()
    for directory, folders, _ in os.walk(root):
        folders[:] = [f for f in folders if f not in SKIP]
        for name in folders:
            paths.add(os.path.relpath(os.path.join(directory, name), root))
    return paths


# Files of ours that have no counterpart to move to, named one by one because
# the folder they sit in is one Linux has. `main.rs` is the crate root, which is
# a build-system thing in Rust the way `mod.rs` is, not a layout choice; the
# kernel's system-call table is ours, and Linux spreads the same work over
# `arch/x86/entry/syscalls/` and the files that implement each call.
OUR_FILES = {"main.rs", "kernel/syscall.rs"}


def is_our_file(path):
    return path in OUR_FILES


def is_ours(path):
    """Whether a path is one we keep on purpose where Linux has none."""
    if path in OURS:
        return True
    return any(path == allowed or path.startswith(allowed + "/") for allowed in OURS)


def strict(mine, linux):
    """Every folder of ours where Linux keeps it, and its children by Linux's names."""
    wrong = []
    match = 0
    ours = 0
    for path in sorted(mine):
        if path in linux:
            match += 1
            continue
        if is_ours(path):
            ours += 1
            continue
        wrong.append(path)

    # Inside a folder of ours that Linux has, the folder names have to be names
    # Linux uses at that level: a folder in the wrong place is caught here even
    # when its own path is new.
    for path in sorted(mine):
        if path not in linux or is_ours(path):
            continue
        for child in sorted(mine):
            if not child.startswith(path + "/") or child.count("/") != path.count("/") + 1:
                continue
            if child not in linux and not is_ours(child):
                wrong.append(child)

    for path in sorted(set(wrong)):
        places = sorted(
            (p for p in linux if os.path.basename(p) == os.path.basename(path)),
            key=lambda p: (p.count("/"), p),
        )
        note = f"  (Linux: {places[0]})" if places else "  (Linux has no such folder)"
        print(f"WRONG PLACE  {path}{note}")
    print()
    print(f"match {match}  ours by design {ours}  wrong place {len(set(wrong))}")
    return 1 if wrong else 0


def gap(mine, linux):
    """The whole Linux tree against ours: what Linux has that we do not."""
    by_name = {}
    for path in linux:
        by_name.setdefault(os.path.basename(path), []).append(path)

    match = wrong = extra = missing = 0
    for path in sorted(mine):
        if path in linux:
            match += 1
            continue
        if is_ours(path):
            continue
        # The place Linux gives a name: the shallowest path with that name, so a
        # top-level folder is not reported against a documentation page that
        # happens to share its name.
        places = sorted(
            by_name.get(os.path.basename(path), []), key=lambda p: (p.count("/"), p)
        )
        if places:
            wrong += 1
            print(f"WRONG PLACE  {path}  (Linux: {places[0]})")
        else:
            extra += 1
            print(f"EXTRA        {path}")

    top = sorted(p for p in linux if "/" not in p and not p.startswith("."))
    for path in top:
        if path not in mine:
            missing += 1
            print(f"MISSING      {path}")
    for path in sorted(
        p for p in linux if p.count("/") == 1 and not p.startswith(".")
    ):
        parent = path.split("/")[0]
        if parent in mine and path not in mine:
            missing += 1
            print(f"MISSING      {path}")

    print()
    print(f"match {match}  missing {missing}  wrong place {wrong}  extra {extra}")
    return 0


def linux_files_from_listing(path):
    """Every file in a `tar -t` listing of the Linux tarball, relative to it."""
    files = []
    with open(path, "r", errors="replace") as handle:
        for line in handle:
            line = line.strip()
            if not line or line.endswith("/"):
                continue
            parts = line.split("/")
            if parts and parts[0].startswith("linux-"):
                parts = parts[1:]
            if not parts or parts[0] in SKIP:
                continue
            files.append("/".join(parts))
    return files


def our_files(root):
    """Every source file of ours: the ones a program is written in."""
    found = []
    for directory, folders, names in os.walk(root):
        folders[:] = [f for f in folders if f not in SKIP]
        for name in names:
            if name.endswith(".rs") or name.endswith(".S"):
                found.append(os.path.relpath(os.path.join(directory, name), root))
    return sorted(found)


def stem(path):
    """The name without its extension: Linux writes `core.c` where we write
    `core.rs`, so the stem is what the two trees can be compared on."""
    name = os.path.basename(path)
    return name.rsplit(".", 1)[0]


# The extensions a program is written in. Linux's tree also holds docs (.rst),
# its own test programs (tools/, samples/) and configuration; none of those is a
# place one of our source files could belong, and matching a stem against them
# says nothing.
SOURCE_SUFFIXES = (".c", ".h", ".S", ".s", ".rs", ".inc")
# Folders of Linux's tree that are not kernel source: its own tooling, its
# samples and its documentation. A stem matching there is a coincidence.
NOT_KERNEL_SOURCE = ("tools/", "samples/", "Documentation/")


def is_source(path):
    return path.endswith(SOURCE_SUFFIXES)


def files(mine, linux, show_all):
    """Where each of our source files sits, against the file Linux keeps there.

    SAME PATH   Linux has a source file with the same stem in the same folder
    ELSEWHERE   Linux has that stem in another folder (the place it gives it,
                one in the same top-level area first)
    MODULE      a Rust module file (`mod.rs`): Rust's way of naming a folder's
                module, which Linux has no equivalent of
    OURS        Linux has no source file with that stem: our own code
    OURS BY DESIGN  a folder we keep on purpose (user/, scripts/)
    """
    by_stem = {}
    for path in linux:
        if not is_source(path) or path.startswith(NOT_KERNEL_SOURCE):
            continue
        by_stem.setdefault(stem(path), []).append(path)
    at_path = elsewhere = ours = design = module = 0
    for path in mine:
        if is_ours(path) or is_our_file(path):
            design += 1
            if show_all:
                print(f"OURS BY DESIGN  {path}")
            continue
        folder = os.path.dirname(path)
        places = by_stem.get(stem(path), [])
        here = [p for p in places if os.path.dirname(p) == folder]
        if here:
            at_path += 1
            if show_all:
                print(f"SAME PATH       {path}  (Linux: {here[0]})")
            continue
        if os.path.basename(path) in ("mod.rs", "mod.S"):
            module += 1
            if show_all:
                print(f"MODULE          {path}")
            continue
        # A stem on its own is not evidence, and neither are two shared path
        # parts inside an area as large as arch/x86. A file counts as elsewhere
        # only when Linux keeps that stem in a folder that is ours or sits under
        # it: drivers/tty/port.rs against drivers/tty/serial/port.c is a move to
        # make, while arch/x86/include/context.rs against
        # arch/x86/kernel/fpu/context.h is two files that happen to share a name.
        mine_parts = path.split("/")[:-1]
        credible = []
        if len(mine_parts) >= 2:
            for place in places:
                parts = place.split("/")[:-1]
                shared = 0
                for a, b in zip(mine_parts, parts):
                    if a != b:
                        break
                    shared += 1
                if shared < 2:
                    continue
                # One folder has to be the other, or under it.
                if len(parts) == shared or len(mine_parts) == shared:
                    credible.append((shared, place))
        if credible:
            elsewhere += 1
            credible.sort(key=lambda item: (-item[0], item[1].count("/"), item[1]))
            print(f"ELSEWHERE       {path}  (Linux: {credible[0][1]})")
            continue
        ours += 1
        if show_all:
            print(f"OURS            {path}")
    print()
    print(
        f"files {len(mine)}  same path {at_path}  elsewhere {elsewhere}  "
        f"module files {module}  ours {ours}  ours by design {design}"
    )
    return 0


def missing_under(mine, linux, prefix):
    """Every folder Linux has under `prefix` that we do not have at the same path.

    One path per line, in tree order, ready to be laid out:
    `tree-check.py --missing drivers/net | xargs -r mkdir -p`.
    """
    prefix = prefix.strip("/")
    if not prefix:
        print("tree-check: --missing needs a folder, such as drivers/net", file=sys.stderr)
        return 2
    found = 0
    for path in sorted(p for p in linux if p == prefix or p.startswith(prefix + "/")):
        if path not in mine:
            print(path)
            found += 1
    print(f"# {found} missing under {prefix}", file=sys.stderr)
    return 0


def summary(mine, linux):
    """The structure we have against Linux's, top-level folder by top-level folder.

    The baseline a level of work is planned from: for each folder Linux has at
    the top, how many folders sit under it, how many of those we already have at
    the same path, and how many are still missing.
    """
    counted = {}
    for path in linux:
        top = path.split("/")[0]
        counted.setdefault(top, [0, 0])
        counted[top][0] += 1
        if path in mine:
            counted[top][1] += 1
    rows = []
    for top, (total, have) in counted.items():
        if top.startswith(".") and top not in mine:
            continue
        rows.append((have == 0, -total, top, total, have))
    rows.sort()
    print(f"{'folder':34s} {'linux':>6s} {'ours':>6s} {'missing':>8s}  share")
    for _, neg, top, total, have in rows:
        share = 100.0 * have / total if total else 0.0
        print(f"{top:34s} {total:6d} {have:6d} {total - have:8d}  {share:5.1f}%")
    total = sum(t for _, _, _, t, _ in rows)
    have = sum(h for _, _, _, _, h in rows)
    print()
    print(f"{'total':34s} {total:6d} {have:6d} {total - have:8d}  {100.0 * have / total:5.1f}%")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--linux", default=os.environ.get("LINUX_TREE"))
    parser.add_argument("--listing")
    parser.add_argument("--strict", action="store_true")
    parser.add_argument("--gap", action="store_true")
    parser.add_argument("--summary", action="store_true")
    parser.add_argument("--missing", metavar="FOLDER")
    parser.add_argument("--files", action="store_true")
    parser.add_argument("--all", action="store_true", help="with --files, list every file")
    parser.add_argument("--repo", default=os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    args = parser.parse_args()

    committed = os.path.join(args.repo, "Documentation", "linux-folders.txt")
    if args.listing:
        if not os.path.exists(args.listing):
            print(f"tree-check: no listing at {args.listing}", file=sys.stderr)
            return 2
        listing = args.listing
        linux = linux_from_listing(listing)
    elif not args.linux and os.path.exists(committed):
        listing = committed
        linux = linux_from_listing(listing)
    else:
        listing = None
        root = args.linux or "/workspace/linux-ref/linux-7.3.10"
        if not os.path.isdir(root):
            print(
                f"tree-check: no Linux tree at {root} and no listing at {committed}. "
                f"Pass --linux PATH, or a `tar -t` listing of the tarball with "
                f"--listing FILE.",
                file=sys.stderr,
            )
            return 2
        linux = linux_from_tree(root)

    mine = ours(args.repo)
    if listing is None:
        # The fallback is a tree somebody extracted, and an extraction is
        # usually part of the tarball: only the folders that were needed were
        # unpacked. A folder of ours that Linux names and the tree does not have
        # is the sign of that, and it makes every verdict below a guess, so the
        # check stops instead of printing a number that reads like an answer.
        absent = sorted(
            path
            for path in mine
            if "/" not in path and path not in OURS and not os.path.isdir(os.path.join(root, path))
        )
        if absent:
            print(
                f"tree-check: the tree at {root} is not the whole tarball: it has no "
                f"{', '.join(absent)}. Pass a `tar -t` listing with --listing FILE, or "
                f"leave the committed Documentation/linux-folders.txt in place.",
                file=sys.stderr,
            )
            return 2
    # What was compared against, and how much of it: an extracted tree that is
    # only part of the tarball shows up here as a small number, not as a wrong
    # answer.
    source = listing or args.linux or "/workspace/linux-ref/linux-7.3.10"
    # How much of Linux's tree is here, in one line: the folders Linux has, how
    # many folders we have, and how many of ours sit at a path Linux also has.
    # The last number is the one the table totals, so the two cannot be read as
    # a disagreement.
    at_linux_path = sum(1 for path in mine if path in linux)
    print(
        f"# {source}: {len(linux)} folders in Linux; we have {len(mine)} folders, "
        f"{at_linux_path} of them at a path Linux has"
    )
    if args.strict:
        return strict(mine, linux)
    if args.summary:
        return summary(mine, linux)
    if args.files:
        if args.listing is None and not args.linux:
            print(
                "tree-check: --files needs a full `tar -t` listing of the tarball "
                "(the committed Documentation/linux-folders.txt holds folders only). "
                "Pass --listing FILE or --linux PATH.",
                file=sys.stderr,
            )
            return 2
        source_files = (
            linux_files_from_listing(listing)
            if listing
            else [
                os.path.relpath(os.path.join(d, n), args.linux or "/workspace/linux-ref/linux-7.3.10")
                for d, _, names in os.walk(args.linux or "/workspace/linux-ref/linux-7.3.10")
                for n in names
            ]
        )
        return files(our_files(args.repo), source_files, args.all)
    if args.missing:
        return missing_under(mine, linux, args.missing)
    return gap(mine, linux)


if __name__ == "__main__":
    sys.exit(main())
