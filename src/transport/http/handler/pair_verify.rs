use chacha20poly1305::{
    ChaCha20Poly1305,
    aead::{AeadInPlace, KeyInit},
};
use futures::{
    channel::oneshot,
    future::{BoxFuture, FutureExt},
};
use generic_array::GenericArray;
use log::{debug, info};
use signature::{Signer, Verifier};
use std::{io, str};
use uuid::Uuid;
use x25519_dalek::{EphemeralSecret, PublicKey};

use crate::{
    Error, pointer,
    tlv::{self, Encodable, Type, Value},
    transport::http::{RequestBody, read_body},
    transport::{hkdf_extract_and_expand, http::handler::TlvHandlerExt, tcp},
};

struct Session {
    b_pub: PublicKey,
    a_pub: PublicKey,
    shared_secret: [u8; 32],
    session_key: [u8; 32],
}

pub struct PairVerify {
    session: Option<Session>,
    session_sender: Option<oneshot::Sender<tcp::Session>>,
}

impl PairVerify {
    pub fn new(session_sender: oneshot::Sender<tcp::Session>) -> PairVerify {
        PairVerify {
            session: None,
            session_sender: Some(session_sender),
        }
    }
}

#[derive(Debug, Clone)]
enum StepNumber {
    Unknown = 0,
    StartReq = 1,
    StartRes = 2,
    FinishReq = 3,
    FinishRes = 4,
}

#[derive(Debug, Clone)]
pub enum Step {
    Start { a_pub: Vec<u8> },
    Finish { data: Vec<u8> },
}

impl TlvHandlerExt for PairVerify {
    type ParseResult = Step;
    type Result = tlv::Container;

    fn parse(&self, body: RequestBody) -> BoxFuture<'_, Result<Step, tlv::ErrorContainer>> {
        async {
            let body_bytes = read_body(body).await.map_err(|_| {
                tlv::ErrorContainer::new(StepNumber::Unknown as u8, tlv::Error::Unknown)
            })?;

            debug!("received body: {:?}", &body_bytes[..]);

            let mut decoded = tlv::decode(&body_bytes[..])
                .map_err(|e| tlv::ErrorContainer::new(StepNumber::Unknown as u8, e))?;
            match decoded.get(&(Type::State as u8)) {
                Some(method) => match method.first().copied().unwrap_or_default() {
                    x if x == StepNumber::StartReq as u8 => {
                        let a_pub = decoded.remove(&(Type::PublicKey as u8)).ok_or(
                            tlv::ErrorContainer::new(
                                StepNumber::StartRes as u8,
                                tlv::Error::Unknown,
                            ),
                        )?;
                        Ok(Step::Start { a_pub })
                    }
                    x if x == StepNumber::FinishReq as u8 => {
                        let data = decoded.remove(&(Type::EncryptedData as u8)).ok_or(
                            tlv::ErrorContainer::new(
                                StepNumber::FinishRes as u8,
                                tlv::Error::Unknown,
                            ),
                        )?;
                        Ok(Step::Finish { data })
                    }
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
        step: Step,
        _: pointer::ControllerId,
        config: pointer::Config,
        storage: pointer::Storage,
        _: pointer::EventEmitter,
    ) -> BoxFuture<'_, Result<tlv::Container, tlv::ErrorContainer>> {
        async move {
            match step {
                Step::Start { a_pub } => match handle_start(self, config, a_pub).await {
                    Ok(res) => Ok(res),
                    Err(err) => Err(tlv::ErrorContainer::new(StepNumber::StartRes as u8, err)),
                },
                Step::Finish { data } => match handle_finish(self, storage, &data).await {
                    Ok(res) => Ok(res),
                    Err(err) => Err(tlv::ErrorContainer::new(StepNumber::FinishRes as u8, err)),
                },
            }
        }
        .boxed()
    }
}

async fn handle_start(
    handler: &mut PairVerify,
    config: pointer::Config,
    a_pub_bytes: Vec<u8>,
) -> Result<tlv::Container, tlv::Error> {
    info!("pair verify M1: received verify start request");

    let a_pub: [u8; 32] = a_pub_bytes
        .as_slice()
        .try_into()
        .map_err(|_| tlv::Error::Unknown)?;
    let a_pub = PublicKey::from(a_pub);

    let csprng = chacha20poly1305::aead::OsRng {};
    let b = EphemeralSecret::random_from_rng(csprng);
    let b_pub = PublicKey::from(&b);
    let shared_secret = b.diffie_hellman(&a_pub);

    let config = config.lock().await;
    let device_id = config.device_id.to_string();

    let mut accessory_info: Vec<u8> = Vec::new();
    accessory_info.extend(b_pub.as_bytes());
    accessory_info.extend(device_id.as_bytes());
    accessory_info.extend(a_pub.as_bytes());
    let accessory_signature = config.device_ed25519_keypair.sign(&accessory_info);

    drop(config);

    let encoded_sub_tlv = vec![
        Value::Identifier(device_id),
        Value::Signature(accessory_signature.to_bytes().to_vec()),
    ]
    .encode();

    let session_key = hkdf_extract_and_expand(
        b"Pair-Verify-Encrypt-Salt",
        shared_secret.as_bytes(),
        b"Pair-Verify-Encrypt-Info",
    )?;

    handler.session = Some(Session {
        b_pub,
        a_pub,
        shared_secret: *shared_secret.as_bytes(),
        session_key,
    });

    let mut nonce = vec![0; 4];
    nonce.extend(b"PV-Msg02");

    let aead = ChaCha20Poly1305::new(GenericArray::from_slice(&session_key).as_0_14());

    let mut encrypted_data = Vec::new();
    encrypted_data.extend_from_slice(&encoded_sub_tlv);
    let auth_tag = aead.encrypt_in_place_detached(
        GenericArray::from_slice(&nonce).as_0_14(),
        &[],
        &mut encrypted_data,
    )?;
    encrypted_data.extend(&auth_tag);

    info!("pair verify M2: sending verify start response");

    Ok(vec![
        Value::State(StepNumber::StartRes as u8),
        Value::PublicKey(b_pub.as_bytes().to_vec()),
        Value::EncryptedData(encrypted_data),
    ])
}

async fn handle_finish(
    handler: &mut PairVerify,
    storage: pointer::Storage,
    data: &[u8],
) -> Result<tlv::Container, tlv::Error> {
    info!("pair verify M3: received verify finish request");

    match handler.session {
        None => Err(tlv::Error::Unknown),
        Some(ref mut session) => {
            let (encrypted_data, auth_tag) =
                data.split_last_chunk::<16>().ok_or(tlv::Error::Unknown)?;
            let encrypted_data = encrypted_data.to_vec();

            let mut nonce = vec![0; 4];
            nonce.extend(b"PV-Msg03");

            let aead =
                ChaCha20Poly1305::new(GenericArray::from_slice(&session.session_key).as_0_14());

            let mut decrypted_data = Vec::new();
            decrypted_data.extend_from_slice(&encrypted_data);
            aead.decrypt_in_place_detached(
                GenericArray::from_slice(&nonce).as_0_14(),
                &[],
                &mut decrypted_data,
                GenericArray::from_slice(auth_tag).as_0_14(),
            )?;

            let sub_tlv = tlv::decode(&decrypted_data)?;
            debug!("received sub-TLV: {:?}", sub_tlv);
            let device_pairing_id = sub_tlv
                .get(&(Type::Identifier as u8))
                .ok_or(tlv::Error::Unknown)?;
            debug!("raw device pairing ID: {:?}", device_pairing_id);

            let sig = sub_tlv
                .get(&(Type::Signature as u8))
                .ok_or(tlv::Error::Unknown)?
                .as_slice();
            let device_signature = ed25519_dalek::Signature::from_slice(sig)?;
            debug!("device signature: {:?}", device_signature);

            let uuid_str = str::from_utf8(device_pairing_id)?;
            let pairing_uuid = Uuid::parse_str(uuid_str)?;
            debug!("device pairing UUID: {:?}", pairing_uuid);
            let pairing = match storage.lock().await.load_pairing(&pairing_uuid).await {
                Ok(pairing) => pairing,
                // No stored pairing: the controller has to pair. Other storage faults are logged by the conversion.
                Err(Error::Io(err)) if err.kind() == io::ErrorKind::NotFound => {
                    info!("pair verify M3: controller {pairing_uuid} is not paired");
                    return Err(tlv::Error::Authentication);
                }
                Err(err) => return Err(err.into()),
            };
            debug!("loaded pairing: {:?}", pairing);

            let mut device_info: Vec<u8> = Vec::new();
            device_info.extend(session.a_pub.as_bytes());
            device_info.extend(device_pairing_id);
            device_info.extend(session.b_pub.as_bytes());

            if ed25519_dalek::VerifyingKey::from_bytes(&pairing.public_key)?
                .verify(&device_info, &device_signature)
                .is_err()
            {
                return Err(tlv::Error::Authentication);
            }

            if let Some(sender) = handler.session_sender.take() {
                let encrypted_session = tcp::Session {
                    controller_id: pairing_uuid,
                    shared_secret: session.shared_secret,
                };
                let _session = sender.send(encrypted_session);
            } else {
                return Err(tlv::Error::Unknown);
            }

            info!("pair verify M4: sending verify finish response");

            Ok(vec![Value::State(StepNumber::FinishRes as u8)])
        }
    }
}
