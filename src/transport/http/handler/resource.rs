use futures::future::{BoxFuture, FutureExt};
use hyper::{Response, StatusCode, Uri, header};
use log::error;
use serde::Deserialize;
use serde_json::json;

use crate::{
    Result, pointer,
    transport::http::{RequestBody, ResponseBody, read_body},
    transport::http::{Status, handler::JsonHandlerExt, json_response},
};

/// The body of `POST /resource`.
#[derive(Deserialize)]
struct Request {
    #[serde(rename = "resource-type")]
    resource_type: String,
    #[serde(rename = "image-width")]
    width: u32,
    #[serde(rename = "image-height")]
    height: u32,
    /// Which camera, on a bridge.
    aid: Option<u64>,
}

pub struct Resource;

impl Resource {
    pub fn new() -> Resource {
        Resource
    }
}

fn refuse(code: StatusCode, status: Status) -> Result<Response<ResponseBody>> {
    let body = serde_json::to_vec(&json!({ "status": status as i32 }))?;
    json_response(body, code)
}

impl JsonHandlerExt for Resource {
    fn handle(
        &mut self,
        _: Uri,
        body: RequestBody,
        _: pointer::ControllerId,
        _: pointer::EventSubscriptions,
        _: pointer::Config,
        _: pointer::Storage,
        accessory_database: pointer::AccessoryDatabase,
        _: pointer::EventEmitter,
    ) -> BoxFuture<'_, Result<Response<ResponseBody>>> {
        async move {
            let body = read_body(body).await?;
            let request = match serde_json::from_slice::<Request>(&body) {
                Ok(request) if request.resource_type == "image" => request,
                _ => return refuse(StatusCode::BAD_REQUEST, Status::InvalidValueInRequest),
            };

            // Take the future and release the locks before waiting for the picture.
            let mut picture = None;
            for accessory in accessory_database.lock().await.accessories.iter() {
                let mut accessory = accessory.lock().await;
                if request.aid.is_none_or(|aid| aid == accessory.get_id()) {
                    picture = accessory.snapshot(request.width, request.height);
                    if picture.is_some() {
                        break;
                    }
                }
            }
            let Some(picture) = picture else {
                return refuse(StatusCode::NOT_FOUND, Status::ResourceDoesNotExist);
            };

            match picture.await {
                Ok(jpeg) => Ok(Response::builder()
                    .status(StatusCode::OK)
                    .header(header::CONTENT_TYPE, "image/jpeg")
                    .header(header::CONTENT_LENGTH, jpeg.len())
                    .body(ResponseBody::from(jpeg))?),
                Err(e) => {
                    error!("taking a snapshot failed: {}", e);
                    refuse(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Status::ServiceCommunicationFailure,
                    )
                }
            }
        }
        .boxed()
    }
}
