"""Apply a line-level comment translation map.

Usage:
    python apply_cmtmap.py <repo-root> <map.json> [--check]

Map format: { "relative/path": { "exact old line": "new line", ... } }

We replace whole lines, exactly, which keeps the rewrite mechanical and
reviewable: the code is never retyped, only the comment lines it targets.
Anything not in the map is left byte-identical.

--check reports leftovers without writing (used to spot missed lines).
"""

import json
import re
import sys
from pathlib import Path

CJK = re.compile(r"[\u4e00-\u9fff]")


def main() -> int:
    root = Path(sys.argv[1])
    map_path = Path(sys.argv[2])
    check_only = "--check" in sys.argv

    mapping = json.loads(map_path.read_text(encoding="utf-8"))

    total_hits = 0
    problems = []

    for rel, pairs in mapping.items():
        path = root / rel
        if not path.exists():
            problems.append(f"missing file: {rel}")
            continue

        raw = path.read_bytes()
        had_bom = raw.startswith(b"\xef\xbb\xbf")
        original = raw.decode("utf-8-sig" if had_bom else "utf-8")
        lines = original.split("\n")
        hits = 0

        # Compare with the trailing CR stripped, so a file that picked up CRLF
        # (Windows editors, Python text-mode writes) can still be matched.
        def key(line: str) -> str:
            return line[:-1] if line.endswith("\r") else line

        for old, new in pairs.items():
            found = False
            for i, line in enumerate(lines):
                if key(line) == old:
                    lines[i] = new
                    found = True
                    hits += 1
            if not found:
                problems.append(f"{rel}: no match for {old[:60]!r}")

        updated = "\n".join(lines)
        total_hits += hits

        if not check_only and updated != original:
            data = updated.encode("utf-8")
            if had_bom:
                data = b"\xef\xbb\xbf" + data
            path.write_bytes(data)

        left = [ln for ln in updated.split("\n") if CJK.search(ln)]
        print(f"{rel:38} replaced {hits:3}   remaining CJK lines {len(left):3}")

    print(f"\ntotal lines replaced: {total_hits}")
    if problems:
        print("\nPROBLEMS:")
        for p in problems:
            print("  " + p)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
