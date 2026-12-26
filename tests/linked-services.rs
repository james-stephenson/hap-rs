//! A service's links to other services reach controllers (#119).

use hap::{
    serde_json::{json, to_value},
    service::{HapService, lightbulb::LightbulbService},
};

#[test]
fn linked_services_are_serialized_only_when_there_are_some() {
    let mut service = LightbulbService::new(10, 1);
    assert!(to_value(&service).unwrap().get("linked").is_none());

    service.set_linked_services(vec![20, 30]);

    assert_eq!(to_value(&service).unwrap()["linked"], json!([20, 30]));
}
