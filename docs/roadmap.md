# hap-rs roadmap

**Updated:** 2026-12-24  **Source of record:** this file  **Applies to:** hap 0.1.0-pre.16

This file describes `main` as it is once the change carrying this version is merged. **Done** means it is on `main`.

## Start here

**Goal.** Keep a Rust HomeKit Accessory Protocol (HAP) server current enough to build new devices for personal use:
Apple's current definitions, current stable Rust, and a small CI that can be trusted. The repository is a fork of
`ewilken/hap-rs`.

**Where it stands.** The foundation and the current HomeKit definitions (metadata 889) are done. The code builds and
its tests pass, but there are serious defects (phase 3). The worst: accessory endpoints do not require a verified
session. **Until X1 is fixed, run this server only on a network where every device is trusted.** It has not been paired
with a real Apple device since pair setup moved to srp 0.6.

**Next action: [X1](items/X1.md)**, require a verified session.

1. Branch `fix/require-verified-session`.
2. Save the test from the item file as `tests/x1_repro.rs` and see it fail.
3. Fix, keep the test, and mark the row Done.
4. Continue down the phase 3 table. P1 (a real device) follows the connection defects, X12 to X9.

**Waiting on the owner:** [H4](items/H4.md).

## Phases

| Phase | Theme | Main outcome | Status |
| --- | --- | --- | --- |
| 1 | Foundation: dependencies, CI and conventions | A clean tree with checks on every pull request | Done |
| 2 | Current HomeKit definitions | Accessories are built from Apple's metadata 889 | Done |
| 3 | Defects | Only paired controllers can reach accessories, and bad input cannot crash the server | Next |
| 4 | Proof on real devices | Pairing and control are verified with Apple hardware | Planned |
| 5 | Newer protocol stack | The newest crypto crates and hyper 1.x | Planned, partly blocked |
| 6 | Housekeeping | The repository describes this fork, with less noise | Planned |

Each unfinished item has a GitHub issue, linked in its row. This file is the source of record: an issue is closed by
the pull request that marks its item **Done** here.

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

Rows are in the order to work them. Each item file has the problem, how to reproduce it and when it is done. X1 to X6
were reproduced on `main` at `a277b63`; X7 to X14 were reported with reproductions from a project built on this crate.

| ID | Item | Status | Issue |
| --- | --- | --- | --- |
| [X1](items/X1.md) | Accessory endpoints do not require a verified session | Next | [#8](https://github.com/james-stephenson/hap-rs/issues/8) |
| [X12](items/X12.md) | An aborted connection stops the whole server | Planned | [#27](https://github.com/james-stephenson/hap-rs/issues/27) |
| [X7](items/X7.md) | Encrypted sessions stall on split frames and cut off long responses | Planned | [#22](https://github.com/james-stephenson/hap-rs/issues/22) |
| [X8](items/X8.md) | Only the first piece of a request body is read | Planned | [#23](https://github.com/james-stephenson/hap-rs/issues/23) |
| [X9](items/X9.md) | Events use bare line feeds instead of CRLF | Planned | [#24](https://github.com/james-stephenson/hap-rs/issues/24) |
| [X11](items/X11.md) | One controller unsubscribing stops events for all controllers | Planned | [#26](https://github.com/james-stephenson/hap-rs/issues/26) |
| [X10](items/X10.md) | Accessory information has duplicate instance IDs | Planned | [#25](https://github.com/james-stephenson/hap-rs/issues/25) |
| [X2](items/X2.md) | Malformed input panics the parsers; TLV decoding can drop a value | Planned | [#9](https://github.com/james-stephenson/hap-rs/issues/9) |
| [X3](items/X3.md) | Pair setup is accepted when already paired or busy | Planned | [#10](https://github.com/james-stephenson/hap-rs/issues/10) |
| [X4](items/X4.md) | The pair setup retry limit is never reached | Planned | [#11](https://github.com/james-stephenson/hap-rs/issues/11) |
| [X5](items/X5.md) | Characteristic constraints are not enforced on writes | Planned | [#12](https://github.com/james-stephenson/hap-rs/issues/12) |
| [X13](items/X13.md) | Every closed connection leaks its event listener | Planned | [#28](https://github.com/james-stephenson/hap-rs/issues/28) |
| [X14](items/X14.md) | mDNS announces VPN addresses; the default host can be unusable | Planned | [#29](https://github.com/james-stephenson/hap-rs/issues/29) |
| [X6](items/X6.md) | Dropping the runtime with a running server aborts the process | Planned | [#32](https://github.com/james-stephenson/hap-rs/issues/32) |

## Phase 4: proof on real devices

| ID | Item | Status | Issue |
| --- | --- | --- | --- |
| [P1](items/P1.md) | Pair an iPhone or HomePod with the `lightbulb` example and control it | Planned | [#13](https://github.com/james-stephenson/hap-rs/issues/13) |
| [P2](items/P2.md) | Exercise a camera characteristic, if a camera accessory is wanted: four changed from `bool` to `u8` | Planned | [#14](https://github.com/james-stephenson/hap-rs/issues/14) |

## Phase 5: newer protocol stack

| ID | Item | Status | Issue |
| --- | --- | --- | --- |
| [S1](items/S1.md) | ed25519-dalek and x25519-dalek 3, chacha20poly1305 0.11, sha2 0.11, hkdf 0.13, rand 0.10, moved together | Blocked: on 2026-12-23 the only matching srp was 0.7.0-rc.3 | [#15](https://github.com/james-stephenson/hap-rs/issues/15) |
| [S2](items/S2.md) | hyper 0.14 to 1.x: rewrites the HTTP server and the encrypted session layer (`src/transport/`) | Planned | [#16](https://github.com/james-stephenson/hap-rs/issues/16) |

## Phase 6: housekeeping

| ID | Item | Status | Issue |
| --- | --- | --- | --- |
| [H1](items/H1.md) | Point `Cargo.toml` and the README badges at this fork instead of upstream | Planned | [#17](https://github.com/james-stephenson/hap-rs/issues/17) |
| [H2](items/H2.md) | Commit `Cargo.lock`, so builds and examples are reproducible | Planned | [#18](https://github.com/james-stephenson/hap-rs/issues/18) |
| [H3](items/H3.md) | Clear the clippy backlog (1,125 warnings on 2026-12-23, mostly in generated code), then check clippy in CI | Planned | [#19](https://github.com/james-stephenson/hap-rs/issues/19) |
| [H4](items/H4.md) | Decide whether `main` requires the CI checks (branch protection is free for a public repository) | Owner's decision | [#20](https://github.com/james-stephenson/hap-rs/issues/20) |
| [H5](items/H5.md) | `hap-codegen` deletes a hand-written example that is not on its list | Planned | [#21](https://github.com/james-stephenson/hap-rs/issues/21) |

## Enhancements

| ID | Item | Status | Issue |
| --- | --- | --- | --- |
| [E1](items/E1.md) | Publish a value without running the write callback | Planned | [#30](https://github.com/james-stephenson/hap-rs/issues/30) |
| [E2](items/E2.md) | Pair with a QR code | Planned | [#31](https://github.com/james-stephenson/hap-rs/issues/31) |

## Not planned

- **Bluetooth LE transport.** Only HAP over IP is implemented.
- **Matter.** A different protocol; this crate is HAP only.
- **Selling accessories.** That needs Apple's MFi Program; this work is for personal use.
