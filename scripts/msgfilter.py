"""git filter-branch --msg-filter helper.

Reads the original commit message on stdin, looks the subject line up in
msgmap.json, and writes the English replacement to stdout. Unknown subjects
pass through untouched.
"""

import json
import sys
from pathlib import Path

MAP = json.loads((Path(__file__).resolve().parent / "msgmap.json").read_text(encoding="utf-8"))


def main() -> None:
    raw = sys.stdin.buffer.read().decode("utf-8", "replace")
    subject = raw.split("\n", 1)[0].strip()
    out = MAP.get(subject, raw)
    sys.stdout.buffer.write(out.encode("utf-8"))


if __name__ == "__main__":
    main()
