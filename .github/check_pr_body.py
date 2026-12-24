"""Fail when a required pull request section is missing or holds only the template's guidance.

homebase-rs applies the same rule in src/conventional.rs. This file is the same in every repository listed in
.github/check_shared.py.
"""
import os
import re
import sys

SECTIONS = ["Summary", "Why", "Changes", "Testing", "Risk and rollback"]
body = re.sub(r"<!--.*?-->", "", os.environ.get("BODY") or "", flags=re.S).replace("\r\n", "\n")
errors = []
for s in SECTIONS:
    head = f"## {s}"
    i = body.find(head)
    if i < 0:
        errors.append(f"missing section `{head}`")
    elif not body[i + len(head):].split("\n## ")[0].strip():
        errors.append(f"section `{head}` is empty")
for e in errors:
    print(f"::error::PR description: {e}")
sys.exit(1 if errors else 0)
