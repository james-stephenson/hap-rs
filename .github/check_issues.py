#!/usr/bin/env python3
"""Check GitHub issues against docs/issues.md. The required sections are read from that file (section 6).

  check_issues.py [NUMBER ...]                              issues that exist; every open issue when no number is given
  check_issues.py --draft FILE --title TITLE --labels A,B   a body that is not filed yet
  check_issues.py --template TYPE                           print an empty body
  check_issues.py --self-test

Exit code: 0 when everything passes, 1 when something does not, 2 when the check could not run.
"""
import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TYPES = ("bug", "feature", "task", "experiment", "decision")
SEVERITIES = ("P1", "P2", "P3")
FIELDS = "number,title,labels,milestone,body"
ITEM_CODE = re.compile(r"^(?:[A-Z]{1,3}-?[A-Z]?\d+[a-z]?|[A-Z])(?: \([^)]*\))?: ")
TYPE_PREFIX = re.compile(r"^(?:bug|defect|feature|enhancement|task|spec|experiment|decision|decide)\b[^:]{0,6}: ", re.I)


def required_sections():
    text = (ROOT / "docs/issues.md").read_text(encoding="utf-8")
    part = text.split("\n## 6. ", 1)[1].split("\n## ", 1)[0]
    rows = dict(re.findall(r"^\| `(\w+)` \| (.+) \|$", part, re.M))
    if sorted(rows) != sorted(TYPES):
        raise ValueError(f"docs/issues.md section 6 lists {sorted(rows)}, expected {sorted(TYPES)}")
    return {t: [s.strip() for s in names.split(",")] for t, names in rows.items()}


def sections(body):
    """Return [(heading, text)] for `##` headings, ignoring anything inside a code block or an HTML comment."""
    found, fence = [], None
    for line in re.sub(r"<!--.*?-->", "", body or "", flags=re.S).replace("\r\n", "\n").split("\n"):
        mark = re.match(r"\s*(`{3,}|~{3,})", line)
        if mark and fence is None:
            fence = mark.group(1)
        elif mark and mark.group(1).startswith(fence) and not line.strip().strip(fence[0]):
            fence = None
        elif fence is None and line.startswith("## "):
            found.append([line[3:].strip(), []])
            continue
        if found:
            found[-1][1].append(line)
    return [(name, "\n".join(lines).strip()) for name, lines in found]


def check(title, labels, body, milestone, required):
    """Return the problems of one issue. `milestone` None means missing; False means do not check."""
    if "status" in labels:
        return [] if not set(labels) & set(TYPES) else ["the status issue must not have a type label"]
    problems = []
    types = [t for t in TYPES if t in labels]
    if len(types) != 1:
        problems.append(f"needs exactly one type label ({', '.join(TYPES)}); has {', '.join(types) or 'none'}")
    severity = [s for s in SEVERITIES if s in labels]
    if types == ["bug"] and len(severity) != 1:
        problems.append(f"a bug needs exactly one of {', '.join(SEVERITIES)}")
    if types and "bug" not in types and severity:
        problems.append(f"only a bug has a severity; remove {', '.join(severity)}")
    if milestone is None:
        problems.append("needs a milestone (Backlog when no phase fits)")

    if len(title) > 72:
        problems.append(f"the title has {len(title)} characters; the limit is 72")
    if title.rstrip().endswith(("...", "\u2026")):
        problems.append("the title is cut off")
    if TYPE_PREFIX.match(title):
        problems.append("the title has a type prefix; the label says it")
    elif ITEM_CODE.match(title):
        problems.append("the title starts with an item code; put it in the body as `Former ID:`")
    if types and types[0] in ("experiment", "decision") and not title.rstrip().endswith("?"):
        problems.append(f"the title of a {types[0]} is a question")

    if len(types) != 1 or "needs-detail" in labels:
        return problems
    have = sections(body)
    names = [n for n, _ in have]
    want = required[types[0]]
    for name in want:
        if name not in names:
            problems.append(f"missing section `## {name}`")
        elif not dict(have)[name]:
            problems.append(f"section `## {name}` is empty")
    order = [n for n in names if n in want]
    if order != sorted(order, key=want.index):
        problems.append("the required sections are out of order")
    text = dict(have)
    if text.get("Acceptance") and not re.search(r"^\s*[-*] \[[ xX]\] \S", text["Acceptance"], re.M):
        problems.append("Acceptance has no checkbox (`- [ ] ...`)")
    if text.get("Cause") and not re.match(r"\W*(confirmed|suspected|none)\b", text["Cause"], re.I):
        problems.append("Cause must start with Confirmed or Suspected")
    if "blocked" in labels and re.match(r"\W*none\b", text.get("Depends on", "none") or "none", re.I):
        problems.append("labeled blocked, but Depends on names nothing")
    if re.search(r"#<|<this issue>|<issue>", body or ""):
        problems.append("a placeholder was left in the body")
    if re.search(r"/Users/\w|/home/\w", body or ""):
        problems.append("the body has a path from someone's machine")
    return problems


def gh_json(*args):
    """Run gh on the repository that `origin` names: in a fork, gh would otherwise use the upstream repository.

    When several accounts are signed in, the owner's is used for this process only; the active one does not change.
    """
    url = subprocess.run(["git", "-C", str(ROOT), "remote", "get-url", "origin"], capture_output=True, text=True).stdout
    found = re.search(r"[:/]([^/:]+)/([^/]+?)(?:\.git)?\s*$", url)
    if not found:
        raise RuntimeError("the remote `origin` does not name a GitHub repository")
    owner, name = found.groups()
    env = dict(os.environ)
    if not (env.get("GH_TOKEN") or env.get("GITHUB_TOKEN")):
        got = subprocess.run(["gh", "auth", "token", "--user", owner], capture_output=True, text=True)
        if got.returncode == 0 and got.stdout.strip():
            env["GH_TOKEN"] = got.stdout.strip()
    got = subprocess.run(["gh", *args, "-R", f"{owner}/{name}"], capture_output=True, text=True, env=env)
    if got.returncode:
        raise RuntimeError(got.stderr.strip() or "gh failed")
    return json.loads(got.stdout)


def self_test(required):
    def body(kind, **change):
        text = {n: "Something." for n in required[kind]}
        text.update({"Acceptance": "- [ ] It exits 0", "Depends on": "None"})
        if kind == "bug":
            text["Cause"] = "Confirmed: `f` in `a.rs`."
        text.update(change)
        return "\n\n".join(f"## {n}\n{t}" for n, t in text.items() if t is not None)

    good = "Commit the lock file"
    cases = [
        ("a ready task", good, ["task"], body("task"), 1, None),
        ("a ready bug", "It loses data", ["bug", "P1"], body("bug"), 1, None),
        ("a stub that says so", good, ["task", "needs-detail"], "", 1, None),
        ("the status issue", "Order of work", ["status"], "", None, None),
        ("a missing section", good, ["task"], body("task", Tests=None), 1, "missing section `## Tests`"),
        ("no type", good, [], body("task"), 1, "exactly one type"),
        ("two types", good, ["task", "feature"], body("task"), 1, "exactly one type"),
        ("a bug without severity", "It loses data", ["bug"], body("bug"), 1, "exactly one of P1"),
        ("a task with severity", good, ["task", "P1"], body("task"), 1, "only a bug"),
        ("no milestone", good, ["task"], body("task"), None, "milestone"),
        ("a long title", "x" * 73, ["task"], body("task"), 1, "limit is 72"),
        ("a cut title", "Install a tool and ...", ["task"], body("task"), 1, "cut off"),
        ("a type prefix", "Bug: it fails", ["bug", "P2"], body("bug"), 1, "type prefix"),
        ("an item code", "HG-F1: the framework", ["task"], body("task"), 1, "item code"),
        ("a chunk code", "K (W3): compare", ["task"], body("task"), 1, "item code"),
        ("a decision that does not ask", "Drop mirror sync", ["decision"], body("decision"), 1, "is a question"),
        ("an empty section", good, ["task"], body("task", Scope=""), 1, "is empty"),
        ("only a comment", good, ["task"], body("task", Scope="<!-- what -->"), 1, "is empty"),
        ("a heading in a code block", good, ["task"], body("task", Scope=None, Goal="```\n## Scope\nx\n```"), 1, "missing section `## Scope`"),
        ("no checkbox", good, ["task"], body("task", Acceptance="It works."), 1, "no checkbox"),
        ("a guess as a cause", "It loses data", ["bug", "P1"], body("bug", Cause="The parser."), 1, "Confirmed or Suspected"),
        ("blocked by nothing", good, ["task", "blocked"], body("task"), 1, "names nothing"),
        ("a placeholder", good, ["task"], body("task", Scope="Closes #<this issue>"), 1, "placeholder"),
        ("a local path", good, ["task"], body("task", Scope="/Users/someone/x"), 1, "someone's machine"),
    ]
    failed = 0
    for name, title, labels, text, milestone, expect in cases:
        got = check(title, labels, text, milestone, required)
        ok = got == [] if expect is None else len(got) == 1 and expect in got[0]
        failed += not ok
        if not ok:
            print(f"FAIL {name}: {got}")
    print(f"{len(cases) - failed} of {len(cases)} passed")
    return failed == 0


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("numbers", nargs="*", type=int)
    p.add_argument("--draft", type=Path)
    p.add_argument("--title", default="")
    p.add_argument("--labels", default="")
    p.add_argument("--template", choices=TYPES)
    p.add_argument("--self-test", action="store_true")
    a = p.parse_args()
    required = required_sections()
    if a.self_test:
        return 0 if self_test(required) else 1
    if a.template:
        filled = {"Acceptance": "- [ ] ", "Cause": "Suspected: ", "Reproduce": "1. ", "Depends on": "None"}
        print("\n\n".join(f"## {n}\n{filled.get(n, '')}".rstrip("\n") for n in required[a.template]))
        return 0
    if a.draft:
        labels = [x.strip() for x in a.labels.split(",") if x.strip()]
        problems = check(a.title, labels, a.draft.read_text(encoding="utf-8"), False, required)
        if not a.title:
            problems.insert(0, "give the title with --title")
        print("\n".join(problems) or "ok")
        return 1 if problems else 0
    if a.numbers:
        issues = [gh_json("issue", "view", str(n), "--json", FIELDS) for n in a.numbers]
    else:
        issues = gh_json("issue", "list", "--state", "open", "--limit", "1000", "--json", FIELDS)
    bad = waiting = 0
    for i in sorted(issues, key=lambda x: x["number"]):
        labels = [x["name"] for x in i["labels"]]
        problems = check(i["title"], labels, i["body"], i["milestone"], required)
        waiting += "needs-detail" in labels
        bad += bool(problems)
        if problems:
            print(f"#{i['number']} {i['title']}")
            print("".join(f"  - {x}\n" for x in problems), end="")
    print(f"{len(issues)} checked, {bad} with problems, {waiting} waiting for detail")
    return 1 if bad else 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (RuntimeError, ValueError, OSError) as error:
        print(f"could not check: {error}", file=sys.stderr)
        sys.exit(2)
