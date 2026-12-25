# hap-rs roadmap

**Updated:** 2026-12-23  **Source of record:** this file for the phases; the issues for what is open or done  **Applies to:** hap 0.1.0-pre.16

This file describes `main` as it is once the change carrying this version is merged. **Done** means it is on `main`.

## Start here

**Goal.** Keep a Rust HomeKit Accessory Protocol (HAP) server current enough to build new devices for personal use:
Apple's current definitions, current stable Rust, and a small CI that can be trusted. The repository is a fork of
`ewilken/hap-rs`.

**Where it stands.** The foundation, the current HomeKit definitions (metadata 889) and the known defects are done. An
iPhone 15 Pro on iOS 27.2.1 paired with the `lightbulb` example, controlled it and reconnected after a restart
(2026-12-25, [#13](https://github.com/james-stephenson/hap-rs/issues/13)). Cameras are not supported yet; that is phase 7, and the work in hand.

**Next action:** the item marked in progress in the pinned [status issue](https://github.com/james-stephenson/hap-rs/issues/37),
which holds the order of all work.
Read an issue and make it ready, as [issues.md](issues.md) says, before starting it.

## Phases

| Phase | Theme | Main outcome | Status |
| --- | --- | --- | --- |
| 1 | Foundation: dependencies, CI and conventions | A clean tree with checks on every pull request | Done |
| 2 | Current HomeKit definitions | Accessories are built from Apple's metadata 889 | Done |
| 3 | Defects | Only paired controllers can reach accessories, and bad input cannot crash the server | Done |
| 4 | Proof on real devices | Pairing and control are verified with Apple hardware | Done |
| 5 | Newer protocol stack | The newest crypto crates and hyper 1.x | Planned, partly blocked |
| 6 | Housekeeping | The repository describes this fork, with less noise | Planned |
| 7 | Cameras | A camera built on this crate shows a picture and live video in the Home app | In progress |
| 8 | Upstream issues | What is worth doing from upstream is done here | Planned, after cameras |

Each unfinished item has a GitHub issue, linked in its row. The issue is the record of
whether the item is done; a pull request closes it with `Closes #N`.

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

## Phase 3: defects

Found by reading the code; write a test that shows each one before fixing it.

| ID | Item | Status | Issue |
| --- | --- | --- | --- |
| X1 | Accessory and characteristic endpoints do not require a verified session | Done | [#8](https://github.com/james-stephenson/hap-rs/issues/8) |
| X2 | Malformed input panics the TLV and pairing parsers; TLV decoding can drop a fragmented value | Done | [#9](https://github.com/james-stephenson/hap-rs/issues/9) |
| X3 | Pair setup is accepted when already paired, and concurrent setups are not refused | Done | [#10](https://github.com/james-stephenson/hap-rs/issues/10) |
| X4 | The pair setup retry limit is never reached: each new setup resets it, and it is per connection | Done | [#11](https://github.com/james-stephenson/hap-rs/issues/11) |
| X5 | Characteristic minimum, maximum, step, length and valid values are not enforced | Done | [#12](https://github.com/james-stephenson/hap-rs/issues/12) |

## Phase 4: proof on real devices

| ID | Item | Status | Issue |
| --- | --- | --- | --- |
| P1 | Pair an iPhone or HomePod with the `lightbulb` example and control it | Done | [#13](https://github.com/james-stephenson/hap-rs/issues/13) |

## Phase 5: newer protocol stack

| ID | Item | Status | Issue |
| --- | --- | --- | --- |
| S1 | ed25519-dalek and x25519-dalek 3, chacha20poly1305 0.11, sha2 0.11, hkdf 0.13, rand 0.10, moved together | Blocked: on 2026-12-23 the only matching srp was 0.7.0-rc.3 | [#15](https://github.com/james-stephenson/hap-rs/issues/15) |
| S2 | hyper 0.14 to 1.x: rewrites the HTTP server and the encrypted session layer (`src/transport/`) | Planned | [#16](https://github.com/james-stephenson/hap-rs/issues/16) |

## Phase 6: housekeeping

| ID | Item | Status | Issue |
| --- | --- | --- | --- |
| H1 | Point `Cargo.toml` and the README badges at this fork instead of upstream | Done | [#17](https://github.com/james-stephenson/hap-rs/issues/17) |
| H2 | Commit `Cargo.lock`, so builds and examples are reproducible | Done | [#18](https://github.com/james-stephenson/hap-rs/issues/18) |
| H3 | Clear the clippy backlog (1,125 warnings on 2026-12-23, mostly in generated code), then check clippy in CI | Planned | [#19](https://github.com/james-stephenson/hap-rs/issues/19) |
| H4 | Protect `main` with the CI checks and make releases immutable | Done | [#20](https://github.com/james-stephenson/hap-rs/issues/20) |
| H5 | `hap-codegen` writes and deletes no examples (#53) | Done | [#21](https://github.com/james-stephenson/hap-rs/issues/21) |

## Phase 7: cameras

| ID | Item | Status | Issue |
| --- | --- | --- | --- |
| C1 | Serve snapshots over `/resource` | Done | [#106](https://github.com/james-stephenson/hap-rs/issues/106) |
| C2a | TLV8 types for the camera stream settings | Done | [#117](https://github.com/james-stephenson/hap-rs/issues/117) |
| C2 | Negotiate live streams with a controller | Planned | [#107](https://github.com/james-stephenson/hap-rs/issues/107) |
| C3 | An IP camera accessory, with an example that streams a test picture | Planned | [#108](https://github.com/james-stephenson/hap-rs/issues/108) |
| C4 | Show a live camera in the Home app on an iPhone | Planned | [#14](https://github.com/james-stephenson/hap-rs/issues/14) |

## Phase 8: upstream issues

Every item open upstream has a decision in [upstream.md](upstream.md). These are to be done, in this order.

| ID | Item | Status | Issue |
| --- | --- | --- | --- |
| U1 | Decide on every open upstream issue and pull request | Done | [#113](https://github.com/james-stephenson/hap-rs/issues/113) |
| U2 | Send linked services | Planned | [#119](https://github.com/james-stephenson/hap-rs/issues/119) |
| U3 | Replace `get_if_addrs` | Planned | [#120](https://github.com/james-stephenson/hap-rs/issues/120) |
| U4 | Stop a server cleanly | Planned | [#121](https://github.com/james-stephenson/hap-rs/issues/121) |
| U5 | README: pairing and troubleshooting | Planned | [#122](https://github.com/james-stephenson/hap-rs/issues/122) |
| U6 | Current state in the examples | Planned | [#123](https://github.com/james-stephenson/hap-rs/issues/123) |
| U7 | Public pointer types | Planned | [#124](https://github.com/james-stephenson/hap-rs/issues/124) |
| U8 | Change callback through a trait object | Planned | [#125](https://github.com/james-stephenson/hap-rs/issues/125) |
| U9 | Add and remove services at runtime | Planned | [#126](https://github.com/james-stephenson/hap-rs/issues/126) |
| U10 | Video doorbell accessory | Planned | [#127](https://github.com/james-stephenson/hap-rs/issues/127) |

## Not planned

- **Bluetooth LE transport.** Only HAP over IP is implemented.
- **HomeKit Secure Video recording and two-way audio,** for now. Live view and snapshots come first.
- **Matter.** A different protocol; this crate is HAP only.
- **Selling accessories.** That needs Apple's MFi Program; this work is for personal use.
