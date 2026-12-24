### Getting system definitions

`system.json` is Apple's HomeKit metadata, converted from the `plain-metadata.config` file that ships with macOS. On a
Mac, import the installed version and regenerate the code:

    python3 codegen/gen/import_metadata.py
    cargo run -p hap-codegen && cargo fmt

The script reports what Apple added, removed and changed. A new service gets an accessory and an example of its own;
if it is not a device by itself, add it to `NON_IDIOMATIC_SERVICES` in `codegen/src/main.rs`.
