#!/usr/bin/env python3
"""Check GitHub issues against docs/issues.md. The required sections are read from that file (section 6).

  check_issues.py [NUMBER ...]                              issues that exist; without a number every open issue,
                                                            and decisions that were closed but not recorded
  check_issues.py --draft FILE --title TITLE --labels A,B   a body that is not filed yet
  check_issues.py --template TYPE                           print an empty body
  check_issues.py --pull-request                            the issues named by the description in $BODY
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
FIELDS = "number,title,labels,milestone,body,url"
CLOSES = re.compile(r"\b(?:close[sd]?|fix(?:e[sd])?|resolve[sd]?):?\s+#(\d+)", re.I)
REFS = re.compile(r"\brefs?:?\s+#(\d+)", re.I)
NO_ISSUE = re.compile(r"^\W*Issue: none\b[\s,.:;-]*(.*)$", re.I | re.M)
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


def links(description):
    """Return (closes, refs, reason): issue numbers, and the reason of an `Issue: none` line, None without one."""
    text = re.sub(r"<!--.*?-->|```.*?```|`[^`\n]*`", "", (description or "").replace("\r\n", "\n"), flags=re.S)
    closes = sorted({int(n) for n in CLOSES.findall(text)})
    refs = sorted({int(n) for n in REFS.findall(text)} - set(closes))
    none = NO_ISSUE.search(text)
    return closes, refs, none.group(1).strip() if none else None


def recorded(number, folder):
    """Whether docs/decisions.md in this folder names the issue."""
    path = Path(folder) / "docs/decisions.md"
    return path.is_file() and re.search(rf"#{number}\b", path.read_text(encoding="utf-8")) is not None


def check_link(issue, closes, required, is_recorded=False):
    """Return why this pull request must not be merged for the issue it names."""
    labels = [x["name"] for x in issue["labels"]]
    if "/pull/" in issue["url"]:
        return ["is a pull request, not an issue"]
    if "status" in labels:
        return ["is the status issue, which holds the order and is never closed"] if closes else []
    problems = check(issue["title"], labels, issue["body"], issue["milestone"], required)
    if "needs-detail" in labels:
        problems.append("has the label needs-detail: fill in its sections, then remove the label")
    if closes and "blocked" in labels:
        problems.append("is blocked: remove the label if that is over, or say `Refs` instead of `Closes`")
    if closes and "decision" in labels:
        if not dict(sections(issue["body"])).get("Decision"):
            problems.append("is a decision without an answer: put it in the issue under `## Decision`")
        if not is_recorded:
            problems.append("is a decision that docs/decisions.md does not name: record it there in this pull request")
    return problems


def check_pull_request(description, required):
    closes, refs, reason = links(description)
    if not closes and not refs:
        if reason:
            print(f"no issue: {reason}")
            return True
        print("::error::the description names no issue. Add `Closes #N`, `Refs #N` for work that leaves the issue open, "
              "or a line `Issue: none, <reason>` (docs/issues.md, section 9)")
        return False
    ok = True
    for n in closes + refs:
        problems = check_link(gh_json("issue", "view", str(n), "--json", FIELDS), n in closes, required, recorded(n, Path.cwd()))
        for p in problems:
            print(f"::error::#{n} {p}")
        if not problems:
            print(f"#{n} ok")
        ok = ok and not problems
    if not ok:
        print("Correct the issue, then run this job again: python3 .github/check_issues.py N shows the same problems.")
    return ok


def gh_json(*args):
    """Run gh on the repository that `origin` names: in a fork, gh would otherwise use the upstream repository.

    When several accounts are signed in, the owner's is used for this process only; the active one does not change.
    """
    url = subprocess.run(["git", "-C", str(ROOT), "remote", "get-url", "origin"], capture_output=True, text=True).stdout
    found = re.search(r"[:/]([^/:]+)/([^/]+?)(?:\.git)?\s*$", "/" + os.environ.get("GITHUB_REPOSITORY", "") if os.environ.get("GITHUB_ACTIONS") else url)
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
    texts = [
        ("closes", "Closes #50", ([50], [], None)),
        ("in a list, any case", "- closes #5\n- Fixes: #6", ([5, 6], [], None)),
        ("refs", "Refs #56, which stays open. Closes #85", ([85], [56], None)),
        ("both for one issue", "Refs #5. Closes #5", ([5], [], None)),
        ("no issue, with a reason", "Issue: none, a typo", ([], [], "a typo")),
        ("no issue, without a reason", "Issue: none", ([], [], "")),
        ("a bare mention", "See #7 and `Closes #8`", ([], [], None)),
        ("the template's guidance", "<!-- Closes #9 -->", ([], [], None)),
        ("another repository", "Closes owner/repo#9", ([], [], None)),
        ("nothing", "", ([], [], None)),
    ]
    issue = {"title": good, "body": body("task"), "milestone": 1, "url": "https://github.com/o/r/issues/1"}
    gates = [
        ("closes a ready issue", ["task"], True, issue["url"], None),
        ("closes a stub", ["task", "needs-detail"], True, issue["url"], "needs-detail"),
        ("refers to a stub", ["task", "needs-detail"], False, issue["url"], "needs-detail"),
        ("closes the status issue", ["status"], True, issue["url"], "never closed"),
        ("names a pull request", ["task"], True, "https://github.com/o/r/pull/1", "not an issue"),
    ]
    for name, text, expect in texts:
        if links(text) != expect:
            failed += 1
            print(f"FAIL {name}: {links(text)}")
    for name, labels, closes, url, expect in gates:
        got = check_link({**issue, "labels": [{"name": x} for x in labels], "url": url}, closes, required)
        if not (got == [] if expect is None else len(got) == 1 and expect in got[0]):
            failed += 1
            print(f"FAIL {name}: {got}")
    answered = body("decision") + "\n\n## Decision\nYes, on 2026-12-24."
    asks = {**issue, "title": "Should it?", "labels": [{"name": "decision"}]}
    for name, text, closes, in_docs, expect in (
        ("closes a recorded decision", answered, True, True, []),
        ("closes a decision without a record", answered, True, False, ["does not name"]),
        ("closes a decision without an answer", body("decision"), True, True, ["without an answer"]),
        ("refers to an open decision", body("decision"), False, False, []),
    ):
        got = check_link({**asks, "body": text}, closes, required, in_docs)
        if len(got) != len(expect) or not all(e in g for e, g in zip(expect, got)):
            failed += 1
            print(f"FAIL {name}: {got}")
    held = {**issue, "labels": [{"name": "task"}, {"name": "blocked"}], "body": body("task", **{"Depends on": "#2"})}
    for closes, expect in ((True, 1), (False, 0)):
        if len(check_link(held, closes, required)) != expect:
            failed += 1
            print(f"FAIL a blocked issue, closes={closes}")
    total = len(cases) + len(texts) + len(gates) + 6
    print(f"{total - failed} of {total} passed")
    return failed == 0


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("numbers", nargs="*", type=int)
    p.add_argument("--draft", type=Path)
    p.add_argument("--title", default="")
    p.add_argument("--labels", default="")
    p.add_argument("--template", choices=TYPES)
    p.add_argument("--self-test", action="store_true")
    p.add_argument("--pull-request", action="store_true")
    a = p.parse_args()
    required = required_sections()
    if a.self_test:
        return 0 if self_test(required) else 1
    if a.pull_request:
        return 0 if check_pull_request(os.environ.get("BODY"), required) else 1
    if a.template:
        accept = "- [ ] "
        if a.template == "decision":
            accept += ("The answer is in this issue under `## Decision`\n"
                       "- [ ] Issues that follow from it are filed\n"
                       "- [ ] `docs/decisions.md` records it, in the pull request that closes this issue")
        filled = {"Acceptance": accept, "Cause": "Suspected: ", "Reproduce": "1. ", "Depends on": "None"}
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
    if not a.numbers:
        for i in gh_json("issue", "list", "--state", "closed", "--label", "decision", "--limit", "1000",
                         "--json", "number,title,stateReason"):
            if i["stateReason"] == "COMPLETED" and not recorded(i["number"], ROOT):
                bad += 1
                print(f"#{i['number']} {i['title']}\n  - was closed, but docs/decisions.md does not name it: "
                      "open it again (docs/issues.md, section 9)")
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
