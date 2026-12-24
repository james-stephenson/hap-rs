# hap-rs roadmap

**Updated:** 2026-12-23  **Source of record:** this file for the phases; the issues for what is open or done  **Applies to:** hap 0.1.0-pre.16

This file describes `main` as it is once the change carrying this version is merged. **Done** means it is on `main`.

## Start here

**Goal.** Keep a Rust HomeKit Accessory Protocol (HAP) server current enough to build new devices for personal use:
Apple's current definitions, current stable Rust, and a small CI that can be trusted. The repository is a fork of
`ewilken/hap-rs`.

**Where it stands.** The foundation and the current HomeKit definitions (metadata 889) are done. The code builds and
its tests pass. A review of the protocol code on 2026-12-23 found defects, the worst being that accessory endpoints
do not require a verified session. **Until X1 is fixed, run this server only on a network where every device is
trusted.** It has also not been paired with a real Apple device since pair setup moved to srp 0.6.

**Next action: X1, require a verified session** ([#8](https://github.com/james-stephenson/hap-rs/issues/8)).

1. Branch `fix/require-verified-session`.
2. Routing is in `Api::call` (`src/transport/http/server.rs`). The session's `controller_id` is set by
   `EncryptedStream` (`src/transport/tcp.rs`) once pair verify succeeds, and is `None` before that.
3. Write a failing test first: an unverified request to `/accessories` and to `/characteristics` (read and write) is
   refused. `/pair-setup`, `/pair-verify` and unpaired `/identify` still work.
4. Then X2 to X5 in order, then P1 (pair a real device):
   `cargo run --example lightbulb`, add it in the Home app with code `111-22-333`, and switch the light. Pairing state
   is kept in `./data` (ignored by git); delete it to start again.

**Waiting on the owner:** H4.

## Phases

| Phase | Theme | Main outcome | Status |
| --- | --- | --- | --- |
| 1 | Foundation: dependencies, CI and conventions | A clean tree with checks on every pull request | Done |
| 2 | Current HomeKit definitions | Accessories are built from Apple's metadata 889 | Done |
| 3 | Defects | Only paired controllers can reach accessories, and bad input cannot crash the server | Next |
| 4 | Proof on real devices | Pairing and control are verified with Apple hardware | Planned |
| 5 | Newer protocol stack | The newest crypto crates and hyper 1.x | Planned, partly blocked |
| 6 | Housekeeping | The repository describes this fork, with less noise | Planned |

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
| X1 | Accessory and characteristic endpoints do not require a verified session | Next | [#8](https://github.com/james-stephenson/hap-rs/issues/8) |
| X2 | Malformed input panics the TLV and pairing parsers; TLV decoding can drop a fragmented value | Planned | [#9](https://github.com/james-stephenson/hap-rs/issues/9) |
| X3 | Pair setup is accepted when already paired, and concurrent setups are not refused | Planned | [#10](https://github.com/james-stephenson/hap-rs/issues/10) |
| X4 | The pair setup retry limit is never reached: each new setup resets it, and it is per connection | Planned | [#11](https://github.com/james-stephenson/hap-rs/issues/11) |
| X5 | Characteristic minimum, maximum, step, length and valid values are not enforced | Planned | [#12](https://github.com/james-stephenson/hap-rs/issues/12) |

## Phase 4: proof on real devices

| ID | Item | Status | Issue |
| --- | --- | --- | --- |
| P1 | Pair an iPhone or HomePod with the `lightbulb` example and control it | Planned | [#13](https://github.com/james-stephenson/hap-rs/issues/13) |
| P2 | Exercise a camera characteristic, if a camera accessory is wanted: four changed from `bool` to `u8` | Planned | [#14](https://github.com/james-stephenson/hap-rs/issues/14) |

## Phase 5: newer protocol stack

| ID | Item | Status | Issue |
| --- | --- | --- | --- |
| S1 | ed25519-dalek and x25519-dalek 3, chacha20poly1305 0.11, sha2 0.11, hkdf 0.13, rand 0.10, moved together | Blocked: on 2026-12-23 the only matching srp was 0.7.0-rc.3 | [#15](https://github.com/james-stephenson/hap-rs/issues/15) |
| S2 | hyper 0.14 to 1.x: rewrites the HTTP server and the encrypted session layer (`src/transport/`) | Planned | [#16](https://github.com/james-stephenson/hap-rs/issues/16) |

## Phase 6: housekeeping

| ID | Item | Status | Issue |
| --- | --- | --- | --- |
| H1 | Point `Cargo.toml` and the README badges at this fork instead of upstream | Planned | [#17](https://github.com/james-stephenson/hap-rs/issues/17) |
| H2 | Commit `Cargo.lock`, so builds and examples are reproducible | Planned | [#18](https://github.com/james-stephenson/hap-rs/issues/18) |
| H3 | Clear the clippy backlog (1,125 warnings on 2026-12-23, mostly in generated code), then check clippy in CI | Planned | [#19](https://github.com/james-stephenson/hap-rs/issues/19) |
| H4 | Decide whether `main` requires the CI checks (branch protection is free for a public repository) | Owner's decision | [#20](https://github.com/james-stephenson/hap-rs/issues/20) |
| H5 | Make `hap-codegen` delete examples for services Apple removes; today a stale example stays behind | Planned | [#21](https://github.com/james-stephenson/hap-rs/issues/21) |

## Not planned

- **Bluetooth LE transport.** Only HAP over IP is implemented.
- **Matter.** A different protocol; this crate is HAP only.
- **Selling accessories.** That needs Apple's MFi Program; this work is for personal use.
