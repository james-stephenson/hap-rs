#!/usr/bin/env python3
"""Check the OpenAPI contract of a repository that serves an HTTP API. See docs/openapi.md.

  check_api.py                                          the rules for openapi.json
  check_api.py --base REV --title TITLE [--body-file F] also: a breaking change is announced in the title
  check_api.py --self-test

Without openapi.json there is nothing to check. The comparison needs `oasdiff`. This file belongs to base-template; change
it there. Exit code: 0 when all is well, 1 when a rule is broken, 2 when the check could not run.
"""
import argparse
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CONTRACT = "openapi.json"
METHODS = ("get", "put", "post", "delete", "options", "head", "patch", "trace")


def rules(spec):
    """What is wrong with the contract itself."""
    problems, seen = [], {}
    if not str(spec.get("openapi", "")).startswith("3."):
        return ["`openapi` has to be 3.1.x"]
    if not spec["openapi"].startswith("3.1."):
        problems.append(f"`openapi` is {spec['openapi']}; use 3.1.x")
    if not spec.get("info", {}).get("version"):
        problems.append("`info.version` is missing")
    for path, item in spec.get("paths", {}).items():
        for method in METHODS:
            operation = item.get(method)
            if operation is None:
                continue
            name = f"{method.upper()} {path}"
            ident = operation.get("operationId")
            if not ident:
                problems.append(f"{name} has no operationId")
            elif ident in seen:
                problems.append(f"{name} has the same operationId as {seen[ident]}: {ident}")
            seen.setdefault(ident, name)
            if not (operation.get("summary") or operation.get("description")):
                problems.append(f"{name} has no summary")
            codes = [str(c) for c in operation.get("responses", {})]
            if not any(c[0] in "123" for c in codes):
                problems.append(f"{name} does not say what it answers when it works")
    return problems


def announced(title, body):
    return bool(re.match(r"\w+(?:\([^)]*\))?!: ", title.strip())) or "\nBREAKING CHANGE:" in "\n" + body


def at(rev):
    got = subprocess.run(["git", "-C", str(ROOT), "show", f"{rev}:{CONTRACT}"], capture_output=True)
    return got.stdout if got.returncode == 0 else None


def breaking(old, new):
    """The changes that break a client, one line each."""
    with tempfile.TemporaryDirectory() as folder:
        a, b = Path(folder) / "old.json", Path(folder) / "new.json"
        a.write_bytes(old)
        b.write_bytes(new)
        got = subprocess.run(["oasdiff", "breaking", str(a), str(b), "--format", "json"], capture_output=True, text=True)
    if got.returncode not in (0, 1) or (got.returncode and not got.stdout.strip()):
        raise RuntimeError(got.stderr.strip() or "oasdiff failed")
    # Level 3 breaks a client for certain, and level 2 may.
    return [f"{c.get('operation', '')} {c.get('path', '')}: {c['text']}".strip() for c in json.loads(got.stdout or "[]") or [] if c.get("level", 3) >= 3]


def check(base, title, body):
    path = ROOT / CONTRACT
    old = at(base) if base else None
    if not path.is_file():
        if old and not announced(title, body):
            return [f"{CONTRACT} was removed, which breaks every client: write `!` before the colon in the title"]
        return []
    new = path.read_bytes()
    problems = rules(json.loads(new))
    if old and old != new:
        found = breaking(old, new)
        if found and not announced(title, body):
            problems.append(f"{len(found)} changes break a client of the API. Write `!` before the colon in the title, or keep the old behavior:")
            problems += [f"  {x}" for x in found[:20]]
    return problems


def self_test():
    good = {"openapi": "3.1.0", "info": {"version": "1.0.0"}, "paths": {"/v1/a": {
        "parameters": [], "get": {"operationId": "getA", "summary": "Get", "responses": {"200": {}}}}}}

    def changed(**change):
        spec = json.loads(json.dumps(good))
        spec["paths"]["/v1/a"]["get"].update(change)
        return spec
    double = json.loads(json.dumps(good))
    double["paths"]["/v1/b"] = double["paths"]["/v1/a"]
    cases = [
        ("a good contract", rules(good), 0),
        ("an old version of OpenAPI", rules({**good, "openapi": "3.0.3"}), 1),
        ("Swagger 2", rules({"swagger": "2.0"}), 1),
        ("no version", rules({**good, "info": {}}), 1),
        ("no operationId", rules(changed(operationId="")), 1),
        ("the same operationId twice", rules(double), 1),
        ("no summary", rules(changed(summary="")), 1),
        ("only errors", rules(changed(responses={"400": {}})), 1),
        ("a marked title", [] if announced("feat(api)!: x", "") else ["x"], 0),
        ("a footer", [] if announced("feat: x", "a\n\nBREAKING CHANGE: b") else ["x"], 0),
        ("an ordinary title", [] if announced("feat(api): x!", "") else ["x"], 1),
    ]
    failed = [(n, got) for n, got, want in cases if len(got) != want]
    for name, got in failed:
        print(f"FAIL {name}: {got}")
    print(f"{len(cases) - len(failed)} of {len(cases)} passed")
    return not failed


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--base")
    p.add_argument("--title", default="")
    p.add_argument("--body-file", type=Path)
    p.add_argument("--self-test", action="store_true")
    a = p.parse_args()
    if a.self_test:
        return 0 if self_test() else 1
    problems = check(a.base, a.title, a.body_file.read_text(encoding="utf-8") if a.body_file else "")
    for x in problems:
        print(f"::error::{x.strip()}" if os.environ.get("GITHUB_ACTIONS") else x)
    if not problems:
        print("the contract is ok" if (ROOT / CONTRACT).is_file() else "no HTTP API")
    return 1 if problems else 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (RuntimeError, OSError, json.JSONDecodeError) as error:
        print(f"could not check: {error}", file=sys.stderr)
        sys.exit(2)
