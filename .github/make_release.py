#!/usr/bin/env python3
"""Make a release, here or on GitHub, as the switch of the repository says (run_on.py). The result is the same.

  make_release.py --preview          the version and the notes; builds, merges and publishes nothing
  make_release.py --preview --build  also run the checks and build everything, and start the image; publishes nothing
  make_release.py                    make it; the version is decided from the commits
  make_release.py --version 1.2.3    with this version
  make_release.py --no-image         here only: without the container image

Here, everything happens in a temporary clone of `main` on GitHub, so your checkout does not matter and is not touched:
the checks, a program for each line of scripts/release-targets.txt, the files, a checked pull request, the tag and the
release. Until the merge, a failure changes nothing. docs/releases.md is the standard. This file belongs to base-template;
change it there. Exit code: 0 when it worked, 1 when a check or a build failed, 2 when it could not run.
"""

import argparse
import base64
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

import check_pull_request
import oci
from check_pull_request import CannotRun, login, must, run
from run_on import read


class Failed(Exception):
    pass


def step(text):
    print(f"==> {text}", flush=True)


def do(*args, cwd, env):
    """Run a command and show what it says. A failure ends the release."""
    if subprocess.run(args, cwd=cwd, env=env).returncode:
        raise Failed(f"{' '.join(map(str, args))} failed")


def checks(files):
    """What has to pass before a release, for the kind of repository that has these files."""
    if "scripts/release-check.sh" in files:
        return [["scripts/release-check.sh"]]
    if "python.mk" in files:
        return [["make", "check"], ["make", "test"]]
    if "Cargo.toml" in files:
        return [["cargo", "fmt", "--all", "--", "--check"],
                ["cargo", "clippy", "--workspace", "--all-targets", "--locked", "--", "-D", "warnings"],
                ["cargo", "test", "--workspace", "--locked"]]
    return [["python3", f, "--self-test"] for f in files if f in (
        ".github/check_api.py", ".github/check_issues.py", ".github/check_pull_request.py", ".github/release.py", ".github/template.py")]


def on_github(repo, env, version, preview):
    args = ["-f", f"version={version}"] + (["-f", "preview=true"] if preview else [])
    before = json.loads(must("gh", "run", "list", "-R", repo, "--workflow", "release.yml", "--limit", "1", "--json", "databaseId", env=env))
    must("gh", "workflow", "run", "release.yml", "-R", repo, *args, env=env)
    for _ in range(20):
        time.sleep(3)
        now = json.loads(must("gh", "run", "list", "-R", repo, "--workflow", "release.yml", "--limit", "1", "--json", "databaseId,url", env=env))
        if now and now[0]["databaseId"] != (before[0]["databaseId"] if before else None):
            break
    else:
        raise CannotRun("the workflow did not start")
    step(f"on GitHub: {now[0]['url']}")
    if run("gh", "run", "watch", str(now[0]["databaseId"]), "-R", repo, "--exit-status", "--interval", "10", env=env).returncode:
        raise Failed("the workflow failed; the page says where. Without minutes no job starts: run_on.py local")


def can_make_image(repo, env, publish):
    """Say what is missing for a container image, before anything is built."""
    try:
        if publish and not oci.may_push(env["GH_TOKEN"]):
            user = repo.split("/")[0]
            raise CannotRun(f"the login of {user} may not publish an image. The owner allows it once, in a terminal, and approves it in the browser as {user}:\n"
                            f"  gh auth switch -h github.com -u {user}\n  gh auth refresh -h github.com -s write:packages\n"
                            "refresh changes the active account, so switch back afterwards when another one was active")
        if oci.MAC and oci.state() is None:
            raise CannotRun("there is no virtual machine for images yet: python3 .github/oci.py setup")
    except oci.CannotRun as error:
        raise CannotRun(str(error)) from error


def image(repo, version, root, folder, env):
    """Build the container image, start it once, and return its name, its digest and the file that has it."""
    name, context, file = f"ghcr.io/{repo.lower()}:{version}", folder / "context", folder / "image.tar"
    context.mkdir()
    platforms = "linux/amd64"
    if (root / "scripts/release-image.sh").is_file():
        platforms = must("scripts/release-image.sh", version, str(context), cwd=root, env=env)
    else:
        must("sh", "-c", 'git archive HEAD | tar -x -C "$1"', "sh", str(context), cwd=root)
    text = json.loads(must("gh", "repo", "view", repo, "--json", "description", env=env))["description"] or ""
    about = [f"title={repo.split('/')[1]}", f"version={version}", f"source=https://github.com/{repo}", f"description={text}"]
    try:
        found = oci.build(context, file, name, platforms, root / "Containerfile", about)
        if (root / "scripts/check-image.sh").is_file():
            oci.load(file)
            do("scripts/check-image.sh", name, version, cwd=root, env={**env, "OCI_RUN": f"{sys.executable} {root}/.github/oci.py run"})
    except oci.CannotRun as error:
        raise Failed(str(error)) from error
    print(f"{name}@{found} for {platforms}")
    return name, found, file


BODY = """## Summary

- Release {version}: the version and its section in the changelog.

Issue: none, a release.
Docs: no state change

## Why

- Someone started `.github/make_release.py`.

## Changes

- `chore(release): {version}`

## Files

{files}

## Testing

- On this commit, before it was pushed: {tested}. The files of the release were built before the merge.

## Risk and rollback

- A published release is never changed. A mistake is corrected by the next version.
"""


def here(repo, env, wanted, preview, build, with_image):
    env = {**env, "GH_REPO": repo, "PYTHONDONTWRITEBYTECODE": "1"}
    secret = base64.b64encode(f"x-access-token:{env['GH_TOKEN']}".encode()).decode()
    login_once = ["-c", f"http.extraheader=AUTHORIZATION: basic {secret}"]  # for one command; never stored in the clone
    with tempfile.TemporaryDirectory(prefix="release-") as temporary:
        folder = Path(temporary)
        root, dist = folder / repo.split("/")[1], folder / repo.split("/")[1] / "dist"
        must("git", *login_once, "clone", "--quiet", f"https://github.com/{repo}.git", str(root))
        script = [sys.executable, ".github/release.py"]
        plan = dict(x.split("=", 1) for x in must(*script, "plan", "--version", wanted, cwd=root, env=env).splitlines())
        version, tag = plan["version"], plan["tag"]
        targets = json.loads(must(*script, "targets", cwd=root, env=env))
        files = must("git", "ls-files", cwd=root).splitlines()
        has_image = "Containerfile" in files
        old = must(sys.executable, "-c", "import sys; sys.path.insert(0, '.github'); import release; print(release.current_version())", cwd=root, env=env)
        must(*script, "apply", version, cwd=root, env=env)
        if "scripts/release-version.sh" in files and old != version and (build or not preview):
            do("scripts/release-version.sh", old, version, cwd=root, env=env)
        if preview and not build:
            print(must(*script, "notes", version, cwd=root, env=env))
            step(f"would release {repo} {version}, with programs for: {', '.join(targets) or 'none'}" + ("; and a container image" if has_image else ""))
            return
        if has_image and with_image:
            can_make_image(repo, env, publish=not preview)
        if not preview and json.loads(must("gh", "release", "list", "-R", repo, "--json", "tagName,isDraft", "--jq", f'[.[] | select(.tagName == "{tag}" and .isDraft)]', env=env)):
            must("gh", "release", "delete", tag, "-R", repo, "--yes", env=env)  # a draft that a failed run left
        must("git", "add", "-A", cwd=root)
        if must("git", "status", "--porcelain", cwd=root):
            must("git", "commit", "--quiet", "--no-verify", "-m", f"chore(release): {version}", cwd=root)

        step(f"{repo} {version}: checks")
        commands = checks(files)
        for command in commands:
            do(*command, cwd=root, env=env)
        shutil.rmtree(dist, ignore_errors=True)
        dist.mkdir()
        for target in targets:
            step(f"program for {target}")
            do("scripts/release-target.sh", version, target, cwd=root, env=env)
        if "scripts/release-files.sh" in files:
            # Such a script may empty dist/, as it runs before the programs come there on GitHub.
            kept = folder / "programs"
            dist.rename(kept)
            step("files")
            do("scripts/release-files.sh", version, cwd=root, env=env)
            dist.mkdir(exist_ok=True)
            for file in kept.iterdir():
                file.rename(dist / file.name)
        must(*script, "verify", version, "dist", cwd=root, env=env)
        name = f"{root.name}-{version}"
        if (root / "openapi.json").is_file():
            shutil.copy(root / "openapi.json", dist / f"{name}.openapi.json")
        must("git", "archive", "--format=tar.gz", f"--prefix={name}/", "-o", f"dist/{name}-source.tar.gz", "HEAD", cwd=root)
        built = sorted(x for x in dist.iterdir() if x.is_file() and not x.name.startswith("."))
        (dist / "SHA256SUMS").write_text("".join(f"{hashlib.sha256(x.read_bytes()).hexdigest()}  {x.name}\n" for x in built), encoding="utf-8")
        picture = None
        if has_image and with_image:
            step("container image")
            picture = image(repo, version, root, folder, env)
        notes = folder / "notes.md"
        notes.write_text(must(*script, "notes", version, "--files", "dist", *(["--image", picture[0], "--digest", picture[1]] if picture else []), cwd=root, env=env) + "\n", encoding="utf-8")

        if preview:
            print(notes.read_text(encoding="utf-8"))
            step(f"{repo} {version} can be released. Nothing was published")
            return

        merged = must("git", "rev-parse", "HEAD", cwd=root)
        if plan["commit"] == "true":
            step("pull request with the version")
            branch, tested = f"release/{tag}", ", ".join(f"`{' '.join(c)}`" for c in commands)
            must("git", *login_once, "push", "--quiet", "--force", "origin", f"HEAD:refs/heads/{branch}", cwd=root)
            stat = "\n".join("    " + x for x in must("git", "diff", "--stat", "origin/main", "HEAD", cwd=root).splitlines())
            found = json.loads(must("gh", "pr", "list", "-R", repo, "--head", branch, "--state", "open", "--json", "number", env=env))
            number = found[0]["number"] if found else int(must(
                "gh", "pr", "create", "-R", repo, "--base", "main", "--head", branch, "--title", f"chore(release): {version}",
                "--body", BODY.format(version=version, files=stat, tested=tested), env=env).rsplit("/", 1)[1])
            if not check_pull_request.check(number, True, tested, repo):
                raise Failed("the pull request did not pass, so nothing was merged")
            tree = must("git", "rev-parse", "HEAD^{tree}", cwd=root)
            merged = json.loads(must("gh", "pr", "view", str(number), "-R", repo, "--json", "mergeCommit", env=env))["mergeCommit"]["oid"]
            must("git", *login_once, "fetch", "--quiet", "origin", "main", cwd=root)
            if must("git", "rev-parse", f"{merged}^{{tree}}", cwd=root) != tree:
                raise Failed("main moved during the release. The version is merged and not published; start it again")
            run("gh", "api", "-X", "DELETE", f"repos/{repo}/git/refs/heads/{branch}", env=env)
        if picture:
            step(f"publish {picture[0]}")
            try:
                oci.push(picture[2], picture[0], repo.split("/")[0], env["GH_TOKEN"])
            except oci.CannotRun as error:
                raise Failed(str(error)) from error
        step(f"publish {tag}")
        # Everything is in the draft before the tag exists, so a failure up to here can simply be repeated.
        must("gh", "release", "create", tag, "-R", repo, "--draft", "--target", merged, "--title", f"{root.name} {version}", "--notes-file", str(notes),
             *(["--prerelease"] if plan["prerelease"] == "true" else []), *(str(x) for x in sorted(dist.iterdir()) if x.is_file()), env=env)
        made = json.loads(must("gh", "api", f"repos/{repo}/git/tags", "-f", f"tag={tag}", "-f", f"message={root.name} {version}", "-f", f"object={merged}", "-f", "type=commit", env=env))
        must("gh", "api", f"repos/{repo}/git/refs", "-f", f"ref=refs/tags/{tag}", "-f", f"sha={made['sha']}", env=env)
        must("gh", "release", "edit", tag, "-R", repo, "--draft=false", env=env)
        step(f"published https://github.com/{repo}/releases/tag/{tag}")


def self_test():
    cases = [
        ("a Rust repository", [c[1] for c in checks(["Cargo.toml", "src/main.rs"])], ["fmt", "clippy", "test"]),
        ("a Python repository", checks(["python.mk", "pyproject.toml"]), [["make", "check"], ["make", "test"]]),
        ("its own checks come first", checks(["Cargo.toml", "scripts/release-check.sh"]), [["scripts/release-check.sh"]]),
        ("scripts only", checks([".github/release.py", "README.md"]), [["python3", ".github/release.py", "--self-test"]]),
        ("the pull request is complete", all(f"## {x}\n" in BODY for x in ("Summary", "Why", "Changes", "Files", "Testing", "Risk and rollback")), True),
    ]
    failed = [(n, got) for n, got, want in cases if got != want]
    for name, got in failed:
        print(f"FAIL {name}: {got}")
    print(f"{len(cases) - len(failed)} of {len(cases)} passed")
    return not failed


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--version", default="")
    p.add_argument("--preview", action="store_true")
    p.add_argument("--build", action="store_true")
    p.add_argument("--no-image", action="store_true")
    p.add_argument("--self-test", action="store_true")
    a = p.parse_args()
    if a.self_test:
        return 0 if self_test() else 1
    if a.build and not a.preview:
        p.error("--build belongs to --preview; a release builds everything anyway")
    repo, env = login()
    if read(repo, env)[0]:
        on_github(repo, env, a.version.strip(), a.preview)
    else:
        running = oci.MAC and shutil.which("limactl") and oci.state() == "Running"
        try:
            here(repo, env, a.version.strip(), a.preview, a.build, not a.no_image)
        finally:
            if oci.MAC and shutil.which("limactl") and not running:
                oci.stop()  # only when this release started it
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Failed as error:
        print(f"no release: {error}", file=sys.stderr)
        sys.exit(1)
    except (CannotRun, OSError) as error:
        print(f"could not run: {error}", file=sys.stderr)
        sys.exit(2)
