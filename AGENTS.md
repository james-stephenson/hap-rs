# For coding agents

Read "This repository" in [CONTRIBUTING.md](CONTRIBUTING.md) first: this is a public fork, and `gh` posts to the upstream repository unless `-R james-stephenson/hap-rs` is given. A security fault goes in a private advisory, never in an issue or a pull request.

<!-- begin base-template: change it there -->
1. Read the pinned status issue for what is next, then that issue. Use `github action=check` with `fields: {op: "issues", plan: true}` (or `homebase-cli check issues --plan`; fallback: `python3 .github/check_issues.py --plan`) to print it with titles, and `fields: {op: "issues", add: N, before: M}` with `confirm=true` (fallback: `python3 .github/check_issues.py --add N --before M`) to add an issue. Do not type a line of the plan yourself: it has only the number. Do not start one with `needs-detail` or `blocked`, or one that is `In progress`.
2. **Keep the status of the issue true.** Set `In progress` before the first change, and `Todo` when you stop: `gh api -X PATCH repos/OWNER/NAME/issues/N -f status="In progress"`. GitHub sets the rest from `Closes #N`. [docs/issues.md](docs/issues.md#issue-status) has the details.
3. In a private repository, merge with `github action=check` using `fields: {op: "pull_request", pr: NUMBER, merge: true}` and `confirm=true` (or `homebase-cli check pull-request NUMBER --merge`; fallback: `python3 .github/check_pull_request.py NUMBER --merge`) and never without it. Do not wait for checks on GitHub there: none start.
4. Follow [CONTRIBUTING.md](CONTRIBUTING.md) and [docs/issues.md](docs/issues.md).
5. Work in your own clone or worktree when another session uses this one.
6. File a fault that you find along the way as its own issue. File a question for the owner as a `decision`. Cleanup that is not a fault, such as an oversized file or a repeated helper, is only a candidate: tell the owner where it is (file and line) and what you would change, and file it when they approve or asked you to. Do not put an unrelated refactor into a feature or bug pull request.
7. A file that belongs to a template is changed in the template, not here; [docs/templates.md](docs/templates.md) says how.
8. Never change the version or make a version tag; a release does both, with `python3 .github/make_release.py`, when the owner asks for one. Never change the switch in `run_on.py` without the owner. Mark a breaking change with `!` in the title of the pull request; [docs/releases.md](docs/releases.md#version) says what counts as one.
9. Edit the status issue in place after reading it again. Never write back a saved copy.
<!-- end base-template -->
