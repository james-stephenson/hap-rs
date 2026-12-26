use std::sync::Arc;

use futures::lock::Mutex;
use log::{debug, error};
use serde_json::json;

use crate::{
    Error, Result,
    accessory::HapAccessory,
    characteristic::Perm,
    characteristic::wire_value,
    pointer,
    transport::http::{ReadResponseObject, Status, WriteObject, WriteResponseObject},
};

/// A number for a connection while it is open: each has its own list of event subscriptions.
pub(crate) fn connection_id(event_subscriptions: &pointer::EventSubscriptions) -> u64 {
    Arc::as_ptr(event_subscriptions) as *const () as u64
}

/// `AccessoryDatabase` is a wrapper type holding a list of accessories.
pub struct AccessoryDatabase {
    pub accessories: Vec<pointer::Accessory>,
    event_emitter: pointer::EventEmitter,
}

impl AccessoryDatabase {
    /// Creates a new `AccessoryDatabase`.
    pub fn new(event_emitter: pointer::EventEmitter) -> AccessoryDatabase {
        AccessoryDatabase {
            accessories: Vec::new(),
            event_emitter,
        }
    }

    /// Adds an accessory to the `AccessoryDatabase` and returns a pointer to the added accessory.
    pub fn add_accessory(
        &mut self,
        accessory: Box<dyn HapAccessory>,
    ) -> Result<pointer::Accessory> {
        let mut accessory = accessory;
        accessory.set_event_emitter_on_characteristics(Some(self.event_emitter.clone()));

        let accessory = Arc::new(Mutex::new(accessory));
        self.accessories.push(accessory.clone());
        // TODO: some error handling here?

        Ok(accessory)
    }

    /// Takes a pointer to an accessory and removes the accessory from the `AccessoryDatabase`.
    pub async fn remove_accessory(&mut self, accessory: &pointer::Accessory) -> Result<()> {
        // Read the ID and release the lock at once: the accessory being removed is in the list searched below, and the
        // mutex is not re-entrant.
        let id = accessory.lock().await.get_id();
        let mut remove = None;

        for (i, a) in self.accessories.iter_mut().enumerate() {
            if a.lock().await.get_id() == id {
                a.lock().await.set_event_emitter_on_characteristics(None);

                remove = Some(i);
                break;
            }
        }

        if let Some(i) = remove {
            self.accessories.remove(i);

            return Ok(());
        }

        Err(Error::AccessoryNotFound)
    }

    /// Reads the value of a characteristic.
    pub(crate) async fn read_characteristic(
        &self,
        aid: u64,
        iid: u64,
        meta: bool,
        perms: bool,
        hap_type: bool,
        ev: bool,
    ) -> Result<ReadResponseObject> {
        let mut result_object = ReadResponseObject {
            iid,
            aid,
            hap_type: None,
            format: None,
            perms: None,
            ev: None,
            value: None,
            unit: None,
            max_value: None,
            min_value: None,
            step_value: None,
            max_len: None,
            status: Some(0),
        };

        'l: for accessory in self.accessories.iter() {
            let mut a = accessory.lock().await;
            if a.get_id() == aid {
                for service in a.get_mut_services() {
                    for characteristic in service.get_mut_characteristics() {
                        if characteristic.get_id() == iid {
                            let characteristic_perms = characteristic.get_perms();
                            if characteristic_perms.contains(&Perm::PairedRead) {
                                let value = characteristic.get_value().await?;
                                result_object.value =
                                    Some(wire_value(&characteristic.get_format(), value));
                                if meta {
                                    result_object.format = Some(characteristic.get_format());
                                    result_object.unit = characteristic.get_unit();
                                    result_object.max_value = characteristic.get_max_value();
                                    result_object.min_value = characteristic.get_min_value();
                                    result_object.step_value = characteristic.get_step_value();
                                    result_object.max_len = characteristic.get_max_len();
                                }
                                if perms {
                                    result_object.perms = Some(characteristic_perms);
                                }
                                if hap_type {
                                    result_object.hap_type = Some(characteristic.get_type());
                                }
                                // Whether this connection subscribed is filled in by the caller.
                                if ev && characteristic.get_perms().contains(&Perm::Events) {
                                    result_object.ev = Some(false);
                                }
                            } else {
                                result_object.status = Some(Status::WriteOnlyCharacteristic as i32);
                            }
                            break 'l;
                        }
                    }
                }
            }
        }

        Ok(result_object)
    }

    /// Writes the value of a characteristic.
    /// Lets the characteristics of an accessory that gained a service report their changes.
    pub(crate) fn attach_events(&self, accessory: &mut dyn HapAccessory) {
        accessory.set_event_emitter_on_characteristics(Some(self.event_emitter.clone()));
    }

    /// Tells every accessory that a connection has ended.
    pub(crate) async fn connection_ended(&mut self, connection: u64) {
        for accessory in &self.accessories {
            let mut guard = accessory.lock().await;
            if let Some(done) = guard.connection_ended(connection) {
                done.await;
            };
        }
    }

    pub(crate) async fn write_characteristic(
        &mut self,
        write_object: WriteObject,
        event_subscriptions: &pointer::EventSubscriptions,
    ) -> Result<WriteResponseObject> {
        let mut result_object = WriteResponseObject {
            aid: write_object.aid,
            iid: write_object.iid,
            status: 0,
            value: None,
        };

        'l: for accessory in self.accessories.iter_mut() {
            let mut a = accessory.lock().await;
            if a.get_id() == write_object.aid {
                let mut written = false;
                's: for service in a.get_mut_services() {
                    for characteristic in service.get_mut_characteristics() {
                        if characteristic.get_id() == write_object.iid {
                            let characteristic_perms = characteristic.get_perms();
                            if let Some(ev) = write_object.ev {
                                if characteristic_perms.contains(&Perm::Events) {
                                    // The flag says whether to emit events at all. It is never cleared here, because other
                                    // connections may still be subscribed; each is sent only what it subscribed to.
                                    if ev {
                                        characteristic.set_event_notifications(Some(true));
                                    }
                                    let subscription = (write_object.aid, write_object.iid);
                                    let mut es = event_subscriptions.lock().await;
                                    let pos = es.iter().position(|&s| s == subscription);
                                    match (ev, pos) {
                                        (true, None) => {
                                            es.push(subscription);
                                        }
                                        (false, Some(p)) => {
                                            es.remove(p);
                                        }
                                        _ => {}
                                    }
                                } else {
                                    result_object.status = Status::NotificationNotSupported as i32;
                                }
                            }
                            if let Some(value) = write_object.value {
                                if characteristic_perms.contains(&Perm::PairedWrite) {
                                    match characteristic.set_value(value).await {
                                        Ok(()) => written = true,
                                        Err(
                                            Error::ValueBelowMinValue
                                            | Error::ValueAboveMaxValue
                                            | Error::ValueNotAllowed
                                            | Error::ValueTooLong
                                            | Error::InvalidValue(_),
                                        ) => {
                                            result_object.status =
                                                Status::InvalidValueInRequest as i32;
                                        }
                                        Err(e) => return Err(e),
                                    }
                                } else {
                                    result_object.status = Status::ReadOnlyCharacteristic as i32;
                                }
                            }
                            break 's;
                        }
                    }
                }
                // Tell the accessory, now that its characteristics are no longer borrowed.
                if written {
                    if let Some(done) =
                        a.written(write_object.iid, connection_id(event_subscriptions))
                    {
                        if let Err(e) = done.await {
                            error!("acting on a write failed: {}", e);
                            result_object.status = Status::ServiceCommunicationFailure as i32;
                        }
                    }
                }
                // Read after the accessory has acted, which is where it sets its answer.
                if written && result_object.status == 0 && write_object.r == Some(true) {
                    result_object.value = write_response(&mut **a, write_object.iid)?;
                }
                break 'l;
            }
        }

        Ok(result_object)
    }

    pub(crate) async fn as_serialized_json(&self) -> Result<Vec<u8>> {
        let mut accessory_values = Vec::new();
        for accessory in &self.accessories {
            let a = accessory.lock().await;
            accessory_values.push(serde_json::to_value(&*a)?);
        }

        let json = json!({ "accessories": accessory_values });

        // The list is not logged: it holds every value, a camera stream's keys among them.
        debug!("sending the list of {} accessories", self.accessories.len());

        Ok(serde_json::to_vec(&json)?)
    }
}

/// The stored value of a characteristic that permits a write response, as it is sent. No read callback runs.
fn write_response(accessory: &mut dyn HapAccessory, iid: u64) -> Result<Option<serde_json::Value>> {
    for service in accessory.get_mut_services() {
        for characteristic in service.get_mut_characteristics() {
            if characteristic.get_id() == iid {
                if !characteristic.get_perms().contains(&Perm::WriteResponse) {
                    return Ok(None);
                }
                return Ok(serde_json::to_value(&*characteristic)?
                    .get("value")
                    .cloned());
            }
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use crate::characteristic::{
        Format,
        supported_video_stream_configuration::SupportedVideoStreamConfigurationCharacteristic,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    use futures::FutureExt;
    use serde_json::json;

    use super::*;
    use crate::{
        accessory::{AccessoryInformation, lightbulb::LightbulbAccessory},
        characteristic::{HapCharacteristic, HapCharacteristicSetup},
        event::{Event, EventEmitter},
    };

    fn subscribe(iid: u64, ev: bool) -> WriteObject {
        serde_json::from_value(json!({ "aid": 1, "iid": iid, "ev": ev })).unwrap()
    }

    #[tokio::test]
    async fn one_controller_unsubscribing_keeps_events_for_the_others() {
        let events = Arc::new(AtomicUsize::new(0));
        let mut event_emitter = EventEmitter::new();
        let counter = events.clone();
        event_emitter.add_listener(Box::new(move |event| {
            if let Event::CharacteristicValueChanged { .. } = event {
                counter.fetch_add(1, Ordering::SeqCst);
            }
            async {}.boxed()
        }));
        let mut database = AccessoryDatabase::new(Arc::new(Mutex::new(event_emitter)));
        let lightbulb = LightbulbAccessory::new(1, AccessoryInformation::default()).unwrap();
        let iid = lightbulb.lightbulb.power_state.get_id();
        let accessory = database.add_accessory(Box::new(lightbulb)).unwrap();

        // each connection has its own list of subscriptions
        let (phone, hub) = (Arc::new(Mutex::new(vec![])), Arc::new(Mutex::new(vec![])));
        database
            .write_characteristic(subscribe(iid, true), &phone)
            .await
            .unwrap();
        database
            .write_characteristic(subscribe(iid, true), &hub)
            .await
            .unwrap();
        database
            .write_characteristic(subscribe(iid, false), &phone)
            .await
            .unwrap();
        assert_eq!(*hub.lock().await, [(1, iid)], "the hub is still subscribed");

        let mut accessory = accessory.lock().await;
        for service in accessory.get_mut_services() {
            for characteristic in service.get_mut_characteristics() {
                if characteristic.get_id() == iid {
                    characteristic.set_value(json!(true)).await.unwrap();
                }
            }
        }
        assert_eq!(events.load(Ordering::SeqCst), 1, "the hub gets no event");
    }

    /// A controller that writes outside the limits is told the value is invalid (#12).
    #[tokio::test]
    async fn a_write_outside_the_limits_is_an_invalid_value() {
        let mut database = AccessoryDatabase::new(Arc::new(Mutex::new(EventEmitter::new())));
        let lightbulb = LightbulbAccessory::new(1, AccessoryInformation::default()).unwrap();
        let iid = lightbulb.lightbulb.brightness.as_ref().unwrap().get_id();
        database.add_accessory(Box::new(lightbulb)).unwrap();
        let subscriptions = Arc::new(Mutex::new(vec![]));

        for value in [json!(101), json!(-1), json!("bright")] {
            let write = serde_json::from_value(json!({ "aid": 1, "iid": iid, "value": value }));
            let response = database
                .write_characteristic(write.unwrap(), &subscriptions)
                .await
                .unwrap();
            assert_eq!(
                response.status,
                Status::InvalidValueInRequest as i32,
                "{value}"
            );
        }
    }

    /// TLV8 and data travel as base64 text, both ways, and events carry it too (#115).
    #[tokio::test]
    async fn tlv8_values_travel_as_base64() {
        let event_emitter = Arc::new(Mutex::new(EventEmitter::new()));
        let events = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = events.clone();
        event_emitter
            .lock()
            .await
            .add_listener(Box::new(move |event| {
                if let Event::CharacteristicValueChanged { value, .. } = event {
                    seen.lock().unwrap().push(value.clone());
                }
                async {}.boxed()
            }));
        let mut camera = SupportedVideoStreamConfigurationCharacteristic::new(1, 1);
        camera.set_event_emitter(Some(event_emitter));
        camera.set_event_notifications(Some(true));

        // What the application sets is sent as base64, in the accessory list and in the event.
        HapCharacteristic::set_value(&mut camera, json!([1, 2, 3]))
            .await
            .unwrap();
        assert_eq!(
            serde_json::to_value(&camera).unwrap()["value"],
            json!("AQID")
        );
        assert_eq!(*events.lock().unwrap(), [json!("AQID")]);

        // What a controller writes is decoded, and the application sees bytes.
        HapCharacteristic::set_value(&mut camera, json!("BAUG"))
            .await
            .unwrap();
        assert_eq!(
            HapCharacteristic::get_value(&mut camera).await.unwrap(),
            json!([4, 5, 6])
        );

        assert!(matches!(
            HapCharacteristic::set_value(&mut camera, json!("not base64!")).await,
            Err(Error::InvalidValue(_))
        ));
        assert_eq!(wire_value(&Format::String, json!("AQID")), json!("AQID"));
    }
}
