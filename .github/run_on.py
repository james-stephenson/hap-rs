#!/usr/bin/env python3
"""The switch of this repository: do releases and checks run on GitHub, or on your own machine?

  run_on.py                          say which
  run_on.py local                    on this machine: turns GitHub Actions off
  run_on.py github                   releases on GitHub: turns Actions on; pull requests still start nothing when private
  run_on.py github --pull-requests   and the checks of pull requests too

`make_release.py` and `check_pull_request.py` are the same commands either way. --repo OWNER/NAME names another repository.
The setting is on GitHub, so it counts for everyone at once. This file belongs to base-template; change it there.
Exit code: 0 when it worked, 2 when it could not run.
"""

import argparse
import json
import sys

from check_pull_request import CannotRun, login, must, run


def read(repo, env):
    """(actions on, pull requests start checks, private)"""
    on = json.loads(must("gh", "api", f"repos/{repo}/actions/permissions", env=env))["enabled"]
    got = run("gh", "api", f"repos/{repo}/actions/variables/AUTOMATIC_CHECKS", env=env)
    automatic = not (got.returncode == 0 and json.loads(got.stdout)["value"] == "false")
    return on, on and automatic, json.loads(must("gh", "api", f"repos/{repo}", env=env))["private"]


def switch(repo, env, on, automatic):
    """Set the variable first, so that nothing starts in between when Actions is turned on."""
    name = f"repos/{repo}/actions/variables"
    there = run("gh", "api", f"{name}/AUTOMATIC_CHECKS", env=env).returncode == 0
    if automatic and there:
        must("gh", "api", "-X", "DELETE", f"{name}/AUTOMATIC_CHECKS", env=env)
    elif not automatic:
        args = ("PATCH", f"{name}/AUTOMATIC_CHECKS") if there else ("POST", name)
        must("gh", "api", "-X", *args, "-f", "name=AUTOMATIC_CHECKS", "-f", "value=false", env=env)
    must("gh", "api", "-X", "PUT", f"repos/{repo}/actions/permissions", "-F", f"enabled={str(on).lower()}",
         *(["-f", "allowed_actions=all"] if on else []), env=env)


def describe(repo, on, automatic, private):
    where = "on GitHub" if on else "on this machine"
    pulls = "on GitHub, by themselves" if automatic else "on this machine, with check_pull_request.py"
    minutes = "\n  minutes:       each release uses some of the month" if on and private else ""
    return f"{repo}\n  releases:      {where}, with make_release.py\n  pull requests: {pulls}{minutes}"


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("where", nargs="?", choices=("local", "github"))
    p.add_argument("--pull-requests", action="store_true")
    p.add_argument("--repo")
    a = p.parse_args()
    repo, env = login(a.repo)
    _, _, private = read(repo, env)
    if a.where:
        on = a.where == "github"
        switch(repo, env, on, on and (a.pull_requests or not private))
        if not on and not private:
            print("note: this repository is public, so Actions costs nothing here")
    print(describe(repo, *read(repo, env)))
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (CannotRun, OSError) as error:
        print(f"could not run: {error}", file=sys.stderr)
        sys.exit(2)
