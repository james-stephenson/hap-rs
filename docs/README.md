# Project documentation

Everything needed to pick up work on this repository is in the repository. Plans, state and decisions are kept here,
not in anyone's notes or local files.

| File | What it holds |
| --- | --- |
| [roadmap.md](roadmap.md) | Where the project stands, what to do next, and the planned and blocked work |
| [issues.md](issues.md) | How issues are written, labeled, checked and closed |
| [releases.md](releases.md) | How a release is made: version, tag, files and notes |
| [templates.md](templates.md) | Which files belong to a template, and how a change reaches every repository |
| [upstream.md](upstream.md) | What was decided about each open upstream issue and pull request |
| [decisions.md](decisions.md) | Choices already made, why, and pitfalls not to rediscover |
| [../CONTRIBUTING.md](../CONTRIBUTING.md) | How a change is branched, checked, described and merged |

## Picking up

1. Read "Start here" in the roadmap.
2. Update `main`, then look at open pull requests and unmerged branches: `git fetch --prune && git branch -r --no-merged origin/main`.
3. Confirm the tree is healthy: `cargo fmt --all -- --check && cargo test --workspace`.

You need current stable Rust (`rustup update stable`). Importing Apple's HomeKit definitions also needs a Mac and
Python 3 (see [../codegen/gen/README.md](../codegen/gen/README.md)).

## GitHub issues

The issues hold the work: what is open, blocked or done, how to reproduce it, and when it is finished. They are
written as [issues.md](issues.md) says, which also covers security faults, since this repository is public. If the
roadmap and an issue disagree about what is open or done, the issue is right.

## Keeping it current

Every pull request leaves these files true as of its own merge: statuses, next actions, new decisions and new
pitfalls go in the same change as the code. The `conventional` check fails a pull request that changes nothing under
`docs/`, unless its description has a line starting `Docs: no state change`.
