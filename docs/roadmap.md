# hap-rs roadmap

**Updated:** 2026-12-23  **Source of record:** this file  **Applies to:** hap 0.1.0-pre.16

This file describes `main` as it is once the change carrying this version is merged. **Done** means it is on `main`.

## Start here

**Goal.** Keep a Rust HomeKit Accessory Protocol (HAP) server current enough to build new devices for personal use:
Apple's current definitions, current stable Rust, and a small CI that can be trusted. The repository is a fork of
`ewilken/hap-rs`.

**Where it stands.** The foundation and the current HomeKit definitions (metadata 889) are done. The code builds and
its tests pass, but it has not been paired with a real Apple device since pair setup was moved to srp 0.6.

**Next action: P1, pair a real device.**

1. On a machine on the same network as the iPhone or HomePod, run `RUST_LOG=hap=debug cargo run --example lightbulb`.
2. In the Home app, add an accessory, choose to enter a code, and use `111-22-333`.
3. Turn the light on and off and watch the log. Pairing state is kept in `./data` (ignored by git); delete it to
   start again.
4. Record the result here. If it fails, note the step and the log message, and start with
   [the pair setup decision](decisions.md#pair-setup-on-srp-06).

**Waiting on the owner:** H4 (below).

## Phases

| Phase | Theme | Main outcome | Status |
| --- | --- | --- | --- |
| 1 | Foundation: dependencies, CI and conventions | A clean tree with checks on every pull request | Done |
| 2 | Current HomeKit definitions | Accessories are built from Apple's metadata 889 | Done |
| 3 | Proof on real devices | Pairing and control are verified with Apple hardware | Next |
| 4 | Newer protocol stack | The newest crypto crates and hyper 1.x | Planned, partly blocked |
| 5 | Housekeeping | The repository describes this fork, with less noise | Planned |

## Phase 1: foundation

| ID | Item | Status |
| --- | --- | --- |
| F1 | Upgrade sha2, hkdf, srp, erased-serde, env_logger and handlebars, keeping pairing bytes identical | Done |
| F2 | Format the tree so CI can pass | Done |
| F3 | Enforce Conventional Commits; squash merges only | Done |
| F4 | One Linux CI job on current stable Rust | Done |
| F5 | Keep plans, state and decisions in `docs/`, checked on every pull request | Done |

## Phase 2: current HomeKit definitions

| ID | Item | Status |
| --- | --- | --- |
| D1 | Import metadata 889: 7 new characteristics, the Proximity Control service, the HomePod category and 9 changed characteristics | Done |
| D2 | Remove the Tap Management service and the Crypto Hash, Tap Type and Token characteristics, as Apple did (breaking) | Done |
| D3 | Script the import (`codegen/gen/import_metadata.py`) | Done |

## Phase 3: proof on real devices

| ID | Item | Status |
| --- | --- | --- |
| P1 | Pair an iPhone or HomePod with the `lightbulb` example and control it | Next |
| P2 | Exercise a camera characteristic, if a camera accessory is wanted: four changed from `bool` to `u8` | Planned |

## Phase 4: newer protocol stack

| ID | Item | Status |
| --- | --- | --- |
| S1 | ed25519-dalek and x25519-dalek 3, chacha20poly1305 0.11, sha2 0.11, hkdf 0.13, rand 0.10, moved together | Blocked: on 2026-12-23 the only matching srp was 0.7.0-rc.3 |
| S2 | hyper 0.14 to 1.x: rewrites the HTTP server and the encrypted session layer (`src/transport/`) | Planned |

## Phase 5: housekeeping

| ID | Item | Status |
| --- | --- | --- |
| H1 | Point `Cargo.toml` and the README badges at this fork instead of upstream | Planned |
| H2 | Commit `Cargo.lock`, so builds and examples are reproducible | Planned |
| H3 | Clear the clippy backlog (1,125 warnings on 2026-12-23, mostly in generated code), then check clippy in CI | Planned |
| H4 | Decide whether `main` requires the CI checks (branch protection is free for a public repository) | Owner's decision |
| H5 | Make `hap-codegen` delete examples for services Apple removes; today a stale example stays behind | Planned |

## Not planned

- **Bluetooth LE transport.** Only HAP over IP is implemented.
- **Matter.** A different protocol; this crate is HAP only.
- **Selling accessories.** That needs Apple's MFi Program; this work is for personal use.
