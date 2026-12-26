//! A change can be watched through a characteristic trait object (#125).

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use hap::{
    accessory::{AccessoryInformation, lightbulb::LightbulbAccessory},
    characteristic::{CharacteristicCallbacks, HapCharacteristic},
    serde_json::{Value, json},
};

#[tokio::test]
async fn a_watcher_sees_accepted_changes_and_leaves_typed_callbacks_alone() {
    let mut bulb = LightbulbAccessory::new(1, AccessoryInformation::default()).unwrap();
    let brightness = bulb.lightbulb.brightness.as_mut().unwrap();
    let typed = Arc::new(AtomicUsize::new(0));
    let count = typed.clone();
    brightness.on_update(Some(move |_: &i32, _: &i32| {
        count.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }));
    let seen = Arc::new(Mutex::new(Vec::<(Value, Value)>::new()));
    let record = seen.clone();

    let characteristic: &mut dyn HapCharacteristic = brightness;
    characteristic.set_on_change(Some(Box::new(move |old, new| {
        record.lock().unwrap().push((old.clone(), new.clone()));
    })));
    characteristic.set_value(json!(40)).await.unwrap();
    assert!(characteristic.set_value(json!(500)).await.is_err());
    characteristic.set_value(json!(45)).await.unwrap();

    assert_eq!(
        *seen.lock().unwrap(),
        [(json!(0), json!(40)), (json!(40), json!(45))]
    );
    assert_eq!(typed.load(Ordering::SeqCst), 2);
}
