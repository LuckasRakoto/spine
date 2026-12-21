#!/usr/bin/env python3
"""Keeps every source file at or under 500 lines, with no exceptions.

Rust files, and the Python, shell and PowerShell scripts, are checked
wherever they are in the repository (build output and .git aside). A file
that grows past the limit has to be split into smaller modules.

    python3 scripts/file-size/check.py   # check (CI runs this)
"""

import pathlib
import sys

LIMIT = 500
ROOT = pathlib.Path(__file__).resolve().parents[2]
EXTENSIONS = {".rs", ".py", ".sh", ".ps1"}
SKIP = {"target", ".git"}


def source_files():
    for path in sorted(ROOT.rglob("*")):
        rel = path.relative_to(ROOT)
        if path.suffix in EXTENSIONS and path.is_file() and not SKIP.intersection(rel.parts):
            yield rel.as_posix(), len(path.read_text(encoding="utf-8").splitlines())


def main():
    sizes = dict(source_files())
    over = {name: size for name, size in sizes.items() if size > LIMIT}
    print(f"{len(sizes)} source file(s) checked, {len(over)} over {LIMIT} lines.")
    for name, size in sorted(over.items(), key=lambda e: -e[1]):
        print(f"{name}: {size} lines, over the {LIMIT}-line limit. Split it into smaller modules.", file=sys.stderr)
    return 1 if over else 0


if __name__ == "__main__":
    sys.exit(main())
