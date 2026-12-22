#!/usr/bin/env python3
"""Runs the shell loop that shows #95 until it fails.

A forked child sometimes reports a command it can see as "not found" and
exits 127 without asking the kernel for anything (see issue #95). The
symlink-loop session shows it about once in six runs, so this runs that
session repeatedly and stops at the first failure, keeping its log.

Usage: repro-fork.py <image> [artifacts dir] [rounds]
"""
import importlib.util
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("boot_test", os.path.join(HERE, "boot-test.py"))
boot = importlib.util.module_from_spec(spec)
spec.loader.exec_module(boot)


def main() -> int:
    if len(sys.argv) not in (2, 3, 4):
        print("usage: repro-fork.py <image> [artifacts dir] [rounds]", file=sys.stderr)
        return 2
    image = os.path.abspath(sys.argv[1])
    artifacts = os.path.abspath(sys.argv[2] if len(sys.argv) > 2 else "artifacts")
    rounds = int(sys.argv[3]) if len(sys.argv) > 3 else 10
    session = [one for one in boot.SESSIONS if one["name"] == "symlink-loop"][0]
    os.makedirs(artifacts, exist_ok=True)
    failures = 0
    for round_number in range(1, rounds + 1):
        ok, failure = boot.session(image, artifacts, session)
        if ok:
            print(f"round {round_number}: the loop ran to the end", flush=True)
            continue
        failures += 1
        print(f"round {round_number}: FAILED - {failure}", flush=True)
        print(f"round {round_number}: the log is {artifacts}/symlink-loop-serial.log", flush=True)
    print(f"{rounds - failures} of {rounds} rounds passed")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
