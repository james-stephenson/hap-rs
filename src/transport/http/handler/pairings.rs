use futures::future::{BoxFuture, FutureExt};
use log::{debug, info};
use std::{ops::Deref, str};
use uuid::Uuid;

use crate::{
    event::Event,
    pairing::{Pairing, Permissions},
    pointer,
    tlv::{self, Type, Value},
    transport::http::handler::TlvHandlerExt,
    transport::http::{RequestBody, read_body},
};

pub struct Pairings;

impl Pairings {
    pub fn new() -> Pairings {
        Pairings
    }
}

#[derive(Debug, Clone)]
enum StepNumber {
    Unknown = 0,
    Res = 2,
}

#[derive(Debug, Clone)]
enum HandlerNumber {
    Add = 3,
    Remove = 4,
    List = 5,
}

pub enum HandlerType {
    Add {
        pairing_id: Vec<u8>,
        ltpk: Vec<u8>,
        permissions: Permissions,
    },
    Remove {
        pairing_id: Vec<u8>,
    },
    List,
}

impl TlvHandlerExt for Pairings {
    type ParseResult = HandlerType;
    type Result = tlv::Container;

    fn parse(&self, body: RequestBody) -> BoxFuture<'_, Result<HandlerType, tlv::ErrorContainer>> {
        async {
            let body_bytes = read_body(body).await.map_err(|_| {
                tlv::ErrorContainer::new(StepNumber::Unknown as u8, tlv::Error::Unknown)
            })?;

            debug!("received body: {:?}", &body_bytes[..]);

            let mut decoded = tlv::decode(&body_bytes[..])
                .map_err(|e| tlv::ErrorContainer::new(StepNumber::Unknown as u8, e))?;
            if decoded.get(&(Type::State as u8)) != Some(&vec![1]) {
                return Err(tlv::ErrorContainer::new(0, tlv::Error::Unknown));
            }
            match decoded.get(&(Type::Method as u8)) {
                Some(handler) => match handler.first().copied().unwrap_or_default() {
                    x if x == HandlerNumber::Add as u8 => {
                        let pairing_id = decoded.remove(&(Type::Identifier as u8)).ok_or(
                            tlv::ErrorContainer::new(StepNumber::Res as u8, tlv::Error::Unknown),
                        )?;
                        let ltpk = decoded.remove(&(Type::PublicKey as u8)).ok_or(
                            tlv::ErrorContainer::new(StepNumber::Res as u8, tlv::Error::Unknown),
                        )?;
                        let perms = decoded.remove(&(Type::Permissions as u8)).ok_or(
                            tlv::ErrorContainer::new(StepNumber::Res as u8, tlv::Error::Unknown),
                        )?;
                        let permissions =
                            Permissions::from_byte(perms.first().copied().unwrap_or(u8::MAX))
                                .map_err(|_| {
                                    tlv::ErrorContainer::new(
                                        StepNumber::Res as u8,
                                        tlv::Error::Unknown,
                                    )
                                })?;
                        Ok(HandlerType::Add {
                            pairing_id,
                            ltpk,
                            permissions,
                        })
                    }
                    x if x == HandlerNumber::Remove as u8 => {
                        let pairing_id = decoded.remove(&(Type::Identifier as u8)).ok_or(
                            tlv::ErrorContainer::new(StepNumber::Res as u8, tlv::Error::Unknown),
                        )?;
                        Ok(HandlerType::Remove { pairing_id })
                    }
                    x if x == HandlerNumber::List as u8 => Ok(HandlerType::List),
                    _ => Err(tlv::ErrorContainer::new(
                        StepNumber::Unknown as u8,
                        tlv::Error::Unknown,
                    )),
                },
                None => Err(tlv::ErrorContainer::new(
                    StepNumber::Unknown as u8,
                    tlv::Error::Unknown,
                )),
            }
        }
        .boxed()
    }

    fn handle(
        &mut self,
        handler: HandlerType,
        controller_id: pointer::ControllerId,
        config: pointer::Config,
        storage: pointer::Storage,
        event_emitter: pointer::EventEmitter,
    ) -> BoxFuture<'_, Result<tlv::Container, tlv::ErrorContainer>> {
        async move {
            match handler {
                HandlerType::Add {
                    pairing_id,
                    ltpk,
                    permissions,
                } => match handle_add(
                    controller_id,
                    config,
                    storage,
                    event_emitter,
                    pairing_id,
                    ltpk,
                    permissions,
                )
                .await
                {
                    Ok(res) => Ok(res),
                    Err(err) => Err(tlv::ErrorContainer::new(StepNumber::Res as u8, err)),
                },
                HandlerType::Remove { pairing_id } => {
                    match handle_remove(controller_id, storage, event_emitter, pairing_id).await {
                        Ok(res) => Ok(res),
                        Err(err) => Err(tlv::ErrorContainer::new(StepNumber::Res as u8, err)),
                    }
                }
                HandlerType::List => match handle_list(controller_id, storage).await {
                    Ok(res) => Ok(res),
                    Err(err) => Err(tlv::ErrorContainer::new(StepNumber::Res as u8, err)),
                },
            }
        }
        .boxed()
    }
}

async fn handle_add(
    controller_id: pointer::ControllerId,
    config: pointer::Config,
    storage: pointer::Storage,
    event_emitter: pointer::EventEmitter,
    pairing_id: Vec<u8>,
    ltpk: Vec<u8>,
    permissions: Permissions,
) -> Result<tlv::Container, tlv::Error> {
    info!("pairings M1: received add pairing request");

    check_admin(&controller_id, &storage).await?;

    let uuid_str = str::from_utf8(&pairing_id)?;
    let pairing_uuid = Uuid::parse_str(uuid_str)?;
    let ltpk: [u8; 32] = ltpk
        .as_slice()
        .try_into()
        .map_err(|_| tlv::Error::Unknown)?;

    let mut s = storage.lock().await;
    match s.load_pairing(&pairing_uuid).await {
        Ok(mut pairing) => {
            if ed25519_dalek::VerifyingKey::from_bytes(&pairing.public_key)?
                != ed25519_dalek::VerifyingKey::from_bytes(&ltpk)?
            {
                return Err(tlv::Error::Unknown);
            }
            pairing.permissions = permissions;
            s.save_pairing(&pairing).await?;

            drop(s);

            event_emitter
                .lock()
                .await
                .emit(&Event::ControllerPaired { id: pairing.id })
                .await;
        }
        Err(_) => {
            if let Some(max_peers) = config.lock().await.max_peers {
                if s.count_pairings().await? + 1 > max_peers {
                    return Err(tlv::Error::MaxPeers);
                }
            }

            let pairing = Pairing {
                id: pairing_uuid,
                permissions,
                public_key: ltpk,
            };
            s.save_pairing(&pairing).await?;

            drop(s);

            event_emitter
                .lock()
                .await
                .emit(&Event::ControllerPaired { id: pairing.id })
                .await;
        }
    }

    info!("pairings M2: sending add pairing response");

    Ok(vec![Value::State(StepNumber::Res as u8)])
}

async fn handle_remove(
    controller_id: pointer::ControllerId,
    storage: pointer::Storage,
    event_emitter: pointer::EventEmitter,
    pairing_id: Vec<u8>,
) -> Result<tlv::Container, tlv::Error> {
    info!("pairings M1: received remove pairing request");

    check_admin(&controller_id, &storage).await?;

    let uuid_str = str::from_utf8(&pairing_id)?;
    let pairing_uuid = Uuid::parse_str(uuid_str)?;
    storage.lock().await.delete_pairing(&pairing_uuid).await?;

    event_emitter
        .lock()
        .await
        .emit(&Event::ControllerUnpaired { id: pairing_uuid })
        .await;

    info!("pairings M2: sending remove pairing response");

    Ok(vec![Value::State(StepNumber::Res as u8)])
}

async fn handle_list(
    controller_id: pointer::ControllerId,
    storage: pointer::Storage,
) -> Result<tlv::Container, tlv::Error> {
    info!("pairings M1: received list pairings request");

    check_admin(&controller_id, &storage).await?;

    let pairings = storage.lock().await.list_pairings().await?;
    let mut list = vec![Value::State(StepNumber::Res as u8)];
    for (i, pairing) in pairings.iter().enumerate() {
        list.push(Value::Identifier(pairing.id.hyphenated().to_string()));
        list.push(Value::PublicKey(pairing.public_key.to_vec()));
        list.push(Value::Permissions(pairing.permissions.clone()));
        if i < pairings.len() {
            list.push(Value::Separator);
        }
    }

    info!("pairings M2: sending list pairings response");

    Ok(list)
}

async fn check_admin(
    controller_id: &pointer::ControllerId,
    storage: &pointer::Storage,
) -> Result<(), tlv::Error> {
    let controller_id: Uuid = controller_id
        .read()
        .unwrap()
        .deref()
        .ok_or(tlv::Error::Authentication)?;
    match storage.lock().await.load_pairing(&controller_id).await {
        Err(_) => Err(tlv::Error::Authentication),
        Ok(controller) => match controller.permissions {
            Permissions::Admin => Ok(()),
            _ => Err(tlv::Error::Authentication),
        },
    }
}
