#!/usr/bin/env python3
"""The steps of a release that are not git: which version, the changelog and the notes. See docs/releases.md.

  release.py plan [--version X.Y.Z]                what would be released, as key=value lines
  release.py apply NEW                             write the version and the changelog section of a release
  release.py notes VERSION [--files DIR] [--image NAME --digest DIGEST]
                                                   print the release notes; DIR has the files that are attached
  release.py check --base REV --branch NAME --title TITLE [--body-file FILE]
                                                   Semantic Versioning in a pull request
  release.py targets                               what scripts/release-targets.txt lists, as JSON
  release.py verify VERSION DIR                    DIR has an archive for every one of them
  release.py --self-test

.github/make_release.py and .github/workflows/release.yml run these. This file belongs to base-template; change it there (docs/templates.md).
Exit code: 0 when it worked, 1 when a check found a problem, 2 when a release is not possible, with the reason.
"""
import argparse
import datetime
import hashlib
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SEMVER = re.compile(r"(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?")
HEADER = re.compile(r"(\w+)(?:\(([^)]*)\))?(!)?: (.+)")
GROUPS = (("Breaking changes", None), ("Features", {"feat"}), ("Fixes", {"fix", "perf", "revert"}), ("Other changes", set()))


class NotPossible(Exception):
    pass


def git(*args):
    got = subprocess.run(["git", "-C", str(ROOT), *args], capture_output=True, text=True)
    if got.returncode:
        raise NotPossible(got.stderr.strip())
    return got.stdout


def parse(version):
    found = SEMVER.fullmatch(version)
    if not found:
        raise NotPossible(f"`{version}` is not a version like 1.2.3 or 1.2.3-rc.1")
    pre = found.group(4)
    # A version without a suffix comes after the ones with it; numbers in a suffix are compared as numbers.
    order = [(0, int(p), "") if p.isdigit() else (1, 0, p) for p in pre.split(".")] if pre else []
    return tuple(int(x) for x in found.groups()[:3]), not pre, order


LEVELS = ("patch", "minor", "major")


def level(changes):
    """What the changes ask for, before the rule for versions below 1.0: 0 patch, 1 minor, 2 major."""
    return max((2 if c[4] else 1 if c[1] == "feat" else 0 for c in changes), default=0)


def base_of(version):
    """1.2.0 for 1.2.0-rc.1: a pre-release leads to that version."""
    return version.split("-")[0]


def too_low(new, version, changes):
    """The lowest version that the changes since `version` allow, when `new` is lower. None when it is high enough."""
    if not parse(version)[1]:  # after a pre-release, any later version of the same or a higher number is allowed
        return None
    needed = next_version(version, changes)
    return needed if parse(base_of(new)) < parse(needed) else None


def version_file():
    """The file that holds the version, and the pattern that finds it: Cargo.toml, a Python package, or a file VERSION."""
    cargo = ROOT / "Cargo.toml"
    if cargo.is_file():
        return cargo, re.compile(r'(^\[(?:workspace\.)?package\]\n(?:(?!\[).*\n)*?version = ")([^"]+)(")', re.M)
    for path in sorted([*ROOT.glob("src/*/__init__.py"), *ROOT.glob("*/__init__.py")]):
        if re.search(r'^__version__ = "', path.read_text(encoding="utf-8"), re.M):
            return path, re.compile(r'(^__version__ = ")([^"]+)(")', re.M)
    if (ROOT / "VERSION").is_file():
        return ROOT / "VERSION", re.compile(r"(\A)(\S+)(\n?)")
    raise NotPossible("found no version in Cargo.toml, in __init__.py of a package or in a file VERSION")


def current_version():
    path, pattern = version_file()
    found = pattern.search(path.read_text(encoding="utf-8"))
    if not found:
        raise NotPossible(f"{path.name} has no version")
    return found.group(2)


def last_tag():
    tags = [t for t in git("tag", "--merged", "HEAD", "--list", "v*").split() if SEMVER.fullmatch(t[1:])]
    return max(tags, key=lambda t: parse(t[1:]), default=None)


def baseline(tag):
    """Where the changes start: the last tag, or without one the commit that set the version in the code."""
    if tag:
        return tag
    path, _ = version_file()
    line = re.escape(current_version()) if path.name == "VERSION" else rf'^(version|__version__) = "{re.escape(current_version())}"'
    return git("log", "--first-parent", "--format=%H", "-1", f"-G{line}", "--", str(path.relative_to(ROOT))).strip() or None


def commits(since, first_parent=True):
    """(hash, type, scope, description, breaking) of each commit on main since `since`, newest first."""
    if not since:
        return []
    found = []
    for entry in git("log", *(["--first-parent"] if first_parent else ["--no-merges"]), "--format=%h%x1f%s%x1f%b%x1e", f"{since}..HEAD").split("\x1e"):
        if not entry.strip():
            continue
        short, subject, body = entry.strip("\n").split("\x1f")
        header = HEADER.fullmatch(subject)
        kind, scope, mark, text = header.groups() if header else ("other", None, None, subject)
        if (kind, scope) != ("chore", "release"):
            found.append((short, kind, scope, text, bool(mark) or "\nBREAKING CHANGE:" in "\n" + body))
    return found


def next_version(version, changes):
    """The rule in docs/releases.md: below 1.0 a breaking change raises the minor version."""
    (major, minor, patch), final, _ = parse(version)
    if not final:
        stem, number = re.fullmatch(r"(.*?)(\d+)", version).groups() if version[-1].isdigit() else (version + ".", 0)
        return f"{stem}{int(number) + 1}"
    if any(c[4] for c in changes):
        return f"{major + 1}.0.0" if major else f"0.{minor + 1}.0"
    if any(c[1] == "feat" for c in changes):
        return f"{major}.{minor + 1}.0"
    return f"{major}.{minor}.{patch + 1}"


def section(text, name):
    """The text under `## name`, or None. The heading may have a date after the name."""
    found = re.search(rf"^## \[?{re.escape(name)}\]?(?:[ \t(—][^\n]*)?$\n(.*?)(?=^## |\Z)", text, re.M | re.S)
    return found.group(1).strip() if found else None


def changelog():
    path = ROOT / "CHANGELOG.md"
    return path.read_text(encoding="utf-8") if path.is_file() else "# Changelog\n"


def plan(wanted):
    version, tag = current_version(), last_tag()
    released = f"v{version}" in git("tag", "--list", f"v{version}").split()
    written = section(changelog(), version) is not None
    changes = commits(baseline(tag))
    # A version that was written down but never tagged can still be released, unless something for users came after it.
    outdated = written and bool(section(changelog(), "Unreleased") or [c for c in changes if c[4] or c[1] in ("feat", "fix", "perf")])
    if wanted:
        new = wanted.removeprefix("v")
    elif released or outdated:
        if released and not changes:
            raise NotPossible(f"nothing changed since {tag}")
        new = next_version(version, changes)
    else:
        new = version  # it is in the code and was never released
    parse(new)
    if git("tag", "--list", f"v{new}").strip():
        raise NotPossible(f"v{new} exists already, and a tag is never used twice")
    if tag and parse(new) <= parse(tag[1:]):
        raise NotPossible(f"{new} does not come after {tag}")
    needed = wanted and (tag or outdated) and too_low(new, tag[1:] if tag else version, changes)
    if needed:
        raise NotPossible(f"{new} is too low for the changes since {tag or version} ({LEVELS[level(changes)]}); it has to be {needed} or higher")
    return {"version": new, "tag": f"v{new}", "previous": tag or "", "prerelease": str("-" in new).lower(),
            "commit": str(not (new == version and written)).lower()}


def in_code(rev, path, pattern):
    try:
        found = pattern.search(git("show", f"{rev}:{path.relative_to(ROOT)}"))
    except NotPossible:
        return None  # the file is new
    return found.group(2) if found else None


def check_versions(old, new, branch):
    """Problems with the version in the code of a pull request."""
    if branch.startswith("release/v"):
        return [] if branch == f"release/v{new}" else [f"the branch is {branch}, but the version in the code is {new}"]
    if old and old != new:
        return [f"the version changed from {old} to {new}. Only a release changes it (docs/releases.md)"]
    return []


def check_title(title, body, changes):
    """The title becomes the commit on main and decides the next version, so it must not promise less than the commits."""
    header = HEADER.fullmatch(title.strip())
    if not header:
        return []  # commitlint reports it
    kind, _, mark, _ = header.groups()
    promised = level([(None, kind, None, None, bool(mark) or "\nBREAKING CHANGE:" in "\n" + body)])
    needed = level(changes)
    if promised >= needed:
        return []
    why = {2: "a commit has a breaking change: write `!` before the colon", 1: "a commit is a `feat`: use `feat` in the title"}[needed]
    return [f"the title asks for a {LEVELS[promised]} version, but {why}, or change that commit"]


def check(base, branch, title, body):
    path, pattern = version_file()
    new = current_version()
    parse(new)
    problems = check_versions(in_code(git("merge-base", base, "HEAD").strip(), path, pattern), new, branch)
    problems += check_title(title, body, commits(base, first_parent=False))
    for p in problems:
        print(f"::error::{p}" if os.environ.get("GITHUB_ACTIONS") else p)
    if not problems:
        print(f"version {new}: ok")
    return not problems


def grouped(changes, url):
    out = []
    for title, kinds in GROUPS:
        if kinds is None:
            chosen = [c for c in changes if c[4]]
        elif kinds:
            chosen = [c for c in changes if c[1] in kinds and not c[4]]
        else:
            chosen = [c for c in changes if c[1] not in {"feat", "fix", "perf", "revert"} and not c[4]]
        if chosen:
            lines = []
            for _, _, scope, text, _ in chosen:
                text = text[:1].upper() + text[1:]
                text = re.sub(r"\(#(\d+)\)$", rf"([#\1]({url}/pull/\1))" if url else r"(#\1)", text)
                lines.append(f"- {f'**{scope}:** ' if scope else ''}{text}")
            out.append(f"### {title}\n\n" + "\n".join(lines))
    return "\n\n".join(out)


def repository_url():
    if os.environ.get("GITHUB_REPOSITORY"):
        return f"{os.environ.get('GITHUB_SERVER_URL', 'https://github.com')}/{os.environ['GITHUB_REPOSITORY']}"
    found = re.search(r"[:/]([^/:]+/[^/]+?)(?:\.git)?\s*$", git("remote", "get-url", "origin"))
    return f"https://github.com/{found.group(1)}" if found else ""


def apply(new):
    old, changes = current_version(), commits(baseline(last_tag()))
    path, pattern = version_file()
    path.write_text(pattern.sub(rf"\g<1>{new}\g<3>", path.read_text(encoding="utf-8"), count=1), encoding="utf-8")
    lock = ROOT / "Cargo.lock"
    if lock.is_file():  # only the packages of this repository have no source
        text = lock.read_text(encoding="utf-8")
        own = rf'(\[\[package\]\]\nname = "[^"]+"\nversion = "){re.escape(old)}("\n(?!source))'
        lock.write_text(re.sub(own, rf"\g<1>{new}\g<2>", text), encoding="utf-8")

    text = changelog()
    if section(text, new) is None:
        waiting = section(text, "Unreleased") or ""
        text = re.sub(r"^## \[?Unreleased\]?[^\n]*\n.*?(?=^## |\Z)", "", text, count=1, flags=re.M | re.S)
        parts = [f"## {new} ({datetime.date.today().isoformat()})", waiting, grouped(changes, "")]
        if not waiting and not parts[2]:
            parts[1] = "First release." if not last_tag() else "No changes to report."
        entry = "\n\n".join(p for p in parts if p)
        head, rest = re.fullmatch(r"(.*?)(^## .*|\Z)", text, re.M | re.S).groups()
        (ROOT / "CHANGELOG.md").write_text(f"{head.rstrip()}\n\n{entry}\n\n{rest}".rstrip() + "\n", encoding="utf-8")


def arrange(text, link):
    """A long description of the changes goes below the list of them, folded, and is cut where GitHub would refuse it."""
    first = re.search(rf"^### (?:{'|'.join(t for t, _ in GROUPS)})$", text, re.M)
    if not first or first.start() < 4000:
        return text if len(text) < 60000 else text[:60000].rsplit("\n", 1)[0] + f"\n\nThe rest is in {link}."
    long, short = text[: first.start()].strip(), text[first.start():]
    if len(long) > 60000:
        long = long[:60000].rsplit("\n", 1)[0] + f"\n\nThe rest is in {link}."
    return f"{short}\n\n<details><summary>The changes in detail</summary>\n\n{long}\n\n</details>"


def size(count):
    return f"{count / 1e6:.1f} MB" if count >= 1e6 else f"{max(1, round(count / 1e3))} KB"


def notes(version, files, image="", digest=""):
    text = section(changelog(), version)
    if text is None:
        raise NotPossible(f"CHANGELOG.md has no section for {version}")
    url, tag = repository_url(), f"v{version}"
    text = re.sub(r"\(#(\d+)\)(?=$|\.|,|;| )", rf"([#\1]({url}/issues/\1))", text, flags=re.M)
    text = arrange(text, f"[CHANGELOG.md]({url}/blob/{tag}/CHANGELOG.md)")
    previous = max((t for t in git("tag", "--list", "v*").split() if SEMVER.fullmatch(t[1:]) and parse(t[1:]) < parse(version)),
                   key=lambda t: parse(t[1:]), default=None)
    out = ["## What changed", text]
    install = ROOT / "docs" / "install.md"
    if install.is_file():
        out += ["## Install", install.read_text(encoding="utf-8").strip().replace("{version}", version).replace("{tag}", tag)]
    listed = sorted(p for p in Path(files).iterdir() if p.is_file() and p.name != "SHA256SUMS") if files else []
    if listed:
        rows = [f"| `{p.name}` | {size(p.stat().st_size)} | `{hashlib.sha256(p.read_bytes()).hexdigest()}` |" for p in listed]
        out += ["## Files", "| File | Size | SHA-256 |\n| --- | --- | --- |\n" + "\n".join(rows),
                "Check a download with `shasum -a 256 -c SHA256SUMS --ignore-missing`."]
    if image:
        out += ["## Container image", f"```\n{image}\n```",
                f"It has the same programs, and is never replaced. To be sure of the content, use `{image}@{digest}`."]
    out.append(f"**All changes:** [{previous}...{tag}]({url}/compare/{previous}...{tag})" if previous
               else f"**All changes:** this is the first release. Every commit is in [{tag}]({url}/commits/{tag}).")
    return "\n\n".join(out) + "\n"


def targets(text):
    """One target on each line; `#` starts a comment."""
    return [line.split("#")[0].strip() for line in text.splitlines() if line.split("#")[0].strip()]


def programs(files):
    """The files of a Rust repository that make a program. Tests, examples and benchmarks are none."""
    return [f for f in files if re.search(r"(^|/)src/(main\.rs$|bin/)", f)]


def chosen_targets(text, made):
    """The targets of a release. A repository with programs has to choose: a forgotten list means that nobody can install it."""
    listed = targets(text)
    if listed == ["none"]:
        if not re.search(r"^\s*none\s*#\s*\S", text, re.M):
            raise NotPossible("`none` in scripts/release-targets.txt needs the reason after a `#`")
        return []
    if "none" in listed:
        raise NotPossible("scripts/release-targets.txt says `none` and names targets")
    if not listed and made:
        raise NotPossible(f"this repository has programs ({', '.join(made[:3])}), but scripts/release-targets.txt does not say for which computers. "
                          "List every one that is supported, or write `none # the reason`")
    return listed


def read_targets():
    path = ROOT / "scripts" / "release-targets.txt"
    made = programs(git("ls-files").splitlines()) if (ROOT / "Cargo.toml").is_file() else []
    return chosen_targets(path.read_text(encoding="utf-8") if path.is_file() else "", made)


def verify(version, folder):
    names = [p.name for p in Path(folder).iterdir()]
    missing = [t for t in read_targets() if not any(f"-{version}-{t}." in n for n in names)]
    if missing:
        raise NotPossible(f"the release has no file for {', '.join(missing)}")


def self_test():
    def c(kind, breaking=False):
        return ("abc", kind, None, "x", breaking)
    log = "# Changelog\n\n## Unreleased\n\n- a\n\n## 0.2.0 — 2026-12-18\n\n- b\n\n## 0.1.0 (2026-12-01)\n\n- c\n"
    cases = [
        ("a fix raises the patch", next_version("0.3.1", [c("fix"), c("docs")]), "0.3.2"),
        ("a feature raises the minor", next_version("0.3.1", [c("fix"), c("feat")]), "0.4.0"),
        ("breaking below 1.0 raises the minor", next_version("0.3.1", [c("fix", True)]), "0.4.0"),
        ("breaking from 1.0 raises the major", next_version("1.3.1", [c("feat", True)]), "2.0.0"),
        ("a pre-release counts up", next_version("0.1.0-pre.16", [c("feat", True)]), "0.1.0-pre.17"),
        ("a suffix without a number", next_version("1.0.0-beta", [c("fix")]), "1.0.0-beta.1"),
        ("order of pre-releases", parse("1.0.0-pre.9") < parse("1.0.0-pre.10") < parse("1.0.0"), True),
        ("order of versions", parse("0.9.0") < parse("0.10.0"), True),
        ("the unreleased section", section(log, "Unreleased"), "- a"),
        ("a section with a dash", section(log, "0.2.0"), "- b"),
        ("a small file", size(1400), "1 KB"),
        ("a large file", size(2_460_000), "2.5 MB"),
        ("the last section", section(log, "0.1.0"), "- c"),
        ("a version that only starts the same", section(log, "0.2"), None),
        ("a pre-release heading does not match the release", section("## 0.1.0-pre.17 (2026-12-24)\n\n- old\n", "0.1.0"), None),
        ("a release candidate heading does not match the release", section("## 0.1.0-rc.1\n\n- rc\n", "0.1.0"), None),
        ("a bracketed pre-release heading does not match", section("## [0.1.0]-rc.1 (2026-12-24)\n\n- rc\n", "0.1.0"), None),
        ("a heading with a space and a dash matches", section("## 0.1.0 - 2026-12-24\n\n- dash\n", "0.1.0"), "- dash"),
        ("a bracketed heading with a date matches", section("## [0.1.0] (2026-12-24)\n\n- br\n", "0.1.0"), "- br"),
        ("groups", grouped([("a", "feat", "api", "add x (#7)", False), ("b", "ci", None, "y", False), ("c", "fix", None, "z", True)], ""),
         "### Breaking changes\n\n- Z\n\n### Features\n\n- **api:** Add x (#7)\n\n### Other changes\n\n- Y"),
        ("a link to the pull request", grouped([("a", "fix", None, "x (#7)", False)], "https://h/o/r"), "### Fixes\n\n- X ([#7](https://h/o/r/pull/7))"),
    ]
    long = arrange("a" * 5000 + "\n\n### Fixes\n\n- z", "L")
    cases += [("a long description is folded", long.startswith("### Fixes\n\n- z\n\n<details>"), True),
              ("a short one stays on top", arrange("a\n\n### Fixes\n\n- z", "L"), "a\n\n### Fixes\n\n- z")]
    feat, fix, broken = c("feat"), c("fix"), c("fix", True)
    cases += [
        ("too low for a feature", too_low("1.2.4", "1.2.3", [feat]), "1.3.0"),
        ("high enough for a feature", too_low("1.3.0", "1.2.3", [feat]), None),
        ("higher than needed", too_low("2.0.0", "1.2.3", [fix]), None),
        ("too low for a breaking change", too_low("1.3.0", "1.2.3", [broken]), "2.0.0"),
        ("breaking below 1.0", too_low("0.4.0", "0.3.1", [broken]), None),
        ("a pre-release of the right version", too_low("2.0.0-rc.1", "1.2.3", [broken]), None),
        ("a pre-release of a version that is too low", too_low("1.3.0-rc.1", "1.2.3", [broken]), "2.0.0"),
        ("out of the pre-releases", too_low("1.0.0", "1.0.0-rc.2", [broken]), None),
        ("a version changed by hand", len(check_versions("1.0.0", "1.0.1", "fix/x")), 1),
        ("a version that stays", check_versions("1.0.0", "1.0.0", "fix/x"), []),
        ("a release branch", check_versions("1.0.0", "1.1.0", "release/v1.1.0"), []),
        ("a release branch with another version", len(check_versions("1.0.0", "1.2.0", "release/v1.1.0")), 1),
        ("a title below its commits", len(check_title("fix: x", "", [fix, feat])), 1),
        ("a title that hides a breaking change", len(check_title("feat: x", "", [broken])), 1),
        ("a breaking title", check_title("fix(api)!: x", "", [broken]), []),
        ("breaking said in the description", check_title("fix: x", "a\nBREAKING CHANGE: y", [broken]), []),
        ("a title above its commits", check_title("feat: x", "", [fix]), []),
    ]
    cases.append(("targets", targets("# a\n\nx86_64-unknown-linux-musl # b\n aarch64-apple-darwin\n"), ["x86_64-unknown-linux-musl", "aarch64-apple-darwin"]))
    main = ["src/main.rs", "crates/a/src/bin/b.rs"]
    cases += [
        ("what makes a program", programs([*main, "src/lib.rs", "examples/main.rs", "tests/x/main.rs", "src/domain.rs"]), main),
        ("chosen targets", chosen_targets("x86_64-unknown-linux-musl\n", main), ["x86_64-unknown-linux-musl"]),
        ("none with a reason", chosen_targets("# a\nnone # a tool for ourselves\n", main), []),
        ("a library needs no list", chosen_targets("", []), []),
    ]
    for name, text in (("programs without a list", "# later\n"), ("none without a reason", "none\n"), ("none and a target", "none # x\na-b\n")):
        try:
            cases.append((name, chosen_targets(text, main), "refused"))
        except NotPossible:
            cases.append((name, "refused", "refused"))
    for bad in ("1.2", "v1.2.3", "01.2.3", "1.2.3+build", "latest"):
        try:
            parse(bad)
            cases.append((f"{bad} is refused", False, True))
        except NotPossible:
            cases.append((f"{bad} is refused", True, True))
    failed = [(n, got) for n, got, want in cases if got != want]
    for name, got in failed:
        print(f"FAIL {name}: {got!r}")
    print(f"{len(cases) - len(failed)} of {len(cases)} passed")
    return not failed


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--self-test", action="store_true")
    sub = p.add_subparsers(dest="command")
    sub.add_parser("plan").add_argument("--version", default="")
    sub.add_parser("apply").add_argument("new")
    sub.add_parser("targets")
    v = sub.add_parser("verify")
    v.add_argument("version")
    v.add_argument("folder")
    n = sub.add_parser("notes")
    n.add_argument("version")
    n.add_argument("--files")
    n.add_argument("--image", default="")
    n.add_argument("--digest", default="")
    k = sub.add_parser("check")
    k.add_argument("--base", required=True)
    k.add_argument("--branch", required=True)
    k.add_argument("--title", required=True)
    k.add_argument("--body-file", type=Path)
    a = p.parse_args()
    if a.self_test:
        return 0 if self_test() else 1
    if a.command == "plan":
        print("\n".join(f"{k}={v}" for k, v in plan(a.version.strip()).items()))
    elif a.command == "targets":
        print(json.dumps(read_targets()))
    elif a.command == "verify":
        verify(a.version, a.folder)
    elif a.command == "apply":
        parse(a.new)
        apply(a.new)
    elif a.command == "check":
        return 0 if check(a.base, a.branch, a.title, a.body_file.read_text(encoding="utf-8") if a.body_file else "") else 1
    elif a.command == "notes":
        print(notes(a.version, a.files, a.image, a.digest), end="")
    else:
        p.print_help()
        return 2
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (NotPossible, OSError) as error:
        print(f"::error::no release: {error}" if os.environ.get("GITHUB_ACTIONS") else f"no release: {error}", file=sys.stderr)
        sys.exit(2)
