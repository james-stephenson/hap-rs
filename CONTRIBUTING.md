# Contributing

Every commit, branch and pull request follows [Conventional Commits 1.0.0](https://www.conventionalcommits.org),
with the rules of commitlint's `@commitlint/config-conventional`. The `conventional` check enforces them on every
pull request. To check them before pushing too, run `git config core.hooksPath .githooks` once per clone (the hooks
check the branch name and commit headers).

History from before this convention is left as it is.

## Commits

```
<type>(<scope>)!: <description>

<body: what and why, wrapped at 100 characters>

BREAKING CHANGE: <what breaks and how to adapt>
```

- **type** is one of `feat`, `fix`, `perf`, `refactor`, `docs`, `test`, `build`, `ci`, `chore`, `style`, `revert`.
- **scope** is optional, lowercase, and names the area: `codegen`, `server`, `transport`, `storage`, `deps`.
- **description** is imperative, starts lowercase (an acronym is fine), and has no trailing period.
- The header is at most 100 characters; body and footer lines too. A blank line separates header and body.
- A breaking change gets `!` before the colon and a `BREAKING CHANGE:` footer explaining it.

## Branches

`<type>/<kebab-case-description>` with the same types, e.g. `feat/hap-metadata-889`, `fix/pair-verify`; releases
use `release/vX.Y.Z`.

## Pull requests

The title decides the next version, by [Semantic Versioning](docs/releases.md#version): `feat` for a feature, and `!`
before the colon for a change that breaks something for a user of the crate, such as `feat(api)!: remove the old call`. The
`conventional` check fails when a commit says more than the title, and when the version is changed by hand. The job `semver` compares the
public interface with `main`, and fails when it changed more than the title says.

The title is a Conventional Commits header for the whole change. Pull requests are squash-merged, so the title
becomes the commit on `main` and the description its body. Fill in every section of the pull request template.

CI runs the same two commands on Linux. Before opening one:

```sh
cargo fmt --all -- --check
cargo test --workspace
```

Development and test builds carry no debug info, so backtraces have no line numbers. For a command that needs them,
set `CARGO_PROFILE_DEV_DEBUG=2`.

`scripts/build-release.sh` builds the library and examples for Raspberry Pi, x86-64 Linux and Apple silicon at
once. It needs `zig` and `cargo-zigbuild`.

## Generated code

`src/*/generated/`, `src/hap_type.rs` and `src/accessory/category.rs` come from
`cargo run -p hap-codegen`. Change the templates in `codegen/src/main.rs` rather than
the generated files.

## Issues

Issues follow [`docs/issues.md`](docs/issues.md). Check a draft before filing it and an issue before starting it:
`python3 .github/check_issues.py --help`.

This repository is a fork, and `gh` uses the upstream repository by default. Always pass `-R james-stephenson/hap-rs`
to `gh issue` and `gh pr`, or the text is posted upstream.

A pull request says `Closes #N`, or `Refs #N` when the issue stays open. The `conventional` check fails when that issue
does not meet the standard.

## Releases

Start the **Release** workflow under Actions on GitHub; it needs no git on your machine. The version, the tag, the changelog and the notes follow from the commits, as [`docs/releases.md`](docs/releases.md) says. Do not change the version or make a version tag by hand. Text for the notes goes under `## Unreleased` in `CHANGELOG.md`, in the pull request that
makes the change. A release has the source; it is not published to crates.io.

## Keeping docs/ in step

Plans, state and decisions live in [`docs/`](docs/README.md), and every pull request leaves them true as of its own
merge. The `conventional` check fails one that changes nothing under `docs/`, unless its description has a line
starting `Docs: no state change`. Nothing needed to continue the work is kept outside the repository.

## Syncing from upstream

The check covers every commit a pull request adds, so merging upstream commits that are not conventional fails it.
Bring upstream changes in as conventional commits (for example, `git cherry-pick` and reword).
