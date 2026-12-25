#!/usr/bin/env python3
"""Describe frameworks of macOS for the linker, so that a program for a Mac can be linked on Linux: FOLDER.

Writes FOLDER/NAME.framework/NAME.tbd, a text file with the names of functions and nothing else. The first ones below are
what `chrono` uses to read the time zone. A repository adds more in scripts/apple-frameworks.txt, one on each line:
FRAMEWORK FUNCTION. When one is missing, the linker names it, and the release stops before anything is merged.
This file belongs to rust-template; change it there (docs/templates.md).
"""

import sys
from pathlib import Path

KNOWN = """
CoreFoundation CFRelease
CoreFoundation CFStringGetBytes
CoreFoundation CFStringGetCStringPtr
CoreFoundation CFStringGetLength
CoreFoundation CFTimeZoneCopySystem
CoreFoundation CFTimeZoneGetName
CoreFoundation CFTimeZoneResetSystem
"""

more = Path(__file__).with_suffix(".txt")
functions: dict[str, set[str]] = {}
for line in (KNOWN + (more.read_text(encoding="utf-8") if more.is_file() else "")).splitlines():
    if words := line.split("#")[0].split():
        functions.setdefault(words[0], set()).add(words[1])
for name, names in functions.items():
    folder = Path(sys.argv[1]) / f"{name}.framework"
    folder.mkdir(parents=True, exist_ok=True)
    (folder / f"{name}.tbd").write_text(
        f"""--- !tapi-tbd
tbd-version: 4
targets: [ x86_64-macos, arm64-macos ]
install-name: '/System/Library/Frameworks/{name}.framework/Versions/A/{name}'
current-version: 1
compatibility-version: 1
exports:
  - targets: [ x86_64-macos, arm64-macos ]
    symbols: [ {", ".join(f"_{n}" for n in sorted(names))} ]
...
""",
        encoding="utf-8",
    )
