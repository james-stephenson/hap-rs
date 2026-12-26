use super::*;
use crate::accessory::{AccessoryInformation, adaptive_lightbulb::AdaptiveLightbulbAccessory};

// The byte sequences come from HAP-NodeJS `tlv.encode`, laid out as its `AdaptiveLightingController` does, for a
// colour temperature with instance ID 12.
const UPDATE: &str = "028e018c01010c02260110a1b2c3d400004000800000000000000102080008cfebbe000000030801020304050607080301010552010f0104000000bf020400004843030100000001120104000080bf0204000096430304c02709000000011601040000000002040000c8430304c0270900040260ea020109030c01040a000000020464000000060260ea0804c0270900";
const CONFIG: &str = "01010c02260110a1b2c3d400004000800000000000000102080008cfebbe000000030801020304050607080301010552010f0104000000bf020400004843030100000001120104000080bf0204000096430304c02709000000011601040000000002040000c8430304c0270900040260ea020109030c01040a000000020464000000060260ea0804c0270900";
const DISABLE: &str = "0205010301010c";
const READ: &str = "010301010c";
const SUPPORTED: &str = "01060101090201010000010601010c020102";
const STARTED: &str = "0230012e01010c02260110a1b2c3d400004000800000000000000102080008cfebbe00000003080102030405060708030100";
const READBACK: &str = "018c01010c02260110a1b2c3d400004000800000000000000102080008cfebbe000000030801020304050607080301010552010f0104000000bf020400004843030100000001120104000080bf0204000096430304c02709000000011601040000000002040000c8430304c0270900040260ea020109030c01040a000000020464000000060260ea0804c0270900";

fn bytes(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect()
}

/// The schedule starts at the controller's time, so this is its start by a clock that agrees.
const START: u64 = 820_000_000_000 + EPOCH_2001_MS;

fn light_bulb() -> AdaptiveLightbulbAccessory {
    let bulb = AdaptiveLightbulbAccessory::new(1, AccessoryInformation::default()).unwrap();
    assert_eq!(
        bulb.lightbulb
            .color_temperature
            .as_ref()
            .map(|c| c.get_id()),
        Some(12),
        "the byte sequences name this instance ID"
    );
    bulb
}

fn count(bulb: &mut AdaptiveLightbulbAccessory) -> serde_json::Value {
    let c = bulb
        .lightbulb
        .characteristic_value_active_transition_count
        .as_ref()
        .unwrap();
    serde_json::to_value(c).unwrap()["value"].clone()
}

#[test]
fn the_supported_configuration_names_brightness_and_colour_temperature() {
    let bulb = light_bulb();
    let c = bulb
        .lightbulb
        .supported_characteristic_value_transition_configuration
        .as_ref()
        .unwrap();
    let value = serde_json::to_value(c).unwrap()["value"].clone();
    assert_eq!(
        value,
        json!(crate::characteristic::wire_value(
            &crate::characteristic::Format::Tlv8,
            json!(bytes(SUPPORTED))
        ))
    );
}

#[test]
fn a_schedule_is_interpolated_adjusted_and_ends() {
    let t = Transition::parse(&bytes(CONFIG), Some(0), START).unwrap();

    // The first point, at 50 percent brightness: 200 - 0.5 * 50.
    assert_eq!(t.mired(START, 50), Some(175));
    // Half way to the second: 250 - 0.75 * 50.
    assert_eq!(t.mired(START + 300_000, 50), Some(213));
    // The second is held for a minute, then changes to the third.
    assert_eq!(t.mired(START + 630_000, 50), Some(250));
    assert_eq!(t.mired(START + 960_000, 50), Some(325));
    // Brightness outside the range counts as its limit.
    assert_eq!(t.mired(START, 0), Some(195));
    assert_eq!(t.mired(START + 1_260_001, 50), None);
}

#[test]
fn a_broken_configuration_is_refused() {
    let config = bytes(CONFIG);
    assert!(Transition::parse(&config[..config.len() - 1], None, START).is_err());
    assert!(Transition::parse(&[], None, START).is_err());
}

#[tokio::test]
async fn a_controller_turns_it_on_reads_it_back_and_turns_it_off() {
    let mut bulb = light_bulb();
    let lighting = bulb.adaptive_lighting();

    let started = lighting.control(&mut bulb, &bytes(UPDATE)).await.unwrap();
    assert_eq!(started, bytes(STARTED));
    assert!(lighting.is_active());
    assert_eq!(count(&mut bulb), 1);
    assert_eq!(
        lighting.control(&mut bulb, &bytes(READ)).await.unwrap(),
        bytes(READBACK)
    );

    let stopped = lighting.control(&mut bulb, &bytes(DISABLE)).await.unwrap();
    assert_eq!(stopped, [2, 0]);
    assert!(!lighting.is_active());
    assert_eq!(count(&mut bulb), 0);
    assert!(lighting.status().is_empty());
}

#[tokio::test]
async fn a_refused_write_changes_nothing() {
    let mut bulb = light_bulb();
    let lighting = bulb.adaptive_lighting();
    let update = bytes(UPDATE);

    assert!(
        lighting
            .control(&mut bulb, &update[..update.len() - 1])
            .await
            .is_err()
    );

    assert!(!lighting.is_active());
    assert_eq!(count(&mut bulb), 0);
}

#[tokio::test]
async fn a_schedule_survives_a_restart() {
    let path = std::env::temp_dir().join(format!("hap-lighting-{}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let mut bulb = light_bulb();
    bulb.persist_to(&path).await.unwrap();
    bulb.adaptive_lighting()
        .control(&mut bulb, &bytes(UPDATE))
        .await
        .unwrap();

    let mut restarted = light_bulb();
    restarted.persist_to(&path).await.unwrap();

    assert!(restarted.adaptive_lighting().is_active());
    assert_eq!(count(&mut restarted), 1);
    std::fs::remove_file(path).unwrap();
}

#[tokio::test]
async fn setting_the_colour_temperature_turns_it_off() {
    let mut bulb = light_bulb();
    let lighting = bulb.adaptive_lighting();
    lighting.control(&mut bulb, &bytes(UPDATE)).await.unwrap();

    bulb.written(12, 0).unwrap().await.unwrap();

    assert!(!lighting.is_active());
}
