use futures::future::{BoxFuture, FutureExt};
use hyper::{Response, StatusCode, Uri};
use log::info;

use crate::{
    Result, pointer,
    transport::http::{RequestBody, ResponseBody},
    transport::http::{handler::JsonHandlerExt, json_response},
};

pub struct Accessories;

impl Accessories {
    pub fn new() -> Accessories {
        Accessories
    }
}

impl JsonHandlerExt for Accessories {
    fn handle(
        &mut self,
        _: Uri,
        _: RequestBody,
        _: pointer::ControllerId,
        _: pointer::EventSubscriptions,
        _: pointer::Config,
        _: pointer::Storage,
        accessory_database: pointer::AccessoryDatabase,
        _: pointer::EventEmitter,
    ) -> BoxFuture<'_, Result<Response<ResponseBody>>> {
        info!("received list accessories request");
        async move {
            let resp_body = accessory_database.lock().await.as_serialized_json().await?;
            // let resp_body = serde_json::to_vec(&accessory_database)?;
            json_response(resp_body, StatusCode::OK)
        }
        .boxed()
    }
}
