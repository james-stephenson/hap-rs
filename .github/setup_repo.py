#!/usr/bin/env python3
"""Set up what a GitHub template does not copy: settings, labels, milestones, protection of main and the status issue.

  setup_repo.py                      show what differs from the standard; changes nothing
  setup_repo.py --apply              make the changes; safe to run again
  setup_repo.py --repo OWNER/NAME    another repository than the one `origin` names

A label that GitHub adds to every new repository is deleted when no issue has it. Other labels that are not part of the
standard are reported and never deleted.
Needs Python 3 and `gh`. Exit code: 0 when nothing differs, 1 when something does, 2 when it could not run.
"""
import argparse
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SETTINGS = {
    "allow_squash_merge": True, "allow_merge_commit": False, "allow_rebase_merge": False,
    "squash_merge_commit_title": "PR_TITLE", "squash_merge_commit_message": "PR_BODY",
    "delete_branch_on_merge": True, "has_issues": True, "has_wiki": False,
}
# The second one is also what lets the Release workflow open its pull request.
WORKFLOW = {"default_workflow_permissions": "read", "can_approve_pull_request_reviews": True}
LABELS = {
    "bug": ("d73a4a", "It does something other than what was promised"),
    "feature": ("a2eeef", "New or different behavior for a user or a calling tool"),
    "task": ("c5def5", "Work that changes no product behavior"),
    "experiment": ("d4c5f9", "The output is an answer, not a change"),
    "decision": ("fbca04", "The owner has to choose before anyone can act"),
    "status": ("0e8a16", "The pinned roadmap: what is done, what is next, and in which order"),
    "needs-detail": ("e99695", "Does not meet docs/issues.md section 6; work must not start"),
    "blocked": ("b60205", "Cannot start yet; the body says on what it depends"),
    "deferred": ("cccccc", "Chosen to wait; the body says what reopens it"),
    "P1": ("b60205", "Bug: data loss, security, crash, or false success"),
    "P2": ("d93f0b", "Bug: wrong result, or unusable without a workaround"),
    "P3": ("fef2c0", "Bug: noise, or an easy workaround"),
}
GITHUB_LABELS = ("accessibility", "documentation", "duplicate", "enhancement", "good first issue", "help wanted", "invalid",
                 "question", "wontfix")
SECURITY = ("secret_scanning", "secret_scanning_push_protection")
CHECKS = ("check", "conventional")
STATUS = """**Goal:** one sentence that says what this project is for.
**Working on:** nothing yet.

## Needs you
### Decisions
- None

[Open decisions in every repository](https://github.com/issues?q=is%3Aopen+is%3Aissue+label%3Adecision+user%3A{owner})

### To do
- None

## The plan
| Phase | When it is done | State |
| --- | --- | --- |
| Phase 1: first version | Say what works when this phase is done | **Now** |

## Now: first version
Nothing is filed yet.
"""


class Repo:
    def __init__(self, name, apply):
        self.name, self.owner, self.apply, self.differences = name, name.split("/")[0], apply, 0
        self.env = dict(os.environ)
        if not (self.env.get("GH_TOKEN") or self.env.get("GITHUB_TOKEN")):
            token = subprocess.run(["gh", "auth", "token", "--user", self.owner], capture_output=True, text=True)
            if token.returncode == 0 and token.stdout.strip():
                self.env["GH_TOKEN"] = token.stdout.strip()

    def call(self, path, method="GET", data=None, missing_ok=False):
        args = ["gh", "api", "-X", method, f"repos/{self.name}{path}"] + (["--input", "-"] if data is not None else [])
        got = subprocess.run(args, input=json.dumps(data) if data is not None else None, capture_output=True, text=True, env=self.env)
        if got.returncode:
            if missing_ok and re.search(r"HTTP (403|404)", got.stderr):
                return None
            raise RuntimeError(f"{method} {path or '/'}: {got.stderr.strip()}")
        return json.loads(got.stdout) if got.stdout.strip() else {}

    def issues(self):
        found, page = [], 1
        while batch := self.call(f"/issues?state=all&per_page=100&page={page}"):
            found, page = found + batch, page + 1
        return found

    def fix(self, what, path, method, data):
        """Report one difference, and correct it with --apply."""
        self.differences += 1
        print(("fixed: " if self.apply else "differs: ") + what)
        return self.call(path, method, data) if self.apply else None


def setup(repo):
    info = repo.call("")
    public = info["visibility"] == "public"
    wrong = {k: v for k, v in SETTINGS.items() if info.get(k) != v}
    if wrong:
        repo.fix("settings " + ", ".join(f"{k}={v}" for k, v in wrong.items()), "", "PATCH", wrong)
    rights = repo.call("/actions/permissions/workflow")
    if any(rights.get(k) != v for k, v in WORKFLOW.items()):
        repo.fix("the token of a workflow can only read by default, and a workflow can open a pull request", "/actions/permissions/workflow", "PUT", WORKFLOW)

    # Only a private repository pays for minutes. Its checks run with check_pull_request.py, and in a release. The switch for this is run_on.py.
    wanted = None if public else "false"
    have = (repo.call("/actions/variables/AUTOMATIC_CHECKS", missing_ok=True) or {}).get("value")
    if have != wanted and not (public and have != "false"):
        if public:
            repo.fix("checks start by themselves", "/actions/variables/AUTOMATIC_CHECKS", "DELETE", None)
        elif have is None:
            repo.fix("checks do not start by themselves", "/actions/variables", "POST", {"name": "AUTOMATIC_CHECKS", "value": "false"})
        else:
            repo.fix("checks do not start by themselves", "/actions/variables/AUTOMATIC_CHECKS", "PATCH", {"name": "AUTOMATIC_CHECKS", "value": "false"})
    if not repo.call("/actions/permissions").get("enabled"):
        print("note: Actions is off, so releases are made on your own machine; the owner decides with run_on.py")

    labels = {x["name"]: x for x in repo.call("/labels?per_page=100")}
    for name, (color, text) in LABELS.items():
        if name not in labels:
            repo.fix(f"label {name}", "/labels", "POST", {"name": name, "color": color, "description": text})
        elif (labels[name]["color"], labels[name]["description"]) != (color, text):
            repo.fix(f"color or description of label {name}", f"/labels/{name}", "PATCH", {"color": color, "description": text})
    # The issues themselves are read, because the filter by label can miss one that was filed a moment ago.
    issues = repo.issues()
    used = {x["name"] for i in issues for x in i["labels"]}
    other = sorted(set(labels) - set(LABELS))
    for name in [x for x in other if x in GITHUB_LABELS and x not in used]:
        repo.fix(f"unused label {name} removed", f"/labels/{name.replace(' ', '%20')}", "DELETE", None)
        other.remove(name)
    if other:
        print("note: labels outside the standard: " + ", ".join(other))

    milestones = [x["title"] for x in repo.call("/milestones?state=all&per_page=100")]
    if not milestones:
        repo.fix("milestone Phase 1: first version", "/milestones", "POST", {"title": "Phase 1: first version"})
    if not any(x.startswith("Backlog") for x in milestones):
        repo.fix("milestone Backlog", "/milestones", "POST", {"title": "Backlog"})

    if not any(i["state"] == "open" and "status" in {x["name"] for x in i["labels"]} for i in issues):
        made = repo.fix("the pinned status issue", "/issues", "POST", {
            "title": f"Roadmap: {info.get('description') or 'the first version that works'}", "labels": ["status"], "body": STATUS.format(owner=repo.owner)})
        if made:
            subprocess.run(["gh", "issue", "pin", str(made["number"]), "-R", repo.name], env=repo.env, check=True, capture_output=True)

    if not repo.call("/immutable-releases").get("enabled"):
        repo.fix("immutable releases", "/immutable-releases", "PUT", None)

    if public:
        have = info.get("security_and_analysis") or {}
        off = [k for k in SECURITY if have.get(k, {}).get("status") != "enabled"]
        if off:
            repo.fix("security: " + ", ".join(off), "", "PATCH", {"security_and_analysis": {k: {"status": "enabled"} for k in off}})
        if not (repo.call("/private-vulnerability-reporting", missing_ok=True) or {}).get("enabled"):
            repo.fix("private vulnerability reporting", "/private-vulnerability-reporting", "PUT", None)
    protect(repo, info["default_branch"], public)


def protect(repo, branch, public):
    path = f"/branches/{branch}/protection"
    now = repo.call(path, missing_ok=True)
    if now is None and not public:
        print("note: GitHub Free cannot protect a branch of a private repository; merge only when the checks pass")
        return
    now = now or {}
    checks = now.get("required_status_checks") or {}
    good = (checks.get("strict") and set(CHECKS) <= set(checks.get("contexts", []))
            and (now.get("enforce_admins") or {}).get("enabled") and (now.get("required_linear_history") or {}).get("enabled"))
    if not good:
        repo.fix(f"{branch} requires {' and '.join(CHECKS)} on an up-to-date branch, for administrators too", path, "PUT", {
            "required_status_checks": {"strict": True, "contexts": sorted(set(CHECKS) | set(checks.get("contexts", [])))},
            "enforce_admins": True, "required_pull_request_reviews": None, "restrictions": None, "required_linear_history": True,
            "allow_force_pushes": False, "allow_deletions": False})


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--apply", action="store_true")
    p.add_argument("--repo")
    a = p.parse_args()
    name = a.repo
    if not name:
        url = subprocess.run(["git", "-C", str(ROOT), "remote", "get-url", "origin"], capture_output=True, text=True).stdout
        found = re.search(r"[:/]([^/:]+/[^/]+?)(?:\.git)?\s*$", url)
        if not found:
            raise RuntimeError("the remote `origin` does not name a GitHub repository; use --repo")
        name = found.group(1)
        if a.apply:
            subprocess.run(["git", "-C", str(ROOT), "config", "core.hooksPath", ".githooks"], check=True)
    repo = Repo(name, a.apply)
    setup(repo)
    print(f"{name}: {repo.differences} {'fixed' if a.apply else 'differences'}")
    return 0 if a.apply or not repo.differences else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (RuntimeError, OSError, subprocess.CalledProcessError) as error:
        print(f"could not finish: {error}", file=sys.stderr)
        sys.exit(2)
