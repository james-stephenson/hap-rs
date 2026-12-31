# Contributing

## This repository

Two parts of this file come from templates. Where they say something else than this part, this part is right.

- **This is a fork, and `gh` uses the upstream repository by default.** Always pass `-R james-stephenson/hap-rs` to `gh issue` and `gh pr`, or the text is posted upstream.
- **Rust is current stable, not pinned,** and `Cargo.lock` is committed. So before a pull request run `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` and `cargo test --workspace`.
- **The public interface decides the version.** The job `semver` compares it with `main`, and fails when it changed more than the title says. Mark a change that breaks a user of the crate with `!`, and say in a footer `BREAKING CHANGE:` how to adapt.
- A release has the source; it is not published to crates.io.
- History from before Conventional Commits is left as it is.

### Keeping docs/ in step

Plans, state and decisions live in [`docs/`](docs/README.md), and every pull request leaves them true as of its own merge. The `conventional` check fails one that changes nothing under `docs/`, unless its description has a line starting `Docs: no state change`. The rule is in `scripts/check-pull-request.sh`.

### Building

- Development and test builds carry no debug info, so backtraces have no line numbers. For a command that needs them, set `CARGO_PROFILE_DEV_DEBUG=2`.
- `scripts/build-release.sh` builds the library and examples for Raspberry Pi, x86-64 Linux and Apple silicon at once. It needs `zig` and `cargo-zigbuild`.
- `src/*/generated/`, `src/hap_type.rs` and `src/accessory/category.rs` come from `cargo run -p hap-codegen`. Change the templates in `codegen/src/main.rs` and not the generated files.

### Changes from upstream

The check covers every commit that a pull request adds, so merging upstream commits that are not conventional fails it. Bring them in as conventional commits, for example with `git cherry-pick` and another message.

<!-- begin base-template: change it there -->
## Issues

The work is tracked in GitHub issues, written as [`docs/issues.md`](docs/issues.md) says. The pinned status issue holds the order, and the [status](docs/issues.md#issue-status) of each issue says whether someone works on it: whoever starts sets `In progress`. Check a draft before filing it and an issue before starting it with `github action=check` (`fields: {op: "issues", ...}`) or `homebase-cli check issues` (CI and fallback: `python3 .github/check_issues.py --help`).

## Commits, branches and pull requests

- Every commit and pull request title is a [Conventional Commit](https://www.conventionalcommits.org): `type(scope): description`.
- The title decides the next version, by [Semantic Versioning](docs/releases.md#version): `feat` for a feature, and `!` before the colon for a change that breaks something for a user, such as `feat(api)!: remove the old call`. The check fails when a commit says more than the title.
- Work happens on a branch named `type/kebab-case`, never on `main`. Pull requests are squash merged.
- A pull request fills in Summary, Why, Changes, Testing, and Risk and rollback. It says `Closes #N`, or `Refs #N` when the issue stays open.
- Run `git config core.hooksPath .githooks` once per clone, so that this is checked before a push. `.github/setup_repo.py --apply` does it too.
- **It is merged when its checks pass.** Where GitHub does not start them, which `python3 .github/run_on.py` tells, merge with `github action=check` (`fields: {op: "pull_request", pr: NUMBER, merge: true}`, `confirm=true`) or `homebase-cli check pull-request NUMBER --merge` (CI and fallback: `python3 .github/check_pull_request.py NUMBER --merge`), which runs the same checks and merges what it checked. A change to code is tested first, and `--tested "..."` (or `fields.tested`) says with what. A change to documentation or checks alone needs no tests.

## Releases

`python3 .github/make_release.py`, with `--preview` first. It builds on your own machine or on GitHub, as the [switch](docs/releases.md#the-switch-here-or-on-github) of the repository says. The version, the tag, the changelog and the notes follow from the commits, as [`docs/releases.md`](docs/releases.md) says. Do not change the version or make a version tag by hand. Text for the notes goes under `## Unreleased` in `CHANGELOG.md`, in the pull request that makes the change.

## Files of a template

`.github/template.lock.json` lists the files that belong to a template. Change them there, not here: [`docs/templates.md`](docs/templates.md).
<!-- end base-template -->

<!-- begin rust-template: change it there -->
## Before a merge

The checks `check` and `conventional` pass. To run the same as `check` first:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

A pull request that changes only documentation, `.github/`, `.githooks/` or `commitlint.config.mjs` needs none of these, and CI skips them.

`cargo deny check` runs in CI when `Cargo.toml`, `Cargo.lock` or `deny.toml` changed, so run it then before a merge too. Install the version that CI uses with `cargo install --locked cargo-deny@0.22.3`. `cargo audit` (`cargo install --locked cargo-audit`) is optional, for a look at advisories between changes.

`~/.cargo/bin` has to come before Homebrew in `PATH`. Otherwise a Homebrew `cargo` or `rustc` is used, which ignores `rust-toolchain.toml`.

## Rust code

- **`cargo fmt` decides the format,** without settings of our own. It follows the [Rust style guide](https://doc.rust-lang.org/stable/style-guide/): 4 spaces, lines of 100 characters, block indent and trailing commas. What the tool leaves open is written as the guide says.
- **Files are where Cargo looks for them** ([package layout](https://doc.rust-lang.org/cargo/guide/project-layout.html)): `src/lib.rs` and `src/main.rs`, more programs in `src/bin/`, and `tests/`, `examples/` and `benches/` next to `src/`. Then `Cargo.toml` needs no paths. A program, test or example of several files is a folder with a `main.rs`.
- **Names:** programs, tests, examples and benchmarks are `kebab-case`, and modules `snake_case`. A name that someone uses already is not changed for this.
- **In a workspace** each package is a folder in `crates/`, and versions and lints are set once, in the `Cargo.toml` at the top.
- **`Cargo.toml` follows the guide too:** `[package]` first with `name` and `version` at its top and `description` at its end; the other sections sorted by name; an empty line between sections and none inside.
- A library explains its public items, and its errors are types. `unwrap` is for tests, and a panic is for a fault in the program and not for bad input.
- `unsafe` is forbidden. A repository that cannot do without it allows it in one module, with the reason beside it.

- **Modules:** related modules share a folder once there are more than a few of them; the top of `src/` is for entry points and shared core. Split a file that mixes responsibilities, or grows beyond 500 to 800 lines.
- **Functions** do one thing and stay under 100 lines. A pattern that repeats, such as reading a JSON field, shortening output or running a command and checking it, becomes a shared helper.
- **Constants:** a shared timeout, retry count, size limit or repeated flag has a name, in one module, or is a setting when a user may change it.
- **Regular expressions and locks:** a fixed `Regex` is a `LazyLock<Regex>`, not compiled in the function that uses it. A failed `Option` or `Mutex::lock()` is handled with an error that says what failed, or with a helper that survives a poisoned lock.
- The limits are in `clippy.toml`, and the lints in `Cargo.toml`. Both are copied once: a repository that exists already takes them over itself, and may mark what it has not fixed yet with `#[expect(clippy::...)]`.

## Cleanup

While you read or change Rust code, look for what the rules above describe: mixed or flat modules, long files and functions, unnamed limits, `unwrap`, `expect`, `panic!` and repeated `Regex::new` outside tests, and duplicated code. Such a finding is a candidate, not part of your change: report the file, the line and what you would do, and file it as an issue when the owner approves or asked you to. A real fault is filed as `AGENTS.md` says.

## Dependencies

- Versions go in `[workspace.dependencies]`. `Cargo.lock` is committed.
- `cargo deny check` refuses advisories, unknown sources and licenses that are not listed in `deny.toml`. An exception there says why, and names the issue that removes it.
<!-- end rust-template -->
