#!/usr/bin/env python3
"""Check a pull request on your own machine, as GitHub does in the workflow `conventional`: NUMBER.

  check_pull_request.py 12                              check it
  check_pull_request.py 12 --merge                      and merge exactly what was checked, when all is well
  check_pull_request.py 12 --merge --tested "make test"  the same for a change to code, saying what was run

For a private repository, where the workflows do not start by themselves to save minutes (docs/releases.md). It works in a
temporary clone, and starts no tests. Needs `gh` and Python 3.11. commitlint is used when `npm` is there, and otherwise
the commit hook. This file belongs to base-template; change it there (docs/templates.md).
Exit code: 0 when all is well, 1 when a check failed, 2 when it could not run.
"""

import argparse
import base64
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TYPES = "build|chore|ci|docs|feat|fix|perf|refactor|revert|style|test"
BRANCH = re.compile(rf"(({TYPES})/[a-z0-9]+(-[a-z0-9]+)*|release/v\d+\.\d+\.\d+(-[a-z0-9.]+)?)")
STANDARDS = re.compile(r"(docs/|\.githooks/|\.github/|commitlint\.config\.mjs$|[^/]*\.md$)")


class CannotRun(Exception):
    pass


def changes_code(files):
    """Whether tests can tell something about these files."""
    return [f for f in files if not STANDARDS.match(f)]


def run(*args, cwd=None, env=None, data=None):
    return subprocess.run(args, cwd=cwd, env=env, input=data, capture_output=True, text=True)


def must(*args, **more):
    got = run(*args, **more)
    if got.returncode:
        raise CannotRun(f"{args[0]} {args[1]}: {got.stderr.strip()}")
    return got.stdout.strip()


def login(repo=None):
    """The repository that `origin` names, or the given one, and an environment with the login of its owner."""
    found = re.search(r"[:/]([^/:]+)/([^/]+?)(?:\.git)?$", f"/{repo}" if repo else must("git", "-C", str(ROOT), "remote", "get-url", "origin"))
    if not found:
        raise CannotRun("this is not a repository on GitHub; name one as OWNER/NAME")
    env = dict(os.environ)
    if not env.get("GH_TOKEN"):
        env["GH_TOKEN"] = must("gh", "auth", "token", "--user", found.group(1))
    return "/".join(found.groups()), env


def lint(root, base, title, env):
    """The commits and the title are conventional."""
    packages = ["@commitlint/cli@21", "@commitlint/config-conventional@21"]
    if shutil.which("npm") and not run("npm", "install", "--no-save", "--silent", "--no-audit", "--no-fund", *packages, cwd=root, env=env).returncode:
        tool = str(root / "node_modules" / ".bin" / "commitlint")
        found = [run(tool, "--from", base, "--to", "HEAD", cwd=root, env=env), run(tool, cwd=root, env=env, data=title + "\n")]
        return "".join(got.stdout + got.stderr for got in found if got.returncode)
    out = ""
    texts = [must("git", "-C", str(root), "log", "-1", "--format=%B", c) for c in must("git", "-C", str(root), "rev-list", "--no-merges", f"{base}..HEAD").split()]
    for text in [*texts, title]:
        file = root.parent / "message"
        file.write_text(text + "\n", encoding="utf-8")
        got = run(str(root / ".githooks" / "commit-msg"), str(file), env=env)
        out += got.stderr + got.stdout if got.returncode else ""
    return out


def check(number, merge, tested, repo=None):
    repo, env = login(repo)
    pull = json.loads(must("gh", "api", f"repos/{repo}/pulls/{number}", env=env))
    head, title, body, branch = pull["head"]["sha"], pull["title"], pull["body"] or "", pull["head"]["ref"]
    if pull["state"] != "open":
        raise CannotRun(f"#{number} is {pull['state']}")
    failed = []

    def result(name, problem):
        print(f"{'FAIL' if problem else 'ok  '} {name}")
        if problem:
            failed.append(name)
            print("     " + problem.strip().replace("\n", "\n     "))

    with tempfile.TemporaryDirectory(prefix="pull-") as folder:
        root = Path(folder) / "repo"
        secret = base64.b64encode(f"x-access-token:{env['GH_TOKEN']}".encode()).decode()
        must("git", "-c", f"http.extraheader=AUTHORIZATION: basic {secret}", "clone", "--quiet", f"https://github.com/{repo}.git", str(root))
        must("git", "-C", str(root), "checkout", "--quiet", "--detach", head)
        main = f"origin/{pull['base']['ref']}"
        base = must("git", "-C", str(root), "merge-base", main, "HEAD")
        files = must("git", "-C", str(root), "diff", "--name-only", base, "HEAD").splitlines()
        text = Path(folder) / "body"
        text.write_text(body, encoding="utf-8")
        with_body = {**env, "BODY": body, "BODY_FILE": str(text), "BASE": base, "HEAD": head}

        def script(name, *args):
            if (root / name).is_file():
                command = ["python3", name, *args] if name.endswith(".py") else [name]
                got = run(*command, cwd=root, env=with_body)
                result(name.removeprefix(".github/"), (got.stdout + got.stderr or "failed") if got.returncode else "")
                warning = re.search(r"::warning[^:]*::(.*)", got.stdout)
                if warning:
                    print("     " + warning.group(1).replace("%0A", "\n     ").replace("%25", "%"))
        result("commits and title", lint(root, base, title, env))
        result("branch name", "" if BRANCH.fullmatch(branch) else f"{branch} is not <type>/<kebab-case>")
        script(".github/release.py", "check", "--base", base, "--branch", branch, "--title", title, "--body-file", str(text))
        script(".github/check_pr_body.py")
        script(".github/template.py", "check")
        script("scripts/check-pull-request.sh")
        if (root / "openapi.json").is_file() and not shutil.which("oasdiff"):
            result("API contract", "oasdiff is not installed: brew install oasdiff")
        else:
            script(".github/check_api.py", "--base", base, "--title", title, "--body-file", str(text))
        script(".github/check_issues.py", "--pull-request")

    code = changes_code(files)
    if code:
        print(f"note: {len(code)} files need tests, such as {code[0]}. This command starts none")
        if merge and not tested:
            failed.append("tests")
            print('FAIL tests: say what was run on this commit with --tested "..."')
    if failed:
        print(f"#{number}: not ready: {', '.join(failed)}")
        return False
    print(f"#{number}: all is well at {head[:7]}")
    if merge:
        note = "Checked with `.github/check_pull_request.py`" + (f", and tested with: {tested}" if tested else "") + f", at {head[:7]}."
        must("gh", "pr", "comment", str(number), "-R", repo, "--body", note, env=env)
        must("gh", "pr", "merge", str(number), "-R", repo, "--squash", "--match-head-commit", head, env=env)
        print(f"#{number}: merged")
    return True


def self_test():
    cases = [
        ("documents need no tests", changes_code(["docs/a.md", "README.md", ".github/workflows/ci.yml", ".githooks/pre-push"]), []),
        ("code does", changes_code(["docs/a.md", "src/main.rs", "crates/a/README.md"]), ["src/main.rs", "crates/a/README.md"]),
        ("a good branch", bool(BRANCH.fullmatch("feat/add-a-thing")), True),
        ("a release", bool(BRANCH.fullmatch("release/v1.2.3-rc.1")), True),
        ("a bad branch", bool(BRANCH.fullmatch("Feature/x")), False),
    ]
    failed = [(n, got) for n, got, want in cases if got != want]
    for name, got in failed:
        print(f"FAIL {name}: {got}")
    print(f"{len(cases) - len(failed)} of {len(cases)} passed")
    return not failed


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("number", nargs="?", type=int)
    p.add_argument("--merge", action="store_true")
    p.add_argument("--tested", default="")
    p.add_argument("--self-test", action="store_true")
    a = p.parse_args()
    if a.self_test:
        return 0 if self_test() else 1
    if not a.number:
        p.print_help()
        return 2
    return 0 if check(a.number, a.merge, a.tested.strip()) else 1


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (CannotRun, OSError) as error:
        print(f"could not run: {error}", file=sys.stderr)
        sys.exit(2)
