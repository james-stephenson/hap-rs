#!/usr/bin/env python3
"""Check GitHub issues against docs/issues.md. The required sections are read from that file (section 6).

  check_issues.py [NUMBER ...]                              issues that exist; without a number every open issue,
                                                            and decisions that were closed but not recorded
  check_issues.py --draft FILE --title TITLE --labels A,B   a body that is not filed yet
  check_issues.py --template TYPE                           print an empty body
  check_issues.py --pull-request                            the issues named by the description in $BODY, and a
                                                            warning when the status issue is out of date
  check_issues.py --add N --before M [--note TEXT]          put an open issue in the plan, in the right form; or
                                                            --after M, or --under HEADING for the end of a list
  check_issues.py --plan                                    print the plan of the status issue, with the titles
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
FIELDS = "number,title,labels,milestone,body,url,state,stateReason"
CLOSES = re.compile(r"\b(?:close[sd]?|fix(?:e[sd])?|resolve[sd]?):?\s+#(\d+)", re.I)
REFS = re.compile(r"\brefs?:?\s+#(\d+)", re.I)
BOX = re.compile(r"^\s*[-*] \[([ xX])\] (.*)$")
MENTION = re.compile(r"(?<![\w/-])#(\d+)\b")
STATUS_TITLE = re.compile(r"Roadmap: \S+ \S+ \S.*")  # says where this project is heading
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


def check(title, labels, body, milestone, required, check_sections=False):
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

    if len(types) != 1:
        return problems
    # When checking a draft/issue with needs-detail directly, skip section errors;
    # check_link reports both needs-detail and all section problems in one pass.
    if "needs-detail" in labels and not check_sections:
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


def check_closed(issue, required):
    """Return problems for a closed issue; only COMPLETED issues are checked."""
    if issue.get("stateReason") != "COMPLETED":
        return []
    labels = [x["name"] for x in issue["labels"]]
    problems = []
    if "needs-detail" in labels:
        problems.append("has the label needs-detail")
    problems += check(issue["title"], labels, issue["body"], issue["milestone"], required, check_sections=True)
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
    problems = check(issue["title"], labels, issue["body"], issue["milestone"], required, check_sections=True)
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


def check_status(title, body, issues):
    """Return the problems of the pinned status issue. `issues` maps every number to title, state, labels, milestone."""
    problems = []
    body = re.sub(r"<!--.*?-->", "", (body or "").replace("\r\n", "\n"), flags=re.S)
    if not STATUS_TITLE.fullmatch(title):
        problems.append("the title is not `Roadmap: ` and where this project is heading, such as `Roadmap: fireplaces in Apple Home, safely`")
    for line in ("Goal", "Working on"):
        if not re.search(rf"^\*\*{line}:\*\* \S", body, re.M):
            problems.append(f"has no line `**{line}:**`")
    parts = sections(body)
    names = [n for n, _ in parts]
    for want in ("Needs you", "The plan", "Now"):
        if not any(n == want or n.startswith(want + ":") for n in names):
            problems.append(f"missing section `## {want}`")
    plan = dict(parts).get("The plan", "")
    if plan and len(re.findall(r"^\|.*\| \*\*Now\*\* \|$", plan, re.M)) != 1:
        problems.append("the plan needs exactly one row with the state **Now**")
    live = {n: i for n, i in issues.items() if i["state"] == "OPEN" and "status" not in i["labels"]}
    for name in sorted({i["milestone"] for i in live.values() if i["milestone"]}):
        if plan and not name.startswith("Backlog") and f"| {name} |" not in plan:
            problems.append(f"the plan has no row for `{name}`, which has open issues")

    work = "\n".join(text for n, text in parts if n.split(":")[0] in ("Now", "Next", "Later"))
    seen = []
    for line in work.split("\n"):
        box = BOX.match(line)
        if not box:
            plain = re.match(r"(?:[-*]|\d+\.) (?:\*\*)?#(\d+)", line)
            if plain:
                problems.append(f"`{line.strip()[:40]}` is not a checkbox")
                seen.append(int(plain.group(1)))
            continue
        text = box.group(2).replace("**", "").strip()
        text = text[: -len(", in progress")] if text.endswith(", in progress") else text
        number = re.match(r"#(\d+)\b\s*(.*)$", text)
        if not number:
            continue
        n, shown = int(number.group(1)), number.group(2)
        if n in seen:
            problems.append(f"#{n} is listed twice")
        seen.append(n)
        issue = issues.get(n)
        if issue is None:
            problems.append(f"#{n} is not an issue of this repository")
            continue
        severity = [s for s in SEVERITIES if s in issue["labels"]]
        wanted = f"({severity[0]})" if severity else ""
        if shown != wanted:
            problems.append(after_number(n, shown, wanted, issue["title"]))
        if (box.group(1) != " ") != (issue["state"] == "CLOSED"):
            problems.append(f"#{n} is {issue['state'].lower()}, but its box says otherwise")
    for n in MENTION.findall((re.search(r"^\*\*Working on:\*\*(.*)$", body, re.M) or [None, ""])[1]):
        if int(n) not in live:
            problems.append(f"Working on names #{n}, which is not open")
    for n in sorted(set(live) - set(seen)):
        if "decision" not in live[n]["labels"]:
            problems.append(f"#{n} is open in `{live[n]['milestone'] or 'no milestone'}`, but it is not in Now, Next or Later")
    later = dict(parts).get("Later", "")
    if re.search(r"^- \[", re.sub(r"<details>.*?</details>", "", later, flags=re.S), re.M):
        problems.append("a list under Later is not folded with `<details>`")
    return problems + check_needs_you(parts, live)


def after_number(n, shown, wanted, title):
    """What to do about the text after a number. GitHub shows the title of an issue in a list, so it is never written."""
    line = f"`#{n}{' ' + wanted if wanted else ''}`"
    if shown.lower().startswith(title.lower()[:20]):
        return f"#{n} repeats its title, which GitHub shows already; write only {line}"
    if not shown:
        return f"#{n} should read {line}"
    return f"#{n} has other text after the number; write only {line}, and a note on an indented line below"


def with_titles(body, issues):
    """The plan for someone who reads the text and not the page, where a number has no title."""
    def add(found):
        n = int(found.group(2))
        return f"{found.group(1)}#{n} {issues[n]['title']}" if n in issues else found.group(0)
    return re.sub(r"^(\s*- (?:\[[ xX]\] )?(?:\*\*)?)#(\d+)\b", add, body.replace("\r\n", "\n"), flags=re.M)


def item(n, issue, note=""):
    """The line of an issue in the plan, with its note below it."""
    severity = [s for s in SEVERITIES if s in issue["labels"]]
    return [f"- [ ] #{n}" + (f" ({severity[0]})" if severity else "")] + ([f"  - {note}"] if note else [])


def add_item(body, n, issues, before=None, after=None, under=None, note=""):
    """The body of the status issue with one more item. Raises ValueError with the reason when it does not belong there."""
    issue = issues.get(n)
    if issue is None:
        raise ValueError(f"#{n} is not an issue of this repository")
    if issue["state"] != "OPEN" or "status" in issue["labels"]:
        raise ValueError(f"#{n} is {'the status issue' if 'status' in issue['labels'] else 'closed'}, so it is not put in the plan")
    if "decision" in issue["labels"]:
        raise ValueError(f"#{n} is a decision. Write it under `### Decisions`, with **Recommended:** and **If you do not answer:**")
    if note and note.strip().lower().startswith(issue["title"].lower()[:20]):
        raise ValueError("the note repeats the title, which GitHub shows already")
    lines = body.replace("\r\n", "\n").split("\n")
    place = {}
    for at, line in enumerate(lines):
        box = re.match(r"- \[[ xX]\] (?:\*\*)?#(\d+)\b", line)
        if box:
            place.setdefault(int(box.group(1)), at)
    if n in place:
        raise ValueError(f"#{n} is in the plan already, on line {place[n] + 1}")

    def end(at):  # the line after an item and its notes
        at += 1
        while at < len(lines) and re.match(r"\s+\S", lines[at]):
            at += 1
        return at
    if under is not None:
        heads = [at for at, x in enumerate(lines) if (h := re.match(r"(?:#{2,3} |<details><summary>)(.*?)(?:</summary>)?$", x)) and h.group(1).lower().startswith(under.lower())]
        if len(heads) != 1:
            raise ValueError(f"{len(heads)} headings start with `{under}`; name one of them")
        stop = next((at for at in range(heads[0] + 1, len(lines)) if re.match(r"#{2,3} |</?details>", lines[at])), len(lines))
        items = [at for at in place.values() if heads[0] < at < stop]
        at = end(max(items)) if items else heads[0] + 1
        new = item(n, issue, note)
        if not items and lines[heads[0]].startswith("<details>"):
            new = ["", *new]  # Markdown inside of <details> starts after an empty line
    else:
        other = before if before is not None else after
        if other not in place:
            raise ValueError(f"#{other} is not in the plan")
        at, new = (place[other] if before is not None else end(place[other])), item(n, issue, note)
    return "\n".join(lines[:at] + new + lines[at:])


def add_to_plan(n, note, **where):
    """Put an issue in the plan. The body is read again right before it is written, so that a change by someone else stays."""
    issues = all_issues()
    found = gh_json("issue", "list", "--state", "open", "--label", "status", "--json", "number")
    if len(found) != 1:
        raise ValueError(f"expected one open issue with the label `status`, found {len(found)}")
    number = str(found[0]["number"])
    for _ in range(3):
        now = gh_json("issue", "view", number, "--json", "body,updatedAt")
        body = add_item(now["body"], n, issues, note=note, **where)
        if gh_json("issue", "view", number, "--json", "updatedAt")["updatedAt"] != now["updatedAt"]:
            continue
        gh("issue", "edit", number, "--body-file", "-", data=body)
        if f"#{n}" not in gh_json("issue", "view", number, "--json", "body")["body"]:
            raise RuntimeError(f"#{number} does not have #{n} after writing; somebody wrote at the same time, so try again")
        print("\n".join(x for x in with_titles("\n".join(item(n, issues[n], note)), issues).split("\n")))
        print(f"added to #{number}")
        return
    raise RuntimeError(f"#{number} keeps changing; try again")


def check_needs_you(parts, live):
    """The section for the owner: before the plan, with every open decision and nothing that is settled."""
    names = [n for n, _ in parts]
    if "Needs you" not in names:
        return []
    problems = []
    if "The plan" in names and names.index("Needs you") > names.index("The plan"):
        problems.append("`## Needs you` comes before `## The plan`")
    text = dict(parts)["Needs you"]
    for want in ("Decisions", "To do"):
        if not re.search(rf"^### {want}\n+\S", text, re.M):
            problems.append(f"`## Needs you` has no `### {want}`, or it is empty; write None")
    found = re.search(r"^### Decisions\n(.*?)(?=^### |\Z)", text, re.M | re.S)
    listed = {}
    for item in re.split(r"^(?=- \[)", found.group(1) if found else "", flags=re.M):
        box = re.match(r"- \[[ xX]\] (?:\*\*)?#(\d+)\b", item)
        if box:
            listed[int(box.group(1))] = item
    for n, item in listed.items():
        if n not in live or "decision" not in live[n]["labels"]:
            problems.append(f"#{n} under Decisions is not an open decision")
        elif not re.fullmatch(rf"- \[[ xX]\] (?:\*\*)?#{n}(?:\*\*)?", item.split("\n")[0].strip()):
            problems.append(after_number(n, item.split("\n")[0].split(f"#{n}", 1)[1].strip(" *"), "", live[n]["title"]))
        elif "**Answered" not in item and not ("**Recommended:**" in item and "**If you do not answer:**" in item):
            problems.append(f"#{n} needs the lines **Recommended:** and **If you do not answer:**")
    for n in sorted(n for n, i in live.items() if "decision" in i["labels"] and n not in listed):
        problems.append(f"#{n} is an open decision, but it is not under Decisions")
    return problems


def plan_warning(number, problems):
    """One annotation for a pull request, or None. A line break in an annotation is written %0A."""
    if not problems:
        return None
    lines = [f"The plan in #{number} is out of date. This does not block the pull request."] + [f"- {p}" for p in problems]
    return "::warning title=Status issue::" + "%0A".join(x.replace("%", "%25").replace("\n", " ") for x in lines)


def warn_about_plan():
    """Print a warning when the status issue is out of date. A pull request never fails for it, also not on an error."""
    try:
        for i in gh_json("issue", "list", "--state", "open", "--label", "status", "--json", "number,title,body"):
            print(plan_warning(i["number"], check_status(i["title"], i["body"], all_issues())) or f"plan #{i['number']} ok")
    except Exception as error:
        print(f"::notice title=Status issue::the plan could not be checked: {type(error).__name__}")


def all_issues():
    got = gh_json("issue", "list", "--state", "all", "--limit", "2000", "--json", "number,title,state,labels,milestone")
    return {i["number"]: {"title": i["title"], "state": i["state"], "labels": [x["name"] for x in i["labels"]],
                          "milestone": (i["milestone"] or {}).get("title")} for i in got}


def gh_json(*args):
    return json.loads(gh(*args))


def gh(*args, data=None):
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
    got = subprocess.run(["gh", *args, "-R", f"{owner}/{name}"], input=data, capture_output=True, text=True, env=env)
    if got.returncode:
        raise RuntimeError(got.stderr.strip() or "gh failed")
    return got.stdout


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
    known = {
        1: {"title": "It fails", "state": "CLOSED", "labels": ["bug", "P1"], "milestone": "Phase 1: a"},
        2: {"title": "Add it", "state": "OPEN", "labels": ["feature"], "milestone": "Phase 1: a"},
        3: {"title": "Later", "state": "OPEN", "labels": ["task"], "milestone": "Phase 2: b"},
        4: {"title": "Some day", "state": "OPEN", "labels": ["task"], "milestone": "Backlog"},
        5: {"title": "Should it?", "state": "OPEN", "labels": ["decision"], "milestone": "Backlog"},
        9: {"title": "Roadmap: fireplaces in Apple Home", "state": "OPEN", "labels": ["status"], "milestone": None},
    }
    plan = ("**Goal:** x.\n**Working on:** #2\n\n## Needs you\n### Decisions\n"
            "- [ ] #5\n  - **Recommended:** yes.\n  - **If you do not answer:** no.\n\n### To do\n- None\n\n"
            "## The plan\n| Phase | When it is done | State |\n| --- | --- | --- |\n"
            "| Phase 1: a | x | **Now** |\n| Phase 2: b | y | Next |\n\n## Now: a\n### First\n- [x] #1 (P1)\n"
            "- [ ] **#2**, in progress\n  - Needs o/r#7.\n\n## Later\n<details><summary>Phase 2: b</summary>\n\n"
            "- [ ] #3\n- [ ] #4\n\n</details>\n")
    boards = [
        ("a good status issue", plan, None),
        ("a box that was not ticked", plan.replace("[x] #1", "[ ] #1"), "is closed"),
        ("a box ticked too early", plan.replace("[ ] **#2", "[x] **#2"), "is open"),
        ("a title after the number", plan.replace("**#2**", "**#2 Add it**"), "repeats its title"),
        ("a title of a bug", plan.replace("#1 (P1)", "#1 It fails (P1)"), "repeats its title"),
        ("another text after the number", plan.replace("- [ ] #3\n", "- [ ] #3 when there is time\n"), "a note on an indented line"),
        ("a title of a decision", plan.replace("- [ ] #5\n", "- [ ] #5 Should it?\n"), "repeats its title"),
        ("a bug without its severity", plan.replace(" (P1)", ""), "should read"),
        ("a number alone", plan.replace("**#2**, in progress", "#2"), None),
        ("in progress without bold", plan.replace("**#2**, in progress", "#2, in progress"), None),
        ("a numbered list", plan.replace("- [ ] **#2**, in progress", "1. #2"), "not a checkbox"),
        ("an open issue left out", plan.replace("- [ ] **#2**, in progress\n", "").replace("#2\n", "none\n"), "not in Now"),
        ("a later issue left out", plan.replace("- [ ] #4\n", ""), "not in Now"),
        ("a later list in the open", plan.replace("<details><summary>Phase 2: b</summary>\n", "").replace("</details>\n", ""), "not folded"),
        ("a decision left out", plan.replace("- [ ] #5\n", "- None\n"), "is an open decision"),
        ("a decision without a default", plan.replace("  - **If you do not answer:** no.\n", ""), "needs the lines"),
        ("a decision that is settled", plan.replace("- [ ] #5\n", "- [ ] #1\n- [ ] #5\n"), "not an open decision"),
        ("an empty part for the owner", plan.replace("### To do\n- None\n", "### To do\n"), "To do"),
        ("a phase without a row", plan.replace("| Phase 2: b | y | Next |\n", ""), "no row for"),
        ("no current phase", plan.replace("**Now**", "Next"), "exactly one row"),
        ("working on something closed", plan.replace("on:** #2", "on:** #1"), "not open"),
        ("no section for the owner", plan.replace("## Needs you", "## Other"), "Needs you"),
        ("the owner comes last", plan.replace("## The plan", "## Zz").replace("## Needs you", "## The plan\n| Phase 1: a | x | **Now** |\n| Phase 2: b | x | Next |\n\n## Needs you"), "comes before"),
        ("an unknown number", plan.replace("- [x] #1", "- [ ] #8\n- [x] #1"), "not an issue"),
    ]
    for name, text, expect in boards:
        got = check_status("Roadmap: fireplaces in Apple Home", text, known)
        if not (got == [] if expect is None else len(got) == 1 and expect in got[0]):
            failed += 1
            print(f"FAIL {name}: {got}")
    more = {**known, 6: {"title": "It is slow", "state": "OPEN", "labels": ["bug", "P2"], "milestone": "Phase 1: a"},
            7: {"title": "Nicer", "state": "OPEN", "labels": ["feature"], "milestone": "Phase 2: b"}}
    adds = [
        ("before another", dict(n=6, before=2), "- [x] #1 (P1)\n- [ ] #6 (P2)\n- [ ] **#2**"),
        ("after one with a note", dict(n=6, after=2), "  - Needs o/r#7.\n- [ ] #6 (P2)\n\n## Later"),
        ("at the end of a folded list", dict(n=7, under="Phase 2"), "- [ ] #4\n- [ ] #7\n\n</details>"),
        ("at the end of a group, with a note", dict(n=7, under="First", note="Waits for #6."), "- [ ] #7\n  - Waits for #6.\n\n## Later"),
        ("one that is there", dict(n=3, before=2), "in the plan already"),
        ("a closed one", dict(n=1, before=2), "is closed"),
        ("a decision", dict(n=5, before=2), "is a decision"),
        ("one that does not exist", dict(n=99, before=2), "not an issue"),
        ("next to one that is not there", dict(n=6, before=88), "#88 is not in the plan"),
        ("under no heading", dict(n=6, under="Nowhere"), "0 headings"),
        ("a note that is the title", dict(n=7, before=2, note="Nicer"), "repeats the title"),
    ]
    for name, how, expect in adds:
        try:
            got = add_item(plan, issues=more, **how)
        except ValueError as error:
            got = str(error)
        if expect not in got:
            failed += 1
            print(f"FAIL add {name}: {got}")
    for title, good in (("Roadmap: fireplaces in Apple Home", True), ("Status: the order of work", False), ("Roadmap", False), ("Roadmap: next", False)):
        if any("the title" in x for x in check_status(title, plan, known)) == good:
            failed += 1
            print(f"FAIL title of the plan: {title}")
    filled = with_titles(plan, known)
    if "- [ ] **#2 Add it**, in progress" not in filled or "- [ ] #5 Should it?" not in filled or "**Working on:** #2\n" not in filled:
        failed += 1
        print(f"FAIL the plan with titles: {filled}")
    warning = plan_warning(7, ["#1 is closed, 100% done", "#2 is open"]) or ""
    if plan_warning(7, []) is not None or "\n" in warning or not warning.endswith("%0A- #1 is closed, 100%25 done%0A- #2 is open"):
        failed += 1
        print(f"FAIL the warning about the plan: {warning}")
    sample_title = "Add the thing"
    closed_cases = [
        ("closed completed stub", {"title": sample_title, "labels": [{"name": "task"}, {"name": "needs-detail"}], "body": "One line", "milestone": 1, "stateReason": "COMPLETED"}, ["needs-detail", "missing section"]),
        ("closed completed valid", {"title": sample_title, "labels": [{"name": "task"}], "body": body("task"), "milestone": 1, "stateReason": "COMPLETED"}, []),
        ("closed not planned stub", {"title": sample_title, "labels": [{"name": "task"}, {"name": "needs-detail"}], "body": "One line", "milestone": 1, "stateReason": "NOT_PLANNED"}, []),
        ("closed duplicate stub", {"title": sample_title, "labels": [{"name": "task"}, {"name": "needs-detail"}], "body": "One line", "milestone": 1, "stateReason": "DUPLICATE"}, []),
    ]
    for name, item, expect in closed_cases:
        got = check_closed(item, required)
        if not (got == [] if not expect else all(any(e in g for g in got) for e in expect)):
            failed += 1
            print(f"FAIL {name}: {got}")
    total = len(cases) + len(texts) + len(gates) + len(boards) + len(adds) + 12 + len(closed_cases)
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
    p.add_argument("--plan", action="store_true")
    p.add_argument("--add", type=int, metavar="N")
    where = p.add_mutually_exclusive_group()
    where.add_argument("--before", type=int, metavar="M")
    where.add_argument("--after", type=int, metavar="M")
    where.add_argument("--under", metavar="HEADING")
    p.add_argument("--note", default="")
    a = p.parse_args()
    required = required_sections()
    if a.self_test:
        return 0 if self_test(required) else 1
    if a.pull_request:
        ok = check_pull_request(os.environ.get("BODY"), required)
        warn_about_plan()
        return 0 if ok else 1
    if a.add:
        if a.before is None and a.after is None and a.under is None:
            p.error("say where: --before M, --after M or --under HEADING")
        add_to_plan(a.add, a.note.strip(), before=a.before, after=a.after, under=a.under)
        return 0
    if a.plan:
        for i in gh_json("issue", "list", "--state", "open", "--label", "status", "--json", "body"):
            print(with_titles(i["body"], all_issues()))
        return 0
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
        closed = gh_json("issue", "list", "--state", "closed", "--limit", "1000", "--json", FIELDS)
        for i in sorted(closed, key=lambda x: x["number"]):
            if i.get("stateReason") != "COMPLETED":
                continue
            labels = [x["name"] for x in i["labels"]]
            problems = check_closed(i, required)
            if "decision" in labels and not recorded(i["number"], ROOT):
                problems.append("was closed, but docs/decisions.md does not name it: open it again (docs/issues.md, section 9)")
            bad += bool(problems)
            if problems:
                print(f"#{i['number']} {i['title']}")
                print("".join(f"  - {x}\n" for x in problems), end="")
    for i in sorted(issues, key=lambda x: x["number"]):
        labels = [x["name"] for x in i["labels"]]
        if i.get("state") == "CLOSED":
            problems = check_closed(i, required)
        else:
            problems = check(i["title"], labels, i["body"], i["milestone"], required)
            if "status" in labels:
                problems += check_status(i["title"], i["body"], all_issues())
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
