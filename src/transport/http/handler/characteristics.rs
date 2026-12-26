use futures::future::{BoxFuture, FutureExt};
use hyper::{Response, StatusCode, Uri};
use log::error;
use std::collections::HashMap;
use url::form_urlencoded;

use crate::{
    Error, Result, pointer,
    transport::http::{
        CharacteristicResponseBody, ReadResponseObject, Status, WriteObject, WriteResponseObject,
        handler::JsonHandlerExt, json_response, status_response,
    },
    transport::http::{RequestBody, ResponseBody, read_body},
};

pub struct GetCharacteristics;

impl GetCharacteristics {
    pub fn new() -> Self {
        GetCharacteristics
    }
}

impl JsonHandlerExt for GetCharacteristics {
    fn handle(
        &mut self,
        uri: Uri,
        _: RequestBody,
        _: pointer::ControllerId,
        event_subscriptions: pointer::EventSubscriptions,
        _: pointer::Config,
        _: pointer::Storage,
        accessory_database: pointer::AccessoryDatabase,
        _: pointer::EventEmitter,
    ) -> BoxFuture<'_, Result<Response<ResponseBody>>> {
        async move {
            if let Some(query) = uri.query() {
                let mut resp_body = CharacteristicResponseBody::<ReadResponseObject> {
                    characteristics: Vec::new(),
                };
                let mut some_err = false;

                let mut queries: HashMap<String, String> = HashMap::new();
                for (key, val) in form_urlencoded::parse(query.as_bytes()) {
                    queries.insert(key.into(), val.into());
                }
                let (f_meta, f_perms, f_type, f_ev) = check_flags(&queries);
                let q_id = queries
                    .get("id")
                    .ok_or(Error::HttpStatus(StatusCode::BAD_REQUEST))?;
                let ids = q_id.split(',').collect::<Vec<&str>>();
                for id in ids {
                    let id_pair = id.split('.').collect::<Vec<&str>>();
                    if id_pair.len() != 2 {
                        return Err(Error::HttpStatus(StatusCode::BAD_REQUEST));
                    }
                    let aid = id_pair[0].parse::<u64>()?;
                    let iid = id_pair[1].parse::<u64>()?;

                    let res_object = match accessory_database
                        .lock()
                        .await
                        .read_characteristic(aid, iid, f_meta, f_perms, f_type, f_ev)
                        .await
                    {
                        Ok(mut res_object) => {
                            if res_object.status != Some(0) {
                                some_err = true;
                                res_object.value = None;
                            }
                            if res_object.ev.is_some() {
                                res_object.ev =
                                    Some(event_subscriptions.lock().await.contains(&(aid, iid)));
                            }
                            res_object
                        }
                        Err(e) => {
                            error!("error reading characteristic: {:?}", e);
                            some_err = true;
                            ReadResponseObject {
                                iid,
                                aid,
                                status: Some(Status::ServiceCommunicationFailure as i32),
                                ..Default::default()
                            }
                        }
                    };

                    resp_body.characteristics.push(res_object);
                }

                if some_err {
                    let res = serde_json::to_vec(&resp_body)?;
                    return json_response(res, StatusCode::MULTI_STATUS);
                }
                for ref mut r in &mut resp_body.characteristics {
                    r.status = None;
                }
                let res = serde_json::to_vec(&resp_body)?;

                json_response(res, StatusCode::OK)
            } else {
                status_response(StatusCode::BAD_REQUEST)
            }
        }
        .boxed()
    }
}

fn check_flags(flags: &HashMap<String, String>) -> (bool, bool, bool, bool) {
    let true_val = "1".to_string();
    (
        flags.get("meta") == Some(&true_val),
        flags.get("perms") == Some(&true_val),
        flags.get("type") == Some(&true_val),
        flags.get("ev") == Some(&true_val),
    )
}

pub struct UpdateCharacteristics;

impl UpdateCharacteristics {
    pub fn new() -> Self {
        UpdateCharacteristics {}
    }
}

impl JsonHandlerExt for UpdateCharacteristics {
    fn handle(
        &mut self,
        _: Uri,
        body: RequestBody,
        _: pointer::ControllerId,
        event_subscriptions: pointer::EventSubscriptions,
        _: pointer::Config,
        _: pointer::Storage,
        accessories: pointer::AccessoryDatabase,
        _: pointer::EventEmitter,
    ) -> BoxFuture<'_, Result<Response<ResponseBody>>> {
        async move {
            let body_bytes = read_body(body).await?;

            let write_body: CharacteristicResponseBody<WriteObject> =
                serde_json::from_slice(&body_bytes[..])?;
            let mut resp_body = CharacteristicResponseBody::<WriteResponseObject> {
                characteristics: Vec::new(),
            };
            let mut some_err = false;
            let mut all_err = true;
            let mut some_value = false;

            for c in write_body.characteristics {
                let iid = c.iid;
                let aid = c.aid;
                let res_object = match accessories
                    .lock()
                    .await
                    .write_characteristic(c, &event_subscriptions)
                    .await
                {
                    Ok(res_object) => {
                        if res_object.status != 0 {
                            some_err = true;
                        } else {
                            all_err = false;
                        }
                        some_value |= res_object.value.is_some();
                        res_object
                    }
                    Err(e) => {
                        error!("error updating characteristic: {:?}", e);
                        some_err = true;
                        WriteResponseObject {
                            iid,
                            aid,
                            status: Status::ServiceCommunicationFailure as i32,
                            value: None,
                        }
                    }
                };

                resp_body.characteristics.push(res_object);
            }

            if all_err {
                let res = serde_json::to_vec(&resp_body)?;
                json_response(res, StatusCode::BAD_REQUEST)
            } else if some_err || some_value {
                let res = serde_json::to_vec(&resp_body)?;
                json_response(res, StatusCode::MULTI_STATUS)
            } else {
                status_response(StatusCode::NO_CONTENT)
            }
        }
        .boxed()
    }
}

#[cfg(test)]
mod tests {
    use futures::lock::Mutex;
    use std::sync::{Arc, RwLock};

    use super::*;
    use http_body_util::StreamBody;
    use hyper::body::{Bytes, Frame};

    use crate::{
        Config,
        accessory::{AccessoryInformation, lightbulb::LightbulbAccessory},
        characteristic::{HapCharacteristic, Perm},
        event::EventEmitter,
        storage::{FileStorage, Storage, accessory_database::AccessoryDatabase},
        transport::http::{full_body, read_body, request_body},
    };

    /// hyper hands over a request body in pieces, for example one per encrypted frame.
    #[tokio::test]
    async fn a_body_in_several_pieces_is_read_completely() {
        let event_emitter = Arc::new(Mutex::new(EventEmitter::new()));
        let mut database = AccessoryDatabase::new(event_emitter.clone());
        let lightbulb = LightbulbAccessory::new(1, AccessoryInformation::default()).unwrap();
        let iid = lightbulb.lightbulb.power_state.get_id();
        database.add_accessory(Box::new(lightbulb)).unwrap();

        let dir = std::env::temp_dir().join(format!("hap-body-test-{}", std::process::id()));
        let storage: Box<dyn Storage> = Box::new(FileStorage::new(&dir).await.unwrap());
        let json = format!(r#"{{"characteristics":[{{"aid":1,"iid":{iid},"value":true}}]}}"#);
        let pieces: Vec<std::result::Result<Frame<Bytes>, hyper::Error>> = json
            .as_bytes()
            .chunks(20)
            .map(|piece| Ok(Frame::data(Bytes::copy_from_slice(piece))))
            .collect();
        let body = request_body(StreamBody::new(futures::stream::iter(pieces)));

        let response = UpdateCharacteristics::new()
            .handle(
                Uri::from_static("/characteristics"),
                body,
                Arc::new(RwLock::new(None)),
                Arc::new(Mutex::new(vec![])),
                Arc::new(Mutex::new(Config::default())),
                Arc::new(Mutex::new(storage)),
                Arc::new(Mutex::new(database)),
                event_emitter,
            )
            .await;
        std::fs::remove_dir_all(dir).ok();
        assert_eq!(response.unwrap().status(), StatusCode::NO_CONTENT);
    }

    /// Writes the power state of a lightbulb and returns the status and body of the answer.
    async fn write_power(perms: &[Perm], write: &str) -> (StatusCode, Vec<u8>) {
        let event_emitter = Arc::new(Mutex::new(EventEmitter::new()));
        let mut database = AccessoryDatabase::new(event_emitter.clone());
        let mut lightbulb = LightbulbAccessory::new(1, AccessoryInformation::default()).unwrap();
        let iid = lightbulb.lightbulb.power_state.get_id();
        HapCharacteristic::set_perms(&mut lightbulb.lightbulb.power_state, perms.to_vec());
        database.add_accessory(Box::new(lightbulb)).unwrap();

        let dir = std::env::temp_dir().join(format!("hap-write-test-{}", std::process::id()));
        let storage: Box<dyn Storage> = Box::new(FileStorage::new(&dir).await.unwrap());
        let json = format!(r#"{{"characteristics":[{{"aid":1,"iid":{iid},{write}}}]}}"#);
        let response = UpdateCharacteristics::new()
            .handle(
                Uri::from_static("/characteristics"),
                full_body(json),
                Arc::new(RwLock::new(None)),
                Arc::new(Mutex::new(vec![])),
                Arc::new(Mutex::new(Config::default())),
                Arc::new(Mutex::new(storage)),
                Arc::new(Mutex::new(database)),
                event_emitter,
            )
            .await
            .unwrap();
        let status = response.status();
        let body = read_body(response.into_body()).await.unwrap();
        (status, body.to_vec())
    }

    #[tokio::test]
    async fn a_write_that_asks_for_the_value_gets_it() {
        let perms = [Perm::PairedRead, Perm::PairedWrite, Perm::WriteResponse];

        let (status, body) = write_power(&perms, r#""value":true,"r":true"#).await;

        assert_eq!(status, StatusCode::MULTI_STATUS);
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["characteristics"][0]["status"], 0);
        assert_eq!(body["characteristics"][0]["value"], true);
    }

    #[tokio::test]
    async fn other_writes_are_answered_without_a_value() {
        let with = [Perm::PairedRead, Perm::PairedWrite, Perm::WriteResponse];
        let without = [Perm::PairedRead, Perm::PairedWrite];
        for (perms, write) in [
            (&with[..], r#""value":true"#),
            (&without[..], r#""value":true,"r":true"#),
        ] {
            let (status, body) = write_power(perms, write).await;
            assert_eq!(status, StatusCode::NO_CONTENT, "{write}");
            assert!(body.is_empty(), "{write}");
        }

        let (status, body) = write_power(&with, r#""value":7,"r":true"#).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(body["characteristics"][0].get("value"), None, "{body}");
    }

    /// A read with `ev=1` reports the subscription of the connection that asks (#26).
    #[tokio::test]
    async fn a_read_reports_the_subscription_of_its_connection() {
        let event_emitter = Arc::new(Mutex::new(EventEmitter::new()));
        let mut database = AccessoryDatabase::new(event_emitter.clone());
        let lightbulb = LightbulbAccessory::new(1, AccessoryInformation::default()).unwrap();
        let iid = lightbulb.lightbulb.power_state.get_id();
        database.add_accessory(Box::new(lightbulb)).unwrap();
        let database = Arc::new(Mutex::new(database));

        let dir = std::env::temp_dir().join(format!("hap-ev-test-{}", std::process::id()));
        let storage: Box<dyn Storage> = Box::new(FileStorage::new(&dir).await.unwrap());
        let storage = Arc::new(Mutex::new(storage));
        let uri: Uri = format!("/characteristics?id=1.{iid}&ev=1").parse().unwrap();

        for (subscriptions, expected) in [(vec![(1, iid)], true), (vec![], false)] {
            let response = GetCharacteristics::new()
                .handle(
                    uri.clone(),
                    full_body(Bytes::new()),
                    Arc::new(RwLock::new(None)),
                    Arc::new(Mutex::new(subscriptions)),
                    Arc::new(Mutex::new(Config::default())),
                    storage.clone(),
                    database.clone(),
                    event_emitter.clone(),
                )
                .await
                .unwrap();
            let body = read_body(response.into_body()).await.unwrap();
            let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(
                body["characteristics"][0]["ev"],
                serde_json::json!(expected),
                "{body}"
            );
        }
        std::fs::remove_dir_all(dir).ok();
    }
}
