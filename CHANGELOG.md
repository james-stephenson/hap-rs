# Changelog

## Unreleased

Tested with an iPhone 15 Pro on iOS 27.2.1: pairing, control, and reconnecting after a restart. It fixes defects in
pairing, sessions, input handling and discovery, so upgrade from any earlier version. Cameras are not supported yet, and
the public interface can still change.

To upgrade: a paired accessory no longer starts pair setup again, setting a value outside a characteristic's limits is
now an error, and the examples keep their state in `data/<example name>`.

## v0.1.0-pre.17 (2026-12-24)

### Breaking changes

- **codegen:** Update HomeKit definitions to metadata 889 (#6)

### Fixes

- **release:** Report the checks of the release pull request (#75)
- **accessory:** Give accessory information unique instance IDs (#68)
- **events:** Keep events for other controllers after one unsubscribes (#67)
- **transport:** Keep every byte of an encrypted session (#64)
- **http:** Read the whole request body (#63)
- **http:** End event lines with CRLF (#62)
- **storage:** Stop remove_accessory deadlocking the server (#57)
- **server:** Keep accepting after a failed connection (#45)
- **server:** Require a verified session for accessory endpoints (#38)

### Other changes

- Release from main with one click (#70)
- Compare rust-template with the other repositories (#66)
- Skip and cache what does not need to build (#59)
- Add a script that builds every architecture at once (#61)
- **examples:** Replace 45 examples with five that show more (#60)
- Leave debug info out of dev and test builds (#50)
- Put what needs the owner at the top of every plan (#55)
- Warn on a pull request when the plan is out of date (#52)
- Give the pinned status issue a standard layout and check it (#47)
- Use the same hooks and pull request checks in all four repositories (#44)
- Keep a decision open until its answer is in the decision docs (#42)
- Fail a pull request whose issue does not meet the standard (#40)
- Record that main is protected and releases are immutable (#36)
- Adopt one issue standard and a checker for it (#35)
- Keep all plans, state and decisions in docs/ (#7)
- **roadmap:** Add the plan of record (#5)
- Run one Linux job on current stable Rust only (#4)
- Enforce Conventional Commits on pull requests (#3)
- **deps:** Upgrade crypto and codegen dependencies (#1)
- Run on Linux and make the tree pass rustfmt (#2)
- More dependency updates and cleaned up warnings
- Upgrading core dependencies to current versions and fixing code to match
- Removing services which should not be generated
- Auto-fixing warnings using `cargo fix`
- Updating HAP protocol from v880 to v886
- Formatting json
- Re-enable cooling_threshold_temperature characteristic
- Remove dependabot
- Cargo fmt
- Refactored to use macaddr rather than eui48
- Added dependabot
- Bump version to 0.1.0-pre.15
- Change Fn to FnMut for update methods
- Remove unused struct fields & bump version to 0.1.0-pre.14
- Add `custom_multi_sensor` example
- Add `custom_characteristics_services_accessories` example
- Implement `HapCharacteristic` for `Characteristic<T>` & add `Custom` option to HapType
- Extend `HapService`
- Extend `Characteristic<T>` & `HapCharacteristic`
- Fix invalid default for `AccessoryInformation`
- Remove tokio from crate exports
- Set edition to 2021
- Codegen for macOS 12.0.1
- Stop deferring the `ControllerPaired` event emission
- Change `FileStorage` to use subdirectories for pairings and byte storage
- Prepare storage of arbitrary bytes
- Fix `FileStorage::list_pairings` & add a test for `Pairing` CRD
- Fix `Config` persistence after `BonjourStatusFlag` updates
