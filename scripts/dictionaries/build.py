#!/usr/bin/env python3
"""Builds the spelling dictionaries in assets/dictionaries/.

They come from the npm packages dictionary-en, dictionary-en-gb and
dictionary-fr (Hunspell files). American and British English share the same
affix rules, so their word lists are joined: both spellings are accepted.

    npm pack dictionary-en@4.0.0 dictionary-en-gb@3.0.0 dictionary-fr@3.0.0
    # unpack each one, then:
    python3 scripts/dictionaries/build.py EN_DIR EN_GB_DIR FR_DIR
"""

import gzip
import pathlib
import sys

OUT = pathlib.Path(__file__).resolve().parents[2] / "assets" / "dictionaries"


def words(folder):
    """The entries of a .dic file, without the count on its first line."""
    return (folder / "index.dic").read_text(encoding="utf-8").splitlines()[1:]


def write(name, text):
    # mtime=0: the same input always gives the same file.
    (OUT / name).write_bytes(gzip.compress(text.encode("utf-8"), 9, mtime=0))


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    us, gb, fr = (pathlib.Path(a) for a in sys.argv[1:])
    affixes = (us / "index.aff").read_text(encoding="utf-8")
    if affixes != (gb / "index.aff").read_text(encoding="utf-8"):
        sys.exit("The American and British affix rules differ: their word lists can't be joined.")
    english = sorted({w for w in words(us) + words(gb) if w.strip()})
    OUT.mkdir(parents=True, exist_ok=True)
    write("en.aff.gz", affixes)
    write("en.dic.gz", "\n".join([str(len(english)), *english]) + "\n")
    write("fr.aff.gz", (fr / "index.aff").read_text(encoding="utf-8"))
    write("fr.dic.gz", (fr / "index.dic").read_text(encoding="utf-8"))
    for folder, name in ((us, "LICENSE-en.txt"), (gb, "LICENSE-en-gb.txt"), (fr, "LICENSE-fr.txt")):
        text = (folder / "license").read_text(encoding="utf-8")
        (OUT / name).write_text(text, encoding="utf-8", newline="\n")


if __name__ == "__main__":
    main()
