use http_body_util::{BodyExt, Full, combinators::UnsyncBoxBody};
use hyper::{
    Response, StatusCode,
    body::{Body as HttpBody, Bytes},
    header::{CONTENT_LENGTH, CONTENT_TYPE},
};
use serde::{Deserialize, Serialize};

use crate::{
    Error, HapType, Result,
    characteristic::{Format, Perm, Unit},
};

mod handler;

pub(crate) mod server;

/// The body of a request, as the handlers receive it.
pub(crate) type RequestBody = UnsyncBoxBody<Bytes, hyper::Error>;

/// The body of a response, which is always complete when the response is made.
pub(crate) type ResponseBody = Full<Bytes>;

pub(crate) fn request_body<B>(body: B) -> RequestBody
where
    B: HttpBody<Data = Bytes, Error = hyper::Error> + Send + 'static,
{
    body.boxed_unsync()
}

/// All of a body, however many pieces it arrives in.
pub(crate) async fn read_body<B>(body: B) -> std::result::Result<Bytes, B::Error>
where
    B: HttpBody,
{
    Ok(body.collect().await?.to_bytes())
}

/// A request body that is all there.
#[cfg(test)]
pub(crate) fn full_body(body: impl Into<Bytes>) -> RequestBody {
    request_body(Full::new(body.into()).map_err(|never| match never {}))
}

#[allow(dead_code)]
#[derive(Debug)]
pub enum Status {
    Success = 0,
    InsufficientPrivileges = -70401,
    ServiceCommunicationFailure = -70402,
    ResourceBusy = -70403,
    ReadOnlyCharacteristic = -70404,
    WriteOnlyCharacteristic = -70405,
    NotificationNotSupported = -70406,
    OutOfResource = -70407,
    OperationTimedOut = -70408,
    ResourceDoesNotExist = -70409,
    InvalidValueInRequest = -70410,
}

#[derive(Debug)]
enum ContentType {
    PairingTLV8,
    HapJson,
}

impl ContentType {
    #[allow(clippy::inherent_to_string, clippy::wrong_self_convention)] // only used to build the request line
    pub fn to_string(self) -> String {
        match self {
            ContentType::PairingTLV8 => "application/pairing+tlv8".into(),
            ContentType::HapJson => "application/hap+json".into(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CharacteristicResponseBody<T> {
    characteristics: Vec<T>,
}

#[derive(Debug, Default, Serialize)]
pub struct ReadResponseObject {
    pub iid: u64,
    pub aid: u64,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub hap_type: Option<HapType>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<Format>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub perms: Option<Vec<Perm>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ev: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<Unit>,
    #[serde(rename = "maxValue", skip_serializing_if = "Option::is_none")]
    pub max_value: Option<serde_json::Value>,
    #[serde(rename = "minValue", skip_serializing_if = "Option::is_none")]
    pub min_value: Option<serde_json::Value>,
    #[serde(rename = "minStep", skip_serializing_if = "Option::is_none")]
    pub step_value: Option<serde_json::Value>,
    #[serde(rename = "maxLen", skip_serializing_if = "Option::is_none")]
    pub max_len: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<i32>,
}

//noinspection RsExternalLinter
#[derive(Debug, Deserialize)]
#[allow(dead_code)]
pub struct WriteObject {
    pub iid: u64,
    pub aid: u64,
    pub ev: Option<bool>,
    pub value: Option<serde_json::Value>,
    #[serde(rename = "authData")]
    pub auth_data: Option<String>,
    pub remote: Option<bool>,
    /// Asks for the value back, from a characteristic that permits a write response.
    pub r: Option<bool>,
}

#[derive(Debug, Serialize)]
pub struct WriteResponseObject {
    pub iid: u64,
    pub aid: u64,
    pub status: i32,
    /// The answer to a write that asked for one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
}

#[derive(Debug, Serialize)]
pub struct EventObject {
    pub iid: u64,
    pub aid: u64,
    pub value: serde_json::Value,
}

pub fn tlv_response(body: Vec<u8>, status: StatusCode) -> Result<Response<ResponseBody>> {
    response(body, status, ContentType::PairingTLV8)
}

pub fn json_response(body: Vec<u8>, status: StatusCode) -> Result<Response<ResponseBody>> {
    response(body, status, ContentType::HapJson)
}

pub fn status_response(status: StatusCode) -> Result<Response<ResponseBody>> {
    Response::builder()
        .status(status)
        .body(ResponseBody::default())
        .map_err(Error::from)
}

pub fn event_response(event_objects: Vec<EventObject>) -> Result<Vec<u8>> {
    let body = serde_json::to_string(&CharacteristicResponseBody {
        characteristics: event_objects,
    })?;
    let response = format!(
        "EVENT/1.0 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\n\r\n{}",
        ContentType::HapJson.to_string(),
        body.len(),
        body,
    );
    Ok(response.as_bytes().to_vec())
}

fn response(
    body: Vec<u8>,
    status: StatusCode,
    content_type: ContentType,
) -> Result<Response<ResponseBody>> {
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, content_type.to_string())
        .header(CONTENT_LENGTH, body.len() as u64)
        .body(ResponseBody::from(body))
        .map_err(Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_use_http_line_endings() {
        let event = EventObject {
            iid: 3,
            aid: 2,
            value: serde_json::json!(1),
        };
        let response = String::from_utf8(event_response(vec![event]).unwrap()).unwrap();
        let (head, body) = response
            .split_once("\r\n\r\n")
            .expect("no CRLF after the headers");
        let expected = format!(
            "EVENT/1.0 200 OK\r\nContent-Type: application/hap+json\r\nContent-Length: {}",
            body.len()
        );
        assert_eq!(head, expected);
    }
}
