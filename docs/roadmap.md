# hap-rs roadmap

**Updated:** 2026-12-23  **Source of record:** this file (`docs/roadmap.md`)  **Applies to:** hap 0.1.0-pre.16
**Status:** items marked **Done** are merged to `main`; everything else is planned. A pull request that changes the
status of an item updates this file in the same change.

## 1. Summary

This fork of [ewilken/hap-rs](https://github.com/ewilken/hap-rs) keeps a Rust HomeKit Accessory Protocol (HAP) server
current enough to build new devices with it: current Apple definitions, current Rust and dependencies, and a small CI
that can be trusted.

| Phase | Theme | Main outcome | Status |
| --- | --- | --- | --- |
| 1 | Foundation: dependencies, CI and conventions | A clean tree with checks on every pull request | Done |
| 2 | Current HomeKit definitions | Accessories are built from Apple's metadata as shipped today | Done |
| 3 | Proof on real devices | Pairing and control are verified with Apple hardware | Next |
| 4 | Newer protocol stack | The newest crypto crates and hyper 1.x | Planned, partly blocked |
| 5 | Housekeeping | The repository describes this fork, with less noise | Planned |

## 2. Phase 1: foundation (Done)

| ID | Item | Status |
| --- | --- | --- |
| F1 | Upgrade sha2, hkdf, srp, erased-serde, env_logger and handlebars, keeping pairing bytes identical (#1) | Done |
| F2 | Format the tree so CI can pass (#2) | Done |
| F3 | Enforce Conventional Commits; squash merges only (#3) | Done |
| F4 | One Linux CI job on current stable Rust, with no nightly (#4) | Done |

## 3. Phase 2: current HomeKit definitions (Done)

The generator reads `codegen/gen/system.json`, converted from the `plain-metadata.config` file that ships in macOS.
The repository has version 889, as shipped in macOS 27.2.1. To import a later version, see
[`codegen/gen/README.md`](../codegen/gen/README.md).

| ID | Item | Status |
| --- | --- | --- |
| D1 | Import metadata 889: 7 new characteristics, the Proximity Control service, the HomePod category and 9 changed characteristics | Done |
| D2 | Remove what Apple removed: the Tap Management service and the Crypto Hash, Tap Type and Token characteristics. This breaks code that uses them | Done |
| D3 | Script the import, so the next metadata version is one command | Done |

## 4. Phase 3: proof on real devices

| ID | Item | Status |
| --- | --- | --- |
| P1 | Pair an iPhone or HomePod with the `lightbulb` example and control it. Needed since the srp 0.6 migration: the maths is tested, a real pairing is not | Planned |
| P2 | Check a camera-related accessory if one is needed: metadata 889 changes the format of camera characteristics | Planned |

## 5. Phase 4: newer protocol stack

| ID | Item | Status |
| --- | --- | --- |
| S1 | ed25519-dalek and x25519-dalek 3, chacha20poly1305 0.11, sha2 0.11, hkdf 0.13, rand 0.10, moved together | Blocked: srp 0.7 is only a release candidate |
| S2 | hyper 0.14 to 1.x: rewrites the HTTP server and the encrypted session layer | Planned |

## 6. Phase 5: housekeeping

| ID | Item | Status |
| --- | --- | --- |
| H1 | Point `Cargo.toml` and the README badges at this fork instead of upstream | Planned |
| H2 | Commit `Cargo.lock`, so builds and examples are reproducible | Planned |
| H3 | Clear the clippy backlog (1,119 warnings, mostly in generated code and its templates), then check clippy in CI | Planned |
| H4 | Decide whether `main` requires the CI checks (branch protection is free for this public repository) | Decision needed |

## 7. Not planned

- **Bluetooth LE transport.** Only HAP over IP is implemented.
- **Matter.** A different protocol; this crate is HAP only.
- **Selling accessories.** That needs Apple's MFi Program and its specification; this work is for personal use.
