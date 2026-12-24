#!/bin/bash
# What only this repository asks of a pull request. The conventional check runs it with BASE, HEAD and BODY_FILE.
set -euo pipefail
if git diff --quiet "$BASE...$HEAD" -- docs/ && ! grep -q '^Docs: no state change' "$BODY_FILE"; then
  echo "::error::nothing under docs/ changed; update it, or add the line 'Docs: no state change' to the description"
  exit 1
fi
