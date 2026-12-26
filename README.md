# HAP (HomeKit Accessory Protocol)

[![license: MIT/Apache-2.0](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](https://github.com/james-stephenson/hap-rs)

A fork of [ewilken/hap-rs](https://github.com/ewilken/hap-rs), kept current with Apple's HomeKit definitions. It is not
published to crates.io.

Rust implementation of the Apple HomeKit Accessory Protocol (HAP).

This crate supports all HomeKit services and characteristics currently implemented by Apple (on stable macOS versions) and provides the ability to create custom characteristics, services and accessories.

The HomeKit Accessory Protocol supports transports over IP and Bluetooth LE. Currently only the transport over IP is implemented in this crate. Accessories are exposed by the implemented HAP Accessory HTTP server and announced via built-in mDNS.

## HomeKit Data Model

The HAP defines HomeKit enabled devices as virtual `accessories` that are composed of `services` that are composed of `characteristics`.

Characteristics hold values of various data types as well as optional metadata like max/min values or units. Services group characteristics and represent features of the accessory. Every accessory consists of at least one `accessory information service` and any number of additional services. For example a custom ceiling fan accessory may consist of an `accessory information service`, a `fan service` and a `lightbulb service`.

```
Ceiling Fan Accessory
|
|-- Accessory Information Service
|   |-- Identify Characteristic
|   |-- Manufacturer Characteristic
|   |-- Model Characteristic
|   |-- Name Characteristic
|   |-- Serial Characteristic
|
|-- Fan Service
|   |-- Power State Characteristic
|   |-- Rotation Direction Characteristic
|   |-- Rotation Speed Characteristic
|
|-- Lightbulb Service
|   |-- Power State Characteristic
|   |-- Brightness Characteristic
|   |-- Hue Characteristic
|   |-- Saturation Characteristic
```

This crate provides a pre-built accessory for every service predefined by Apple in the HomeKit Accessory Simulator as well as others like Television. Custom characteristics and services can be created, assembled and used alongside the predefined ones.

For a full list of the predefined characteristics, services and accessories, run `cargo doc --open` or see [Apple's official specification](https://developer.apple.com/homekit/).

## Usage Examples

### Creating a simple lightbulb accessory and starting the IP server

```rust
use tokio;

use hap::{
    accessory::{lightbulb::LightbulbAccessory, AccessoryCategory, AccessoryInformation},
    server::{IpServer, Server},
    storage::{FileStorage, Storage},
    Config,
    MacAddress,
    Pin,
    Result,
};

#[tokio::main]
async fn main() -> Result<()> {
    let lightbulb = LightbulbAccessory::new(1, AccessoryInformation {
        name: "Acme Lightbulb".into(),
        ..Default::default()
    })?;

    let mut storage = FileStorage::current_dir().await?;

    let config = match storage.load_config().await {
        Ok(mut config) => {
            config.redetermine_local_ip();
            storage.save_config(&config).await?;
            config
        },
        Err(_) => {
            let config = Config {
                pin: Pin::new([1, 1, 1, 2, 2, 3, 3, 3])?,
                name: "Acme Lightbulb".into(),
                device_id: MacAddress::new([10, 20, 30, 40, 50, 60]),
                category: AccessoryCategory::Lightbulb,
                ..Default::default()
            };
            storage.save_config(&config).await?;
            config
        },
    };

    let server = IpServer::new(config, storage).await?;
    server.add_accessory(lightbulb).await?;

    let handle = server.run_handle();

    std::env::set_var("RUST_LOG", "hap=debug");
    env_logger::init();

    handle.await
}
```

### Setting sync callbacks to react to remote value reads and updates

```rust
use hap::characteristic::CharacteristicCallbacks;

lightbulb.lightbulb.power_state.on_read(Some(|| {
    println!("power_state characteristic read");
    Ok(None)
}));

lightbulb.lightbulb.power_state.on_update(Some(|current_val: &bool, new_val: &bool| {
    println!("power_state characteristic updated from {} to {}", current_val, new_val);
    Ok(())
}));
```

### Setting async callbacks to react to remote value reads and updates

```rust
use hap::characteristic::AsyncCharacteristicCallbacks;

lightbulb.lightbulb.power_state.on_read_async(Some(|| {
    async {
        println!("power_state characteristic read (async)");
        Ok(None)
    }
    .boxed()
}));

lightbulb.lightbulb.power_state.on_update_async(Some(|current_val: bool, new_val: bool| {
    async move {
        println!("power_state characteristic updated from {} to {} (async)", current_val, new_val);
        Ok(())
    }
    .boxed()
}));
```

### Setting a characteristic value directly

```rust
use hap::{
    characteristic::HapCharacteristic,
    serde_json::Value,
};

lightbulb.lightbulb.power_state.set_value(Value::Bool(true)).await.unwrap();
```

`set_value` acts like a write from a controller and runs the update callbacks. To report a state the accessory already
has, for example after someone used a switch on the wall, use `publish_value`. It tells controllers and runs no callback,
so a callback that sends commands to hardware does not send them again.

### Interacting with accessories added to the server

`Server::add_accessory` returns a pointer to the accessory that can be used like this:

```rust
async {
    let accessory_ptr = server.add_accessory(accessory).await.unwrap();
}
```

Accessories behind the pointer are represented by the `HapAccessory` trait. The `HapAccessory::get_service` and `HapAccessory::get_mut_service` methods provide access to the services of the accessory, represented by the `HapService` trait. The `HapService::get_characteristic` and `HapService::get_mut_characteristic` methods provide access to the characteristics of the service, represented by the `HapCharacteristic` trait. All services and characteristics are identified by their `HapType`.

Accessing and changing the `power_state` characteristic of the `lightbulb` service of a `lightbulb` accessory would look like this:

```rust
use hap::{HapType, serde_json::Value};

async {
    let mut lightbulb_accessory = lightbulb_ptr.lock().await;

    let lightbulb_service = lightbulb_accessory.get_mut_service(HapType::Lightbulb).unwrap();
    let power_state_characteristic = lightbulb_service.get_mut_characteristic(HapType::PowerState).unwrap();

    power_state_characteristic.set_value(Value::Bool(true)).await.unwrap();
}
```

A full working example is in [`examples/callbacks.rs`](examples/callbacks.rs). The other programs in [`examples/`](examples) show a bridge, custom types and storage.

### (Re-)Determining the IP to bind on

IP and port to serve on are set via the `host` and `port` fields of the `Config` struct. On config creation, if not explicitly set, the port defaults to `32000` and the IP is set to that of the first non-loopback network interface detected on the host. After config creation however, that IP isn't implicitly re-evaluated. To do so, an implementor has to explicitly call the `redetermine_local_ip()` method of the `Config` struct.

An example of doing that on every program restart while reloading a saved config:

```rust
let config = match storage.load_config().await {
    Ok(mut config) => {
        config.redetermine_local_ip(); // on config reload, the IP has to be explicitly redetermined
        let mut storage = FileStorage::current_dir().await?;
        config
    },
    Err(_) => {
        let config = Config {
            pin: Pin::new([1, 1, 1, 2, 2, 3, 3, 3])?,
            name: "Acme Outlet".into(),
            device_id: MacAddress::new([10, 20, 30, 40, 50, 60]),
            category: AccessoryCategory::Outlet,
            ..Default::default() // on config creation, the IP can be implicitly determined
        };
        let mut storage = FileStorage::current_dir().await?;
        config
    },
};
```

## Pairing and troubleshooting

To try an example, run `cargo run --example lightbulb` on a computer on the same network as your iPhone. In the Home
app choose Add Accessory, then More Options, pick the accessory and enter the code 111-22-333. Home warns that it is not
certified; choose Add Anyway.

Instead of typing the code, you can scan it: show `Config::setup_uri()` as a QR code and point the camera of Home at it.
The `lightbulb` example prints the URI, and `qrencode -t ansiutf8 '<uri>'` draws it. The URI holds the code, so keep it
as private as the code.

Each example keeps its settings and pairings in `data/<example name>` under the folder you run it from. In your own
program, the storage you pass to the server does this.

If Home does not find or cannot reach an accessory:

- Keep the program running: Home shows "No Response" as soon as it stops.
- Put the phone on the same network as the computer, and turn off a VPN on either while testing.
- Give every accessory on the network its own `Config::device_id` and `Config::name`. All the examples but the camera
  share one device ID, so run one of those at a time.
- On a computer with several network interfaces, set `Config::host` to the address the phone can reach. Only that address
  is announced.
- A paired accessory refuses to be added again. To reset it, remove it in Home, stop the program and delete its `data`
  folder.
- On a computer with a VPN, starting a server can log "No route to host" from `libmdns`. The accessory works. To hide
  it, turn that module off in your logging setup, for example `RUST_LOG=warn,libmdns::fsm=off` with `env_logger`.
- After 100 wrong setup codes an accessory refuses to pair until it is restarted.

## Cameras

`IpCameraAccessory` handles HomeKit's side of an IP camera. An application provides the pictures and the video by
implementing `Camera`:

- `snapshot` returns a JPEG for the tile in the Home app.
- `prepare` says from which address and ports a stream will be sent.
- `start`, `reconfigure` and `stop` send the media: H.264 over SRTP, with the address, codec settings and key that the
  controller chose. The crate neither encodes nor encrypts it. Send each frame as one slice: an iPhone did not accept key
  frames cut into several (with x264, `sliced-threads=0`).

[`examples/ip_camera.rs`](examples/ip_camera.rs) does this with `ffmpeg` and a test picture, so no camera is needed.
Install `ffmpeg` with H.264 support (`brew install ffmpeg`), run `cargo run --example ip_camera` and add the camera with
the code 111-22-333. One stream runs at a time, without sound. HomeKit Secure Video and two-way audio are not supported.

`VideoDoorbellAccessory` is such a camera with a button: `ring` tells controllers it was pressed. Try it with
`cargo run --example ip_camera -- --doorbell`.

## Development

Codegen is handled by the `codegen` crate in the workspace. Generated files are checked in. To run the code generation, do:

    cargo run --package hap-codegen
    cargo fmt

## License

HAP is licensed under either of

- Apache License, Version 2.0, ([LICENSE-APACHE](LICENSE-APACHE) or http://www.apache.org/licenses/LICENSE-2.0)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or http://opensource.org/licenses/MIT)

at your option.
