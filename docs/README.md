# Project documentation

Everything needed to pick up work on this repository is in the repository. Plans, state and decisions are kept here,
not in anyone's notes or local files.

| File | What it holds |
| --- | --- |
| [roadmap.md](roadmap.md) | Where the project stands, what to do next, and the planned and blocked work |
| [items/](items/) | One file for each unfinished item: the problem, how to reproduce and test it, and when it is done |
| [decisions.md](decisions.md) | Choices already made, why, and pitfalls not to rediscover |
| [../CONTRIBUTING.md](../CONTRIBUTING.md) | How a change is branched, checked, described and merged |

## Picking up

1. Read "Start here" in the roadmap.
2. Update `main`, then look at open pull requests and unmerged branches: `git fetch --prune && git branch -r --no-merged origin/main`.
3. Confirm the tree is healthy: `cargo fmt --all -- --check && cargo test --workspace`.

You need current stable Rust (`rustup update stable`). Importing Apple's HomeKit definitions also needs a Mac and
Python 3 (see [../codegen/gen/README.md](../codegen/gen/README.md)).

## GitHub issues

Each unfinished item has a roadmap row, a file in `items/` and a GitHub issue with the same ID. The repository holds
the content: the issue body is a copy of the item file, updated when the file changes. An issue opened from elsewhere
gets a row and an item file in the next pull request. If they disagree, the repository is right.

## Keeping it current

Every pull request leaves these files true as of its own merge: statuses, next actions, new decisions and new
pitfalls go in the same change as the code. The `conventional` check fails a pull request that changes nothing under
`docs/`, unless its description has a line starting `Docs: no state change`.
