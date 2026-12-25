//! A characteristic refuses values outside the limits it declares (#12).

use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use hap::{
    Error,
    accessory::{AccessoryInformation, lightbulb::LightbulbAccessory},
    characteristic::{CharacteristicCallbacks, HapCharacteristic, name::NameCharacteristic},
    serde_json::json,
};

fn lightbulb() -> LightbulbAccessory {
    LightbulbAccessory::new(1, AccessoryInformation::default()).unwrap()
}

#[tokio::test]
async fn numbers_outside_the_limits_are_refused_and_change_nothing() {
    let mut bulb = lightbulb();
    let brightness = bulb.lightbulb.brightness.as_mut().unwrap();
    let updates = Arc::new(AtomicUsize::new(0));
    let counter = updates.clone();
    brightness.on_update(Some(move |_: &i32, _: &i32| {
        counter.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }));
    brightness.set_value(json!(40)).await.unwrap();

    assert!(matches!(
        brightness.set_value(json!(500)).await,
        Err(Error::ValueAboveMaxValue)
    ));
    assert!(matches!(
        brightness.set_value(json!(-1)).await,
        Err(Error::ValueBelowMinValue)
    ));
    brightness.set_step_value(Some(json!(5))).unwrap();
    assert!(matches!(
        brightness.set_value(json!(42)).await,
        Err(Error::ValueNotAllowed)
    ));
    brightness
        .set_valid_values(Some(vec![json!(40), json!(45)]))
        .unwrap();
    assert!(matches!(
        brightness.set_value(json!(50)).await,
        Err(Error::ValueNotAllowed)
    ));
    brightness.set_valid_values(None).unwrap();
    brightness
        .set_valid_values_range(Some([json!(40), json!(45)]))
        .unwrap();
    assert!(matches!(
        brightness.set_value(json!(50)).await,
        Err(Error::ValueNotAllowed)
    ));

    assert_eq!(brightness.get_value().await.unwrap(), json!(40));
    assert_eq!(updates.load(Ordering::SeqCst), 1);
    brightness.set_value(json!(45)).await.unwrap();
}

#[tokio::test]
async fn a_string_longer_than_the_maximum_is_refused() {
    let mut name = NameCharacteristic::new(1, 1);
    name.set_max_len(Some(4));

    name.set_value(json!("lamp")).await.unwrap();

    assert!(matches!(
        name.set_value(json!("lamps")).await,
        Err(Error::ValueTooLong)
    ));
}
