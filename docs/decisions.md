# Decisions and pitfalls

Add an entry when a choice would otherwise be argued again or a problem rediscovered. Change an entry when the
choice changes. An answered `decision` issue is closed by the pull request that adds its entry here, with the date and
the issue number ([issues.md](issues.md), section 9).

## How work is done

- **One small change per branch.** `<type>/<kebab-case>`, never a commit on `main`. Format check and tests pass, the
  branch is pushed and a pull request opened before the next change starts.
- **The owner decides when to merge.** A passing check is not approval.
- **GitHub runs the tests.** Before a push, format the code; a `cargo check` is enough to catch compile errors. Do not
  wait for local test or clippy runs: push and let the `check` job judge. Write the test with the change anyway.
- **Conventional Commits, squash merges only.** The pull request title and description become the commit on `main`.
  Merged branches are deleted. History from before the convention stays as it is.
- **`main` is protected** (decided 2026-12-24, #20), for administrators too. A change needs a pull request whose `check`
  and `conventional` jobs passed on a branch that is up to date with `main`. History is linear, and force pushes and
  deletion are refused. No approving review is required, since there is one maintainer. Up to date is required because
  CI does not run on `main`. Renaming either job means updating the protection settings with it.
- **Releases are immutable** (decided 2026-12-24). Once published, a release's assets and tag cannot be changed, and
  the tag name cannot be used again. The Release workflow makes a draft, attaches everything, then publishes
  ([releases.md](releases.md)). Tags up to v0.1.0-pre.10 are from the original project.

## Toolchain and CI

- **Current stable Rust only.** No beta or nightly, locally or in CI. The format is the default Rust style
  (changed 2026-12-24; before, lines had 120 characters), so `rustfmt.toml` names only the edition of the style. Generated
  modules are excluded with `#[rustfmt::skip]` where they are declared (the `ignore` option is
  nightly-only).
- **CI is small on purpose.** One Linux job (format check and `cargo test --workspace`) plus the `conventional`
  check. No macOS or Windows runners. A direct push to `main` is refused.
- **Dependencies are cached, and Rust steps are skipped when no code changed** (changed 2026-12-24; before, there was no
  cache and every pull request ran everything). A pull request can read only the cache of `main`, so `main` is built when
  a manifest changes and once a week, and not after every merge. The job still runs and succeeds when it skips, because
  a required check that never starts would block the pull request. The cache action is pinned to a commit.
- **The public interface is compared with `main`** by `cargo semver-checks`, in a job of its own (2026-12-24). A title
  that does not announce a breaking change would give the next release a number that is too low.
- **The shared rules, checks and workflows come from rust-template** (2026-12-24), and an update arrives as a pull request.
  This repository keeps its own CI job and does not pin the toolchain; `.github/template.toml` has the reasons.

## Dependencies

### Pair setup on srp 0.6

HAP needs the session key K = H(S) and the RFC 5054 client proof
M1 = H(H(N) xor H(g) | H(I) | s | A | B | K). srp 0.6's `process_reply` returns the raw premaster secret S and
checks M1 = H(A | B | S), so using it breaks pairing with Apple devices. `pair_setup.rs` builds the verifier and B
with srp, derives K in `compute_shared_secret` and checks the proof in `verify_client_proof`.

Upstream's unmerged `dependency-updates` branch passes the literal `Pair-Setup` where the PIN-derived verifier
belongs; do not copy it. `test_compute_shared_secret_matches_srp_0_5` pins K to what srp 0.5 produced. Keep it
passing through any srp change.

### Stay on the digest 0.10 generation for now

sha2 0.10, hkdf 0.12 and srp 0.6 belong together. Moving to the newest RustCrypto crates waits for a stable srp 0.7
(roadmap S1), because a release candidate is a poor base for the pairing code.

### The libmdns IPv6 errors are left for later

2026-12-25, the owner: live with them, and post nothing to `librespot-org/libmdns`. This replaces the choice made
earlier that day in #159, to offer the change upstream and wait. The errors are only noise, and an application can filter
them. #102 is deferred, names what reopens it and keeps the prepared change.

## HomeKit definitions

- **Follow Apple.** What Apple removes from its metadata is removed here, as a breaking change.
- **Apple reuses IDs.** `22E` was the Tap Management service and is now the Preferred Wi-Fi List characteristic.
- **Not every service is a device.** A new service gets an accessory unless it is listed in
  `NON_IDIOMATIC_SERVICES` in `codegen/src/main.rs`. A new category may also need a mapping in `category_helper`.
- **Examples are written by hand and kept few** (#53). One per accessory type made up about three quarters of a
  release build and showed nothing new; five now show what the crate can do, and the generator writes none.
- **Edit templates, not generated files.** A hand edit to a generated file is lost on the next run.
- **Template line breaks matter.** Handlebars removes a line that holds only a block tag, newline included. Compare
  the generated output after changing a template.

## Sessions

- **Requests are closed by default.** `Api::call` answers 470 to everything on an unverified connection except pair setup,
  pair verify and identify. A new route needs no check of its own; opening one is a deliberate change to that list.
- **A session lasts no longer than its pairing.** Removing a pairing refuses that controller's next request and ends its
  events.

## The accept loop

- **A failed accept never stops the server.** It is logged and retried. There is no pause when the failure concerns only
  that connection, since a pause lets a client that keeps resetting slow the server for everyone. Reproducing these
  failures needs IPv6 on macOS (`tests/aborted_connections.rs` uses `::1`).

## Build speed

- **No debug info in the dev and test profiles** (#48). `line-tables-only` saved almost nothing. Checking the examples
  instead of linking them was slower in one job, because it compiles the library a second time.

## Multi-architecture builds

- **One `cargo zigbuild` call for all Linux targets, with the Mac build alongside** (#49), as in intellifire-homekit.
  On a 10-core Mac this was barely faster than one target after another (350 s against 357 s, with 45 examples),
  because a single target already keeps the machine busy. Fewer examples (#53) is what shortened the build.

## Pairing and input

- **Data from the network never panics the server.** It is checked for length and answered with a protocol error.
- **Pair setup** runs only on an unpaired accessory, one connection at a time, and stops after 100 wrong proofs until
  the program restarts.
- **Declared limits are enforced on every write**, the accessory's own included. A float that is not on a step is
  accepted as sent: HAP leaves rounding to the accessory, and controllers send such values after converting units.

## Network addresses

- **Announce only what the server answers on.** One `Config::host` is announced alone; an unspecified one announces the
  local network's addresses, without VPN, loopback and link-local ones. The default host is a local IPv4 address.
- **The mDNS responder runs on its own thread** (#32), so that no application runtime can drop its task first.

## Cameras

- **The crate negotiates, the application sends the media** (2026-12-25, for #107). It answers snapshots and agrees
  streams and keys; encoding and SRTP are the application's, for example with `ffmpeg`. This keeps codecs out of the
  crate.

## Upstream

- **Upstream's open issues and pull requests are decided on after the cameras phase** (the owner, 2026-12-25, #113).
  Reading upstream is fine. Name its items in plain numbers or code spans, so that nothing shows up there.

- **Security advisories stay in this repository for now** (the owner, 2026-12-24). Leave them as drafts: do not publish
  one or ask for a CVE, including after a release holds the fix. They name the crate `hap`, so a published advisory
  could reach the public advisory database and apply to upstream's crate. Send nothing upstream: no issue, pull
  request or report. How to get the fixes upstream is to be decided later. This overrides, for now, the line in
  [issues.md](issues.md) about a report becoming public on release.

Checked on 2026-12-23: `ewilken/hap-rs` `main` ended at `acf45bd` (April 2023), which this fork already contains.
Bring later changes in as conventional commits (cherry-pick and reword), since a merge of unconventional commits
fails the check.
