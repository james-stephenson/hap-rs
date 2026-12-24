#!/usr/bin/env python3
"""Import Apple's HomeKit metadata into codegen/gen/system.json.

Run it from anywhere on a Mac, then regenerate the code:

    python3 codegen/gen/import_metadata.py
    cargo run -p hap-codegen && cargo fmt

The source is the plain-metadata.config file that ships with macOS; pass another path to import from a different
copy. Keys are written sorted, so the diff of a later import shows only what Apple changed.
"""
import argparse
import json
import plistlib
from pathlib import Path

SOURCE = "/System/Library/PrivateFrameworks/HomeKitDaemon.framework/Resources/plain-metadata.config"
TARGET = Path(__file__).with_name("system.json")
# The other top-level entries (LegacyCloud, LegacyIDS) hold binary values and are not used by the generator.
KEEP = ("Version", "PlistDictionary", "SchemaVersion")
SECTIONS = (("HAP", "Characteristics"), ("HAP", "Services"), ("HomeKit", "Categories"))


def report(old, new):
    print(f"metadata version {old['Version']} -> {new['Version']}")
    for section, kind in SECTIONS:
        before = old["PlistDictionary"][section][kind]
        after = new["PlistDictionary"][section][kind]
        changes = {
            "added": sorted(set(after) - set(before)),
            "removed": sorted(set(before) - set(after)),
            "changed": sorted(k for k in set(before) & set(after) if before[k] != after[k]),
        }
        for label, names in changes.items():
            if names:
                print(f"  {kind.lower()} {label}: {', '.join(names)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("source", nargs="?", default=SOURCE, help="plain-metadata.config to import")
    args = parser.parse_args()

    with open(args.source, "rb") as source:
        metadata = plistlib.load(source)
    new = {key: metadata[key] for key in KEEP}

    if TARGET.exists():
        report(json.loads(TARGET.read_text()), new)
    TARGET.write_text(json.dumps(new, indent=2, sort_keys=True) + "\n")
    print(f"wrote {TARGET}")


if __name__ == "__main__":
    main()
