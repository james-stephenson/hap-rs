# Changelog

## 0.4.0 (2026-12-26)

The server runs on hyper 1.

Upgrade: `Error::Hyper` and `Error::Http` now hold the error types of hyper 1, and `Error::HttpStatus` its status code.
An application that names those types has to move to hyper 1 too.

Adaptive Lighting: `AdaptiveLightbulbAccessory` takes the schedule Home offers and follows it.

A controller that asks for a value back from a write now gets it, from a characteristic with the permission `wr`.

Pairing with a QR code: `Config::setup_uri` gives the text to show as one.

Upgrade: `Config` has a new field, `setup_id`. A `Config` literal has to set it or end in `..Default::default()`. A
saved configuration loads as before.

`publish_value` reports a state the accessory already has, without running the write callbacks.

Upgrade: a value returned by `on_read` or `on_read_async` no longer runs `on_update`, `on_update_async` or the
`set_on_change` watcher. If you relied on that, do the work in the read callback itself.

### Breaking changes

- **server:** Move from hyper 0.14 to hyper 1 (#169)
- **config:** Support pairing with a QR code (#158)
- **characteristic:** Publish a value without running callbacks (#156)

### Features

- **lighting:** Offer Adaptive Lighting for a lightbulb (#163)
- **server:** Answer a write that asks for the value back (#162)

### Fixes

- **examples:** Give every example its own device ID (#171)
- **characteristic:** Publish on the generated characteristics too (#165)
- **pairing:** Answer an unknown controller with Authentication (#155)

### Other changes

- Leave the libmdns IPv6 errors for later (#168)
- **decisions:** Fix the libmdns IPv6 errors upstream (#167)
- **template:** Update rust-template to 0.9.0 (#157)
- Clear the Clippy warnings and check Clippy and dependencies in CI (#154)

## 0.3.0 (2026-12-26)

A video doorbell (`VideoDoorbellAccessory`), tested with an iPhone 15 Pro. `Server::stop` shuts a server down cleanly,
services can be added and removed while it runs, and a characteristic can be watched through its trait object.

Upgrade from 0.2.0: linked services were never sent, so television inputs and other links did not work, and adding or
removing accessories while running did not reach Home. Nothing needs changing in your code. Stopping or dropping a server
now closes its open connections.

### Features

- **camera:** Add a video doorbell accessory (#150)
- **server:** Add and remove services while the server runs (#149)
- **characteristic:** Watch changes through the trait object (#146)
- Let applications name the pointer types (#145)
- **examples:** Report the current state of the lock and thermostat (#144)
- **server:** Stop a running server cleanly (#142)

### Fixes

- **server:** Tell controllers when accessories change (#148)
- **service:** Send linked services to controllers (#140)

### Other changes

- Summarize the release with the upstream work (#152)
- **roadmap:** Close the upstream phase (#151)
- Say how to pair and troubleshoot an accessory (#143)
- **deps:** Replace get_if_addrs with if-addrs (#141)

## 0.2.0 (2026-12-26)

Cameras. `IpCameraAccessory` shows a snapshot and live video in the Home app, and `examples/ip_camera.rs` does it with
`ffmpeg` and no camera. Tested with an iPhone 15 Pro on iOS 27.2.1. One stream runs at a time, without sound, and there
is no HomeKit Secure Video.

Upgrade from 0.1.0 if you use TLV8 or data characteristics: they were not sent as base64, so no controller could use
them. Listing pairings also failed when the storage was given a relative path. Nothing needs changing in your code.

### Features

- **camera:** Add an IP camera accessory with a test picture example (#131)
- **camera:** Run live stream sessions for a controller (#130)
- **camera:** Add TLV8 types for camera stream settings (#118)
- **server:** Serve camera snapshots over /resource (#112)

### Fixes

- **camera:** Send one slice per frame so that live view plays (#135)
- **storage:** List pairings from a relative storage directory (#133)
- **characteristic:** Send TLV8 and data values as base64 (#116)

### Other changes

- Summarize the camera release (#138)
- **roadmap:** Close the cameras phase (#137)
- Record a decision on every open upstream item (#129)
- Schedule the upstream issues after the cameras phase (#114)

## 0.1.0 (2026-12-25)

Tested with an iPhone 15 Pro on iOS 27.2.1: pairing, control, and reconnecting after a restart. It fixes defects in
pairing, sessions, input handling and discovery, so upgrade from any earlier version. Cameras are not supported yet, and
the public interface can still change.

To upgrade: a paired accessory no longer starts pair setup again, setting a value outside a characteristic's limits is
now an error, and the examples keep their state in `data/<example name>`.

### Breaking changes

- **characteristic:** Enforce the declared limits on writes (#90)

### Features

- **release:** Ship something to install for every computer (#84)

### Fixes

- **examples:** Keep each example's state in its own folder (#103)
- **mdns:** Announce only addresses the server answers on (#94)
- **mdns:** Stop a server without aborting the program (#93)
- **server:** End a controller's sessions when its pairing is removed (#92)
- **server:** Remove a connection's event listener when it closes (#91)
- **pairing:** Make the pair setup retry limit effective (#89)
- **pairing:** Refuse pair setup when already paired or busy (#88)
- **pairing:** Answer malformed input with an error instead of panicking (#87)

### Other changes

- Let 0.1.0 get its own changelog section (#110)
- Plan camera support and summarize the next release (#109)
- Commit Cargo.lock and test with --locked (#105)
- Point package metadata and the README at this fork (#104)
- **roadmap:** Record the passed test with an iPhone (#100)
- **template:** Update rust-template to 0.8.0 (#99)
- **template:** Update rust-template to 0.7.0 (#98)
- **template:** Take what rust-template has since 0.6.1 (#97)
- **template:** Take what rust-template has since 0.6.1 (#96)
- **template:** Take what rust-template has since 0.6.1 (#95)
- Keep security advisories in this repository for now (#86)
- **template:** Update rust-template to 0.6.1 (#85)
- **template:** Update rust-template to 0.5.0 (#83)
- **template:** Update rust-template to 0.3.0 (#82)
- Follow the default Rust style (#81)
- Follow rust-template (#79)
- Compare the public interface with main (#76)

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
