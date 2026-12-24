#!/usr/bin/env python3
"""Compare the files that must be the same in every repository of the set.

  check_shared.py                  compare `main` of every repository on GitHub; needs `gh`
  check_shared.py --local          compare the clones next to this one, as they are on disk
  check_shared.py --changed BASE   for a pull request: warn when it changes a shared file

Exit code: 0 when all copies are the same (or for --changed), 1 when they differ, 2 when the check could not run.
"""
import hashlib
import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OWNER = "james-stephenson"
REPOS = ("homebase-rs", "atlassian-gateway", "hap-rs", "intellifire-homekit", "rust-template")
SHARED = (
    ".githooks/commit-msg",
    ".githooks/pre-push",
    ".github/check_issues.py",
    ".github/check_pr_body.py",
    ".github/check_shared.py",
    ".github/release.py",
    ".github/workflows/conventional.yml",
    ".github/workflows/release.yml",
    "commitlint.config.mjs",
    "docs/issues.md",
    "docs/releases.md",
)


def run(*args, env=None):
    return subprocess.run(args, capture_output=True, env=env)


def read_github(repo, path):
    """The file on `main`, or None when it is not there. The owner's account is used for this process only."""
    env = dict(os.environ)
    if not (env.get("GH_TOKEN") or env.get("GITHUB_TOKEN")):
        token = run("gh", "auth", "token", "--user", OWNER).stdout.decode().strip()
        if token:
            env["GH_TOKEN"] = token
    got = run("gh", "api", "-H", "Accept: application/vnd.github.raw", f"repos/{OWNER}/{repo}/contents/{path}?ref=main", env=env)
    if got.returncode == 0:
        return got.stdout
    if b"HTTP 404" in got.stderr:
        if run("gh", "api", f"repos/{OWNER}/{repo}", env=env).returncode == 0:
            return None
    raise RuntimeError(f"{repo}: {got.stderr.decode().strip()}")


def read_local(repo, path):
    folder = ROOT.parent / repo
    if not folder.is_dir():
        raise RuntimeError(f"there is no clone at {folder}")
    file = folder / path
    return file.read_bytes() if file.is_file() else None


def compare(read):
    same = True
    for path in SHARED:
        copies = {}
        for repo in REPOS:
            data = read(repo, path)
            copies.setdefault(None if data is None else hashlib.sha256(data).hexdigest()[:8], []).append(repo)
        if len(copies) == 1 and None not in copies:
            continue
        same = False
        print(path)
        for digest, repos in copies.items():
            print(f"  {digest or 'missing'}  {', '.join(repos)}")
    print(f"{len(SHARED)} shared files in {len(REPOS)} repositories: {'all the same' if same else 'different'}")
    return same


def changed(base):
    got = run("git", "-C", str(ROOT), "diff", "--name-only", f"{base}...HEAD", "--", *SHARED)
    if got.returncode:
        raise RuntimeError(got.stderr.decode().strip())
    files = got.stdout.decode().split()
    if files:
        print(f"::warning::{', '.join(files)} must be the same in {', '.join(REPOS)}. "
              "Make the same change in each, merge them together, then run python3 .github/check_shared.py")


def main(args):
    if args[:1] == ["--changed"] and len(args) == 2:
        changed(args[1])
        return 0
    if args not in ([], ["--local"]):
        print(__doc__)
        return 2
    return 0 if compare(read_local if args else read_github) else 1


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except (RuntimeError, OSError) as error:
        print(f"could not check: {error}", file=sys.stderr)
        sys.exit(2)
