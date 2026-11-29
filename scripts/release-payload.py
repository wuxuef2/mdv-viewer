"""Build the JSON body for `POST /repos/{owner}/{repo}/releases`.

Why this exists: the v0.2.0 release had to be published by hand because the
release step of `publish.ps1` stalled on this machine, and a hand-built payload
through PowerShell mangled the notes twice -- `Get-Content` read the UTF-8 file
as ANSI (Chinese became mojibake) and a `ConvertTo-Json` round trip wrapped the
body in `{"value": ...}`, which GitHub rejected with HTTP 422. Python with
explicit byte encodings cannot make either mistake, which is the same reason
`scripts/apply_cmtmap.py` exists.

Usage:

    python scripts/release-payload.py v0.2.0
    # -> writes %TEMP%\\mdv-release-v0.2.0.json

    curl -sS -X POST ^
      -H "Authorization: Bearer <token>" ^
      -H "Accept: application/vnd.github+json" ^
      -H "Content-Type: application/json; charset=utf-8" ^
      --data-binary "@%TEMP%\\mdv-release-v0.2.0.json" ^
      https://api.github.com/repos/wuxuef2/mdv-viewer/releases

The notes are read from `docs/RELEASE-<version>.md`; the title becomes
"mdv <version>", matching the tag the release is attached to.
"""

import argparse
import json
import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("version", help='tag to publish, e.g. "v0.2.0"')
    parser.add_argument("--notes", help="notes file (default: docs/RELEASE-<version>.md)")
    parser.add_argument("--out", help="output file (default: %TEMP%\\mdv-release-<version>.json)")
    parser.add_argument("--name", help='release title (default: "mdv <version>")')
    args = parser.parse_args()

    notes_path = Path(args.notes) if args.notes else ROOT / "docs" / f"RELEASE-{args.version}.md"
    if not notes_path.is_file():
        print(f"missing release notes: {notes_path}", file=sys.stderr)
        return 2

    notes = notes_path.read_bytes().decode("utf-8")
    payload = {
        "tag_name": args.version,
        "name": args.name or f"mdv {args.version}",
        "body": notes,
        "draft": False,
        "prerelease": False,
    }

    out = Path(args.out) if args.out else Path(os.environ.get("TEMP", ".")) / f"mdv-release-{args.version}.json"
    # ensure_ascii=False keeps the Chinese in the release notes readable in the API body,
    # and the explicit utf-8 encode means no BOM and no ANSI guessing anywhere.
    out.write_bytes(json.dumps(payload, ensure_ascii=False).encode("utf-8"))

    print(f"wrote {out} ({out.stat().st_size} bytes, notes {len(notes)} chars)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
