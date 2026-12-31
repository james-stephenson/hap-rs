# Release standard

**Status:** adopted by the owner on 2026-12-24. This file belongs to base-template; change it there ([templates.md](templates.md)).

## Make a release

```sh
python3 .github/make_release.py --preview           # the version and the notes; changes nothing
python3 .github/make_release.py --preview --build   # and builds everything, and publishes nothing
python3 .github/make_release.py
```

This is the same command whether the release is built on GitHub or on your own machine; the switch below decides. **Version** is decided from the commits, or given with `--version 1.2.3`. On GitHub it can also be started under **Actions**, **Release**, **Run workflow**, where a preview builds the files as well.

Either way: the version and the changelog are written, the checks run, the files are built, a pull request with the version is checked and merged, the commit on `main` gets the tag, and the release is published last. A failure before the merge leaves `main` as it was. After a failure, correct the cause and start it again.

## The switch: here or on GitHub

```sh
python3 .github/run_on.py                          # which is it now?
python3 .github/run_on.py local                    # on your own machine
python3 .github/run_on.py github                   # releases on GitHub
python3 .github/run_on.py github --pull-requests   # and the checks of pull requests
```

- **The owner decides about it,** because GitHub counts minutes in a private repository. A public one has them for free.
- `local` turns Actions off, so nothing can use minutes by accident. The setting is on GitHub and counts for everyone at once.
- With `github`, a private repository uses minutes only when someone starts a release. Pull requests are still checked locally with `github action=check` (`fields: {op: "pull_request", pr: NUMBER, merge: true}`, `confirm=true`) or `homebase-cli check pull-request NUMBER --merge` (CI and fallback: `python3 .github/check_pull_request.py NUMBER --merge`), unless `--pull-requests` was given.
- On your own machine, everything is built in a temporary clone of `main`. It needs what the project needs to build. For programs for Linux that is `zig` and `cargo-zigbuild`.
- `scripts/release-check.sh`, when there is one, replaces the checks that run before a release on your own machine: format, Clippy and tests in Rust, `make check` and `make test` in Python.

## Version

[Semantic Versioning](https://semver.org), decided from the [Conventional Commits](https://www.conventionalcommits.org) since the last release:

| Commits | From 1.0 | Below 1.0 |
| --- | --- | --- |
| A breaking change (`feat!:` or `BREAKING CHANGE:`) | major | minor |
| `feat` | minor | minor |
| Anything else | patch | patch |

A breaking change is one after which someone who uses this has to change something: a removed or renamed command, tool, parameter, setting or public item, a different default or output that a program reads, a call or field of an HTTP API, or a higher minimum version of something it needs. When in doubt, it is breaking.

- The version is in one place in the code: `Cargo.toml`, `__version__` of a Python package, or a file `VERSION` in a repository that has neither. Anything else that shows it is written by `scripts/release-version.sh`.
- A pre-release has a suffix with a number, such as `1.0.0-rc.1`. The next one counts up. To leave the pre-releases, type the version.
- `1.0.0` says that others can rely on the interface. It is typed by the owner and never decided from commits.

This is enforced:

| Rule | Where |
| --- | --- |
| Only a release changes the version in the code | `conventional`, on every pull request |
| The title of a pull request does not promise less than its commits: `!` for a breaking change, `feat` for a feature. Only the title reaches `main`, and it decides the next version | `conventional`, on every pull request |
| A typed version is valid, is new, comes after the last one, and is not too low for the changes since | The release |
| The branch, the code, the tag and the release have the same version | The release |

## Tags

- The name is `v` and the version: `v1.2.3`, `v1.2.3-rc.1`. There are no other version tags, and none that move, such as `latest` or `v1`.
- A tag is annotated, and points at the commit on `main` whose code has that version.
- Only a release makes a version tag, here or on GitHub. The push hook refuses one that was made by hand.
- A tag is never moved, deleted or used twice. A mistake is corrected by the next version.
- Every version tag has a release, and every release has a tag.

## Files

**Everyone who can use the project can install it from a release, without building it.** So a release has something ready to install for every kind of computer that the project supports, and says how. The source alone is not enough for a program.

| A project that is | Has in every release |
| --- | --- |
| A program for certain computers | An archive for each of them, with an installer when it needs more than one file in place |
| A program that runs anywhere, such as a script or a Python package | One file that runs or installs as it is |
| A library | The package that the tool of its language installs |
| A service | A container image as well, when that suits it |

| File | In |
| --- | --- |
| `NAME-VERSION-source.tar.gz` | Every release |
| `SHA256SUMS`, with every other file | Every release |
| `NAME-VERSION-TARGET.tar.gz`, one for each kind of computer, with the target as Rust names it | A release with programs |
| `NAME-VERSION.openapi.json` | A release of an HTTP API ([openapi.md](openapi.md)) |
| `NAME-VERSION.EXTENSION`, such as `agw-mcp-1.2.3.pyz` | A release with files that run on every computer |

- **Programs** are built side by side, one job for each line of `scripts/release-targets.txt`. It lists every kind of computer that is supported. A repository with programs that lists none is not released, unless it says `none # the reason`. The release stops when an archive is missing. `scripts/release-target.sh VERSION TARGET` builds one of them and leaves the archive in `dist/`. A template for a language can bring that script.
- **Anything else** is built by `scripts/release-files.sh VERSION`, also in `dist/`.
- A repository with neither has the source only.

On GitHub, each of these jobs keeps a cache for its target: `target/`, the Cargo downloads, `$RUNNER_TEMP/zigbuild` and `$RUNNER_TEMP/build-cache`. A script reuses what is there and must also work when it is empty. On your own machine nothing is cached.

When one of them fails, nothing is merged, tagged or published. A file is never added to a published release, or replaced.

## Container image

A program that runs as a service can also be released as an [OCI](https://opencontainers.org) image. It needs a `Containerfile` at the top of the repository; without one there is no image.

- **Name:** `ghcr.io/OWNER/REPOSITORY:1.2.3`, without the `v`. There is no `latest` and no `1.2`, for the same reason that no tag moves. The notes have the digest.
- **Kinds of computer:** the same as the programs of the release. They are not compiled again. `scripts/release-image.sh VERSION FOLDER` puts what the image needs in a folder and prints the platforms.
- **Content:** the program and what it needs to run, from a base image without a shell or package manager. The base is named with its digest.
- **It runs as a user without rights,** and works with a file system that is read-only.
- **State is in a volume, and settings are mounted.** The image has no secret, and no default for one. Nothing secret is given as an argument, because others can read those.
- **It stops when it is told to,** and exits with the same codes as the program, so that whatever starts it can decide about starting it again.
- `scripts/check-image.sh IMAGE VERSION`, when there is one, starts the image before anything is merged. It starts it with `${OCI_RUN:-docker run}`, because the command differs by machine.
- An image for a device that can cause harm is never updated by itself.

The image is private when the repository is.

On your own machine, images are built and started with [containerd](https://containerd.io) and [BuildKit](https://github.com/moby/buildkit), and not with Docker. On a Mac both run in a small virtual machine of [Lima](https://lima-vm.io) that is named `oci`. It starts for a release and stops afterwards. Two things are needed once:

```sh
python3 .github/oci.py setup                        # the virtual machine, about 4 GB
gh auth switch -h github.com -u OWNER               # refresh changes the active account, so make it the right one
gh auth refresh -h github.com -s write:packages     # the right to publish an image, approved in the browser
```

BuildKit reuses unchanged layers from its own store. `oci.py build ... --cache-dir DIR` also keeps the cache in a folder, so that it outlives that store. The folder is where BuildKit runs, which on a Mac is the virtual machine.

With several accounts, switch back to the one that was active before.

`--no-image` makes a release without the image. `oci.py` also builds, starts and publishes one by hand.

## Notes

`CHANGELOG.md` has one section for each version, newest first, and the release shows the same text:

```markdown
## 1.2.0 (2026-12-24)

What matters to someone who uses this, in a few sentences. Say what they have to do, if anything.

### Breaking changes
### Features
### Fixes
### Other changes
```

- The lists are made from the commit titles, so write a title for the person who reads the notes.
- Text that is worth more than a title goes under `## Unreleased` in the pull request that makes the change. The release moves it to the top of its section. The section may be missing when there is nothing to add.
- The release adds how to install, from `docs/install.md` when there is one, the files with their checksums, and a link to every change since the release before.

## Published releases do not change

Immutable releases are on in every repository: after publishing, GitHub refuses a change to the tag and the files.
