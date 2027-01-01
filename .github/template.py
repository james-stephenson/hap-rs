#!/usr/bin/env python3
"""Keep a repository in step with the template it comes from. See docs/templates.md.

  template.py check                     the files of the template were not changed here; runs on every pull request
  template.py status                    every repository, its template, and whether it is behind
  template.py update [REPO ...]         open a pull request that brings a repository up to date; --all for every one
  template.py start                     in a new repository: make it a child of the template it was copied from
  template.py --self-test

`update` works in a temporary clone and with your GitHub login. --parent OWNER/NAME gives an existing repository its
template. --dry-run shows what would change. Needs Python 3.11 and, except for check, `gh`.
Exit code: 0 when all is well, 1 when a file was changed or a repository is behind, 2 when it could not run.
"""
import argparse
import base64
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CONFIG, LOCK = ".github/template.toml", ".github/template.lock.json"
KINDS = ("owned", "sections", "starter")


class CannotRun(Exception):
    pass


# --- What is on disk ------------------------------------------------------------------------------------------------

def config(root):
    path = root / CONFIG
    return tomllib.loads(path.read_text(encoding="utf-8")) if path.is_file() else {}


def lock(root):
    path = root / LOCK
    found = json.loads(path.read_text(encoding="utf-8")) if path.is_file() else {}
    return {kind: found.get(kind, {}) for kind in KINDS}


def digest(data):
    return hashlib.sha256(data if isinstance(data, bytes) else data.encode()).hexdigest()


def markers(path, name):
    if path.endswith((".md", ".html")):
        return f"<!-- begin {name}: change it there -->", f"<!-- end {name} -->"
    return f"# begin {name}: change it there", f"# end {name}"


def section(text, path, name):
    """The part of a file between the marks of a template, with the marks; None when it is not there."""
    begin, end = markers(path, name)
    i = text.find(begin)
    j = text.find(end, i)
    return text[i:j + len(end)] if i >= 0 and j >= 0 else None


def offers(root, name):
    """What a template hands on: path -> the template that owns it, for each kind. The nearest template wins."""
    have, provides = lock(root), config(root).get("provides", {})
    out = {kind: {p: v["from"] for p, v in have[kind].items()} for kind in ("owned", "starter")}
    for kind in ("owned", "starter"):
        for path in provides.get(kind, []):
            for other in ("owned", "starter"):
                out[other].pop(path, None)
            out[kind][path] = name
    out["sections"] = {p: list(names) for p, names in have["sections"].items()}
    for path in provides.get("sections", []):
        out["sections"].setdefault(path, []).append(name)
    return out


# --- The changes ----------------------------------------------------------------------------------------------------

def write_config(root, parent, version):
    """Set the parent and keep the rest of the file, with its comments."""
    path = root / CONFIG
    text = path.read_text(encoding="utf-8") if path.is_file() else ""
    entry = f'[parent]\nrepository = "{parent}"\nversion = "{version}"\n'
    if re.search(r"^\[parent\]$", text, re.M):
        text = re.sub(r"^\[parent\]\n(?:(?!\[).*\n?)*", entry + ("\n" if "\n[" in text.split("[parent]", 1)[1] else ""), text, flags=re.M)
    else:
        text = "# The template of this repository. See docs/templates.md.\n" + entry + (f"\n{text}" if text else "")
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def sync(root, template, parent, version):
    """Bring the files in `root` in step with the template that is checked out in `template`. Returns what changed."""
    name, mine, before = parent.split("/")[1], config(root), lock(root)
    given = offers(template, name)
    own = {p for kind in ("owned", "starter") for p in mine.get("provides", {}).get(kind, [])}
    keep = set(mine.get("exceptions", {})) | own
    after, changes = {kind: {} for kind in KINDS}, []

    for path, source in sorted(given["owned"].items()):
        if path in keep:
            continue
        data, target = (template / path).read_bytes(), root / path
        if not target.is_file() or target.read_bytes() != data:
            changes.append(("changed" if target.is_file() else "added", path))
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(data)
        shutil.copymode(template / path, target)
        after["owned"][path] = {"from": source, "sha256": digest(data)}
    for path, old in sorted(before["owned"].items()):
        target = root / path
        if path not in given["owned"] and path not in given["starter"] and path not in keep and target.is_file():
            if digest(target.read_bytes()) == old["sha256"]:
                target.unlink()
                changes.append(("removed", path))

    for path, names in sorted(given["sections"].items()):
        if path in keep:
            continue
        target = root / path
        text = target.read_text(encoding="utf-8") if target.is_file() else ""
        source, was, after["sections"][path] = (template / path).read_text(encoding="utf-8"), text, {}
        for owner in names:
            new, old = section(source, path, owner), section(text, path, owner)
            if new is None:
                raise CannotRun(f"{parent} has no section of {owner} in {path}")
            text = text.replace(old, new) if old else (text.rstrip("\n") + "\n\n" if text.strip() else "") + new + "\n"
            after["sections"][path][owner] = digest(new)
        if text != was:
            changes.append(("changed" if was else "added", path))
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(text, encoding="utf-8")

    for path, source in sorted(given["starter"].items()):
        if path in keep:
            continue
        if path not in before["starter"] and path not in before["owned"] and not (root / path).exists():
            (root / path).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(template / path, root / path)
            changes.append(("added", path))
        after["starter"][path] = {"from": source}

    write_config(root, parent, version)
    (root / LOCK).write_text(json.dumps(after, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    return changes


def check(root):
    """Problems with the files that belong to a template, and with what this repository offers as one."""
    have, mine, problems = lock(root), config(root), []
    parent = mine.get("parent", {}).get("repository", "its template")
    if mine.get("parent") and not (root / LOCK).is_file():
        return [f"{LOCK} is missing; run `template.py update` for this repository"]
    for path, entry in have["owned"].items():
        file = root / path
        if not file.is_file():
            problems.append(f"{path} is missing. It belongs to {entry['from']}")
        elif digest(file.read_bytes()) != entry["sha256"]:
            problems.append(f"{path} was changed here. It belongs to {entry['from']}: change it there, or name it under [exceptions] in {CONFIG} with the reason")
    for path, owners in have["sections"].items():
        text = (root / path).read_text(encoding="utf-8") if (root / path).is_file() else ""
        for owner, want in owners.items():
            part = section(text, path, owner)
            if part is None or digest(part) != want:
                problems.append(f"the part of {path} that belongs to {owner} was {'removed' if part is None else 'changed'} here; write outside of its marks")
    provides = mine.get("provides", {})
    for path in [p for kind in KINDS for p in provides.get(kind, [])]:
        if not (root / path).is_file():
            problems.append(f"{CONFIG} offers {path}, which does not exist")
        elif path in provides.get("sections", []) and section((root / path).read_text(encoding="utf-8"), path, provides["name"]) is None:
            problems.append(f"{path} has no part with the marks of {provides['name']}: {markers(path, provides['name'])[0]}")
    for path, reason in mine.get("exceptions", {}).items():
        if not str(reason).strip():
            problems.append(f"the exception for {path} in {CONFIG} needs a reason; without it, take the file of {parent}")
    return problems


# --- GitHub ---------------------------------------------------------------------------------------------------------

def token(owner):
    if os.environ.get("GH_TOKEN"):
        return os.environ["GH_TOKEN"]
    got = subprocess.run(["gh", "auth", "token", "--user", owner], capture_output=True, text=True)
    if got.returncode or not got.stdout.strip():
        raise CannotRun(f"gh has no login for {owner}: gh auth login")
    return got.stdout.strip()


def gh(owner, *args, data=None):
    env = {**os.environ, "GH_TOKEN": token(owner)}
    got = subprocess.run(["gh", *args], input=data, capture_output=True, text=True, env=env)
    if got.returncode:
        raise CannotRun(f"gh {' '.join(args[:3])}: {got.stderr.strip()}")
    return got.stdout


def git(root, *args, owner=None):
    extra = []
    if owner:  # the token goes in a header of this one command, and is not stored in the clone
        secret = base64.b64encode(f"x-access-token:{token(owner)}".encode()).decode()
        extra = ["-c", f"http.extraheader=AUTHORIZATION: basic {secret}"]
    got = subprocess.run(["git", *extra, *(["-C", str(root)] if root else []), *args], capture_output=True, text=True)
    if got.returncode:
        raise CannotRun(f"git {args[0]}: {got.stderr.strip()}")
    return got.stdout.strip()


def push_url(origin, repo):
    """The address of a repository in the form that this clone uses, so that a push has the same rights."""
    return re.sub(r"([:/])[^/:]+/[^/]+?(\.git)?/?$", rf"\g<1>{repo}.git", origin)


def push(root, repo, branch):
    """Push like this clone does. With SSH the key decides; the login of gh often may not change a workflow."""
    url = push_url(git(ROOT, "remote", "get-url", "origin"), repo)
    try:
        git(root, "push", "--quiet", "--force", url, f"HEAD:refs/heads/{branch}", owner=repo.split("/")[0] if url.startswith("http") else None)
    except CannotRun as error:
        if "workflow" in str(error) and "scope" in str(error):
            raise CannotRun("the login of gh may not change a workflow. Run this from a clone that uses SSH, or: gh auth refresh -s workflow") from error
        raise


def clone(repo, to, tag=None):
    git(None, "clone", "--quiet", *(["--branch", tag, "--depth", "1"] if tag else []), f"https://github.com/{repo}.git", str(to), owner=repo.split("/")[0])
    return to


def latest(repo):
    try:
        return json.loads(gh(repo.split("/")[0], "api", f"repos/{repo}/releases/latest"))
    except CannotRun as error:
        raise CannotRun(f"{repo} has no release to take") from error


def number(version):
    return tuple(int(x) for x in re.findall(r"\d+", version.split("-")[0])[:3])


def children(owner):
    """(repository, parent, version) of every repository of this owner that has a template."""
    found = []
    for repo in json.loads(gh(owner, "repo", "list", owner, "--limit", "500", "--no-archived", "--json", "nameWithOwner")):
        try:
            text = base64.b64decode(json.loads(gh(owner, "api", f"repos/{repo['nameWithOwner']}/contents/{CONFIG}"))["content"]).decode()
        except CannotRun as error:
            if "404" in str(error):
                continue
            raise
        parent = tomllib.loads(text).get("parent")
        if parent:
            found.append((repo["nameWithOwner"], parent["repository"], parent["version"]))
    return found


def title_type(is_template, old, new, notes):
    """For a template, what it takes from above changes what it hands on. For any other repository it is maintenance."""
    if not is_template:
        return "build"
    kind = "feat" if not old or number(old)[:2] != number(new)[:2] else "fix"
    return kind, "!" if "### Breaking changes" in notes else ""


def stale_template_prs(prs, template_name, target_version):
    """Return open (number, branch, version) tuples for template-update PRs older than target_version."""
    pattern = re.compile(rf"^(?:build|feat|fix)/{re.escape(template_name)}-(\d+-\d+-\d+)$")
    target = number(target_version)
    stale = []
    for pr in prs:
        branch = pr.get("headRefName", "")
        match = pattern.match(branch)
        if not match:
            continue
        version = match.group(1).replace("-", ".")
        if number(version) < target:
            stale.append((pr["number"], branch, version))
    return stale


def supersede_stale_prs(owner, repo, template_name, target_version, newer_ref, dry=False, run_gh=gh):
    """Comment on and close open template-update PRs superseded by a newer version or PR."""
    prs = json.loads(run_gh(owner, "pr", "list", "-R", repo, "--state", "open", "--json", "number,headRefName,title", "--limit", "100"))
    stale = stale_template_prs(prs, template_name, target_version)
    for num, branch, version in stale:
        if dry:
            print(f"  would close stale PR #{num} ({branch}): {template_name} {version} superseded by {newer_ref}")
        else:
            comment = f"Superseded by {newer_ref}."
            run_gh(owner, "pr", "close", "-R", repo, str(num), "--comment", comment)
            print(f"  closed stale PR #{num} ({branch}): {comment}")
    return stale


def update(repo, parent, dry):
    owner = repo.split("/")[0]
    with tempfile.TemporaryDirectory(prefix="template-") as folder:
        root = clone(repo, Path(folder) / "repo")
        now = config(root).get("parent", {})
        parent = parent or now.get("repository")
        if not parent:
            raise CannotRun(f"{repo} has no template; give it one with --parent OWNER/NAME")
        release = latest(parent)
        new, old = release["tag_name"].removeprefix("v"), now.get("version", "")
        name = parent.split("/")[1]
        if now.get("repository") == parent and old and number(old) >= number(new):
            print(f"{repo}: {name} {old} is the latest")
            supersede_stale_prs(owner, repo, name, old, f"{name} {old} on the default branch", dry=dry)
            return False
        template = clone(parent, Path(folder) / "template", release["tag_name"])
        changes = sync(root, template, parent, new)
        print(f"{repo}: {name} {old or 'none'} -> {new}")
        for what, path in changes:
            print(f"  {what}  {path}")
        if dry:
            supersede_stale_prs(owner, repo, name, new, f"{name} {new}", dry=True)
            return True
        kind = title_type(bool(config(root).get("provides")), old, new, release["body"] or "")
        kind, mark = (kind, "") if isinstance(kind, str) else kind
        title, branch = f"{kind}(template){mark}: update {name} to {new}", f"{kind}/{name}-{new.replace('.', '-')}"
        git(root, "switch", "--quiet", "-c", branch)
        git(root, "add", "-A")
        git(root, "commit", "--quiet", "--no-verify", "-m", title)
        push(root, repo, branch)
        files = "\n".join(f"- {what.capitalize()} `{path}`" for what, path in changes) or "- Only the version"
        body = "\n\n".join([
            "## Summary", f"- Take {name} {new}" + (f", from {old}." if old else ".") + "\n\nIssue: none, an update of the template\nDocs: no state change",
            "## Why", f"- This repository follows [{name}](https://github.com/{parent}). `python3 .github/template.py update` opened this.",
            "## Changes", files, "## Files", f"    {git(root, 'show', '--stat', '--format=', 'HEAD').splitlines()[-1].strip()}",
            "## Testing", "- The checks of this pull request.",
            "## Risk and rollback", "- Only files that belong to the template, and its parts of shared files, are replaced. Undo by reverting the merge.",
            f"<details><summary>Release notes of {name} {new}</summary>\n\n{(release['body'] or '').strip()[:40000]}\n\n</details>"])
        # A number in the notes of the template would link to an issue here, so make them plain.
        body = re.sub(r"\[#(\d+)\]\(", r"[\1](", body)
        pr_url = gh(owner, "pr", "create", "-R", repo, "--base", "main", "--head", branch, "--title", title, "--body-file", "-", data=body).strip()
        print("  " + pr_url)
        supersede_stale_prs(owner, repo, name, new, f"{name} {new} ({pr_url})", dry=False)
        return True


def reset_changelog(root, template):
    """Clear inherited template version sections from CHANGELOG.md when initializing a new repository."""
    child_log, tpl_log = root / "CHANGELOG.md", template / "CHANGELOG.md"
    if not child_log.is_file() or not tpl_log.is_file():
        return False
    child_text, tpl_text = child_log.read_text(encoding="utf-8"), tpl_log.read_text(encoding="utf-8")
    child_headings = re.findall(r"^## .+$", child_text, re.M)
    tpl_headings = set(re.findall(r"^## .+$", tpl_text, re.M))
    if child_headings and set(child_headings) <= tpl_headings:
        child_log.write_text("# Changelog\n", encoding="utf-8")
        return True
    return False


def start():
    """Run in a new repository. It was copied with the settings of the template, which describe a template and not a child."""
    found = re.search(r"[:/]([^/:]+/[^/]+?)(?:\.git)?$", git(ROOT, "remote", "get-url", "origin"))
    repo = found.group(1)
    origin = json.loads(gh(repo.split("/")[0], "api", f"repos/{repo}")).get("template_repository")
    if not origin:
        raise CannotRun(f"{repo} was not made from a template; use update {repo} --parent OWNER/NAME")
    parent = origin["full_name"]
    if config(ROOT).get("parent", {}).get("repository") == parent:
        print(f"{repo} is a child of {parent} already")
        return
    release = latest(parent)
    for path in (CONFIG, LOCK):
        (ROOT / path).unlink(missing_ok=True)
    with tempfile.TemporaryDirectory(prefix="template-") as folder:
        template = clone(parent, Path(folder) / "template", release["tag_name"])
        for what, path in sync(ROOT, template, parent, release["tag_name"].removeprefix("v")):
            print(f"  {what}  {path}")
        if reset_changelog(ROOT, template):
            print("  reset  CHANGELOG.md")
    print(f"{repo} follows {parent} {release['tag_name']}. Commit this on a branch.")


# --- Self-test ------------------------------------------------------------------------------------------------------

def self_test():
    results = []

    def expect(name, got, want):
        results.append(got == want)
        if got != want:
            print(f"FAIL {name}: {got!r}")

    with tempfile.TemporaryDirectory() as folder:
        base, mid, leaf = (Path(folder) / n for n in ("base", "mid", "leaf"))

        def put(root, path, text):
            (root / path).parent.mkdir(parents=True, exist_ok=True)
            (root / path).write_text(text, encoding="utf-8")

        def part(name, text, path="C.md"):
            begin, end = markers(path, name)
            return f"{begin}\n{text}\n{end}\n"
        put(base, CONFIG, '[provides]\nname = "base"\nowned = ["a.txt", "ci.yml"]\nsections = ["C.md"]\nstarter = ["R.md"]\n')
        put(base, "a.txt", "a1")
        put(base, "ci.yml", "base ci")
        put(base, "C.md", part("base", "rules 1"))
        put(base, "R.md", "write me")
        put(mid, CONFIG, '[provides]\nname = "mid"\nowned = ["ci.yml", "m.txt"]\nsections = ["C.md"]\nstarter = []\n')
        put(mid, "ci.yml", "mid ci")
        put(mid, "m.txt", "m1")
        put(mid, "C.md", "# Mid\n\n" + part("mid", "mid rules"))
        sync(mid, base, "o/base", "1.0.0")
        expect("the template keeps its own file", (mid / "ci.yml").read_text(), "mid ci")
        expect("a part is added after the rest", (mid / "C.md").read_text().index("mid rules") < (mid / "C.md").read_text().index("rules 1"), True)
        expect("the settings keep what is offered", config(mid)["provides"]["name"], "mid")
        expect("a template in step is fine", check(mid), [])
        put(leaf, "R.md", "mine")
        put(leaf, "C.md", "# Leaf\n\nmy own text\n")
        sync(leaf, mid, "o/mid", "1.0.0")
        expect("a file from two levels up", (leaf / "a.txt").read_text(), "a1")
        expect("the nearest template wins", (leaf / "ci.yml").read_text(), "mid ci")
        expect("a starter file that exists stays", (leaf / "R.md").read_text(), "mine")
        expect("own text stays", "my own text" in (leaf / "C.md").read_text() and "rules 1" in (leaf / "C.md").read_text(), True)
        expect("a child in step is fine", check(leaf), [])
        expect("again changes nothing", sync(leaf, mid, "o/mid", "1.0.0"), [])
        put(leaf, "a.txt", "edited")
        put(leaf, "C.md", (leaf / "C.md").read_text().replace("rules 1", "my rules"))
        expect("edits are found", len(check(leaf)), 2)
        put(base, "a.txt", "a2")
        put(base, "C.md", part("base", "rules 2"))
        sync(mid, base, "o/base", "1.1.0")
        expect("the version is written", config(mid)["parent"]["version"], "1.1.0")
        changes = sync(leaf, mid, "o/mid", "1.1.0")
        expect("an update reaches the lowest level", ((leaf / "a.txt").read_text(), "rules 2" in (leaf / "C.md").read_text()), ("a2", True))
        expect("what changed is reported", changes, [("changed", "a.txt"), ("changed", "C.md")])
        (leaf / "R.md").unlink()
        put(base, CONFIG, '[provides]\nname = "base"\nowned = ["ci.yml"]\nsections = ["C.md"]\nstarter = ["R.md", "new.md"]\n')
        put(base, "new.md", "n")
        sync(mid, base, "o/base", "2.0.0")
        changes = sync(leaf, mid, "o/mid", "2.0.0")
        expect("a file that is not offered any more goes, a new starter comes, a deleted one stays away", sorted(changes), [("added", "new.md"), ("removed", "a.txt")])
        put(leaf, CONFIG, (leaf / CONFIG).read_text() + '\n[exceptions]\n"m.txt" = "needs another one"\n')
        put(leaf, "m.txt", "own")
        expect("an exception is left alone", (sync(leaf, mid, "o/mid", "2.0.1"), (leaf / "m.txt").read_text(), check(leaf)), ([], "own", []))
        expect("exceptions stay in the settings", config(leaf)["exceptions"], {"m.txt": "needs another one"})
        put(leaf, CONFIG, (leaf / CONFIG).read_text().replace("needs another one", " "))
        expect("an exception needs a reason", len(check(leaf)), 1)
        put(base, CONFIG, '[provides]\nname = "base"\nowned = ["gone.txt"]\nsections = []\nstarter = []\n')
        expect("an offered file that is missing", len(check(base)), 1)
        put(base, "CHANGELOG.md", "# Changelog\n\n## 0.5.0 (2026-12-25)\n\n- base change\n")
        put(leaf, "CHANGELOG.md", "# Changelog\n\n## 0.5.0 (2026-12-25)\n\n- base change\n")
        expect("inherited template changelog is cleared", (reset_changelog(leaf, base), (leaf / "CHANGELOG.md").read_text()), (True, "# Changelog\n"))
        put(leaf, "CHANGELOG.md", "# Changelog\n\n## 0.1.0 (2026-12-30)\n\n- own change\n")
        expect("downstream changelog is kept", (reset_changelog(leaf, base), "## 0.1.0" in (leaf / "CHANGELOG.md").read_text()), (False, True))
    expect("the address with SSH", push_url("git@github-personal:o/base.git", "o/mid"), "git@github-personal:o/mid.git")
    expect("the address with HTTPS", push_url("https://github.com/o/base", "p/mid"), "https://github.com/p/mid.git")
    expect("a new minor version of a template", title_type(True, "1.0.0", "1.1.0", ""), ("feat", ""))
    expect("a new patch of a template", title_type(True, "1.0.0", "1.0.1", ""), ("fix", ""))
    expect("a breaking template", title_type(True, "0.1.0", "0.2.0", "### Breaking changes\n"), ("feat", "!"))
    expect("a repository that is no template", title_type(False, "1.0.0", "2.0.0", "### Breaking changes\n"), "build")
    sample_prs = [
        {"number": 10, "headRefName": "build/python-template-0-7-1", "title": "build(template): update python-template to 0.7.1"},
        {"number": 11, "headRefName": "feat/python-template-0-8-0", "title": "feat(template): update python-template to 0.8.0"},
        {"number": 12, "headRefName": "fix/python-template-0-8-1", "title": "fix(template): update python-template to 0.8.1"},
        {"number": 13, "headRefName": "build/rust-template-0-7-0", "title": "build(template): update rust-template to 0.7.0"},
        {"number": 14, "headRefName": "feat/python-template-docs", "title": "feat: document python-template"},
        {"number": 15, "headRefName": "dependabot/pip/pytest-9.0", "title": "chore(deps): bump pytest"},
    ]
    expect("only older PRs for the same template match", stale_template_prs(sample_prs, "python-template", "0.8.0"), [(10, "build/python-template-0-7-1", "0.7.1")])
    expect("newer target matches older feat PR too", stale_template_prs(sample_prs, "python-template", "0.8.2"), [
        (10, "build/python-template-0-7-1", "0.7.1"),
        (11, "feat/python-template-0-8-0", "0.8.0"),
        (12, "fix/python-template-0-8-1", "0.8.1"),
    ])
    calls = []

    def fake_gh(owner, *args):
        calls.append((owner, args))
        if args[:2] == ("pr", "list"):
            return json.dumps(sample_prs)
        return ""

    supersede_stale_prs("o", "o/app", "python-template", "0.8.0", "python-template 0.8.0", dry=True, run_gh=fake_gh)
    expect("dry run lists PRs without closing", [c[1][:2] for c in calls], [("pr", "list")])
    calls.clear()
    closed = supersede_stale_prs("o", "o/app", "python-template", "0.8.0", "python-template 0.8.0 (https://github.com/o/app/pull/20)", dry=False, run_gh=fake_gh)
    expect("live supersede closes only stale PRs", (len(closed), [c[1] for c in calls if c[1][:2] == ("pr", "close")]), (
        1,
        [("pr", "close", "-R", "o/app", "10", "--comment", "Superseded by python-template 0.8.0 (https://github.com/o/app/pull/20).")],
    ))
    print(f"{sum(results)} of {len(results)} passed")
    return all(results)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--self-test", action="store_true")
    sub = p.add_subparsers(dest="command")
    sub.add_parser("check")
    s = sub.add_parser("status")
    s.add_argument("--owner", default="james-stephenson")
    u = sub.add_parser("update")
    u.add_argument("repositories", nargs="*")
    u.add_argument("--all", action="store_true")
    u.add_argument("--owner", default="james-stephenson")
    u.add_argument("--parent")
    u.add_argument("--dry-run", action="store_true")
    sub.add_parser("start")
    a = p.parse_args()
    if a.self_test:
        return 0 if self_test() else 1
    if a.command == "check":
        problems = check(ROOT)
        for x in problems:
            print(f"::error::{x}" if os.environ.get("GITHUB_ACTIONS") else x)
        if not problems:
            parent = config(ROOT).get("parent")
            print(f"in step with {parent['repository']} {parent['version']}" if parent else "no template above this one")
        return 1 if problems else 0
    if a.command == "status":
        behind = 0
        for repo, parent, version in children(a.owner):
            newest = latest(parent)["tag_name"].removeprefix("v")
            late = number(version) < number(newest)
            behind += late
            print(f"{repo.split('/')[1]:28} {parent.split('/')[1]} {version}" + (f"  behind: {newest}" if late else ""))
        return 1 if behind else 0
    if a.command == "update":
        repos = [r if "/" in r else f"{a.owner}/{r}" for r in a.repositories]
        if a.all:
            repos = [c[0] for c in children(a.owner)]
        if not repos:
            raise CannotRun("name a repository, or use --all")
        for repo in repos:
            update(repo, a.parent and (a.parent if "/" in a.parent else f"{a.owner}/{a.parent}"), a.dry_run)
        return 0
    if a.command == "start":
        start()
        return 0
    p.print_help()
    return 2


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (CannotRun, OSError, tomllib.TOMLDecodeError) as error:
        print(f"could not run: {error}", file=sys.stderr)
        sys.exit(2)
