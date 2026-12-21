#!/usr/bin/env python3
"""Keeps Rust source files at or under 500 lines.

Files that were already longer when the check was added are listed in
baseline.txt with their size at the time. Such a file may not grow past its
listed size, and once it shrinks its entry must be lowered too, so it never
grows back. A file at or under the limit drops off the list. Any file not
listed must stay at or under the limit.

    python3 scripts/file-size/check.py           # check (CI runs this)
    python3 scripts/file-size/check.py --update  # lower or drop entries
"""

import pathlib
import sys

LIMIT = 500
ROOT = pathlib.Path(__file__).resolve().parents[2]
BASELINE = pathlib.Path(__file__).with_name("baseline.txt")
SKIP = {"target", ".git"}


def rust_files():
    for path in sorted(ROOT.rglob("*.rs")):
        rel = path.relative_to(ROOT)
        if not SKIP.intersection(rel.parts):
            yield rel.as_posix(), len(path.read_text(encoding="utf-8").splitlines())


def read_baseline():
    entries = {}
    for line in BASELINE.read_text(encoding="utf-8").splitlines():
        line = line.split("#", 1)[0].strip()
        if line:
            name, size = line.rsplit(maxsplit=1)
            entries[name] = int(size)
    return entries


def write_baseline(entries):
    header = (
        "# Rust files allowed over the 500-line limit, with the most lines each may\n"
        "# have. Numbers only go down: split a file, then run\n"
        "#   python3 scripts/file-size/check.py --update\n"
        "# Never add a file here or raise a number.\n"
    )
    body = "".join(f"{name} {size}\n" for name, size in sorted(entries.items(), key=lambda e: -e[1]))
    BASELINE.write_text(header + body, encoding="utf-8")


def main():
    update = "--update" in sys.argv[1:]
    baseline = read_baseline()
    sizes = dict(rust_files())
    errors, stale = [], {}

    for name, size in sizes.items():
        allowed = baseline.get(name, LIMIT)
        if size > allowed:
            if name in baseline:
                errors.append(f"{name}: {size} lines, more than its {allowed} in baseline.txt. Split it rather than grow it.")
            else:
                errors.append(f"{name}: {size} lines, over the {LIMIT}-line limit. Split it into smaller modules.")
        elif name in baseline and size < allowed:
            stale[name] = size
    for name in baseline:
        if name not in sizes:
            stale[name] = 0

    if stale and update:
        for name, size in stale.items():
            if size <= LIMIT:
                baseline.pop(name)
            else:
                baseline[name] = size
        write_baseline(baseline)
        print(f"baseline.txt updated for {len(stale)} file(s).")
        stale = {}

    for name, size in stale.items():
        now = f"{size} lines" if size else "gone"
        errors.append(f"{name}: now {now}, below its {baseline[name]} in baseline.txt. "
                      "Run `python3 scripts/file-size/check.py --update` to lock in the progress.")

    over = sum(1 for name, size in sizes.items() if size > LIMIT)
    print(f"{over} Rust file(s) over {LIMIT} lines, {len(baseline)} allowed by baseline.txt.")
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
