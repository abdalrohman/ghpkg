#!/usr/bin/env python3
"""Warn >600, fail >1000 non-test lines; exceptions ratchet down only.

Exceptions file: scripts/file-size-exceptions.txt, lines: path ceiling
Test files (tests.rs, *_tests.rs, tests/) limit 1000.
"""

import pathlib
import sys

WARN, HARD, TEST_HARD = 600, 1000, 1000
EXCLUDE = ("target/",)
root = pathlib.Path(".")
exc: dict[str, int] = {}
exc_path = root / "scripts/file-size-exceptions.txt"
if exc_path.exists():
    for raw in exc_path.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if line and not line.startswith("#"):
            path_str, ceiling = line.rsplit(None, 1)
            exc[path_str] = int(ceiling)

fail = False
for f in sorted(root.rglob("*.rs")):
    s = f.as_posix()
    if any(s.startswith(e) or f"/{e}" in s for e in EXCLUDE):
        continue
    lines = f.read_text(encoding="utf-8", errors="replace").splitlines()
    n = 0
    in_block_comment = False
    for line in lines:
        stripped = line.strip()
        if not in_block_comment and stripped.startswith("#[cfg(test)]"):
            break
        if "/*" in stripped and "*/" not in stripped:
            in_block_comment = True
        if "*/" in stripped:
            in_block_comment = False
        if stripped:
            n += 1
    is_test = f.name == "tests.rs" or f.name.endswith("_tests.rs") or "/tests/" in s
    limit = TEST_HARD if is_test else HARD
    ceiling_val = exc.get(s)
    if ceiling_val is not None:
        if n > ceiling_val:
            print(f"FAIL {s}: {n} > exception ceiling {ceiling_val} (ratchet down only)")
            fail = True
        elif n <= limit:
            print(f"NOTE {s}: {n} now under limit; remove exception")
        continue
    if n > limit:
        print(f"FAIL {s}: {n} > {limit}")
        fail = True
    elif not is_test and n > WARN:
        print(f"WARN {s}: {n} > {WARN}")

sys.exit(1 if fail else 0)
