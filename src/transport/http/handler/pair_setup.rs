use chacha20poly1305::{
    ChaCha20Poly1305,
    aead::{AeadInOut, KeyInit},
};
use futures::future::{BoxFuture, FutureExt};
use log::{debug, info};
use rand::{TryRng, rngs::SysRng};
use sha2::{Sha512, digest::Digest};
use signature::Signer;
use srp::{
    AuthError as SrpAuthError, ClientG3072, Group, ServerG3072,
    bigint::{BoxedUint, Resize, modular::BoxedMontyForm},
    groups::G3072,
    utils::compute_u,
};
use std::{
    str,
    sync::{Arc, Weak},
};
use uuid::Uuid;

use crate::{
    event::Event,
    pairing::{Pairing, Permissions},
    pointer,
    tlv::{self, Encodable, Type, Value},
    transport::http::{RequestBody, read_body},
    transport::{hkdf_extract_and_expand, http::handler::TlvHandlerExt},
};

struct Session {
    salt: [u8; 16],
    verifier: Vec<u8>,
    b: [u8; 64],
    b_pub: Vec<u8>,
    shared_secret: Option<Vec<u8>>,
}

/// What the pair setups of all connections share.
#[derive(Clone, Default)]
pub struct SharedPairSetup(Arc<std::sync::Mutex<SharedState>>);

#[derive(Default)]
struct SharedState {
    /// Points at the token of the one connection whose setup is in progress. The connection drops the token when its
    /// setup ends, and with itself when it closes.
    holder: Weak<()>,
    /// Failed proofs since the last successful one, over all connections.
    failed_proofs: u32,
}

/// How many wrong proofs of the setup code an accessory takes before it refuses pair setup.
const MAX_FAILED_PROOFS: u32 = 100;

impl SharedPairSetup {
    /// Claims the setup for a connection, unless another connection holds it.
    fn claim(&self, token: &mut Option<Arc<()>>) -> bool {
        let mut state = self.0.lock().expect("locking the shared pair setup state");
        if let Some(holder) = state.holder.upgrade() {
            return token
                .as_ref()
                .is_some_and(|token| Arc::ptr_eq(token, &holder));
        }
        let new = Arc::new(());
        state.holder = Arc::downgrade(&new);
        *token = Some(new);
        true
    }

    fn too_many_failures(&self) -> bool {
        let state = self.0.lock().expect("locking the shared pair setup state");
        state.failed_proofs >= MAX_FAILED_PROOFS
    }

    fn record_proof(&self, correct: bool) {
        let mut state = self.0.lock().expect("locking the shared pair setup state");
        state.failed_proofs = if correct {
            0
        } else {
            state.failed_proofs.saturating_add(1)
        };
    }
}

pub struct PairSetup {
    session: Option<Session>,
    shared: SharedPairSetup,
    token: Option<Arc<()>>,
}

impl PairSetup {
    pub fn new(shared: SharedPairSetup) -> PairSetup {
        PairSetup {
            session: None,
            shared,
            token: None,
        }
    }
}

#[derive(Debug, Clone)]
enum StepNumber {
    Unknown = 0,
    SrpStartRequest = 1,
    SrpStartResponse = 2,
    SrpVerifyRequest = 3,
    SrpVerifyResponse = 4,
    ExchangeRequest = 5,
    ExchangeResponse = 6,
}

#[derive(Debug, Clone)]
pub enum Step {
    Start,
    Verify { a_pub: Vec<u8>, a_proof: Vec<u8> },
    Exchange { data: Vec<u8> },
}

impl TlvHandlerExt for PairSetup {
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
                    x if x == StepNumber::SrpStartRequest as u8 => Ok(Step::Start),
                    x if x == StepNumber::SrpVerifyRequest as u8 => {
                        let a_pub = decoded.remove(&(Type::PublicKey as u8)).ok_or(
                            tlv::ErrorContainer::new(
                                StepNumber::SrpVerifyResponse as u8,
                                tlv::Error::Unknown,
                            ),
                        )?;
                        let a_proof = decoded.remove(&(Type::Proof as u8)).ok_or(
                            tlv::ErrorContainer::new(
                                StepNumber::SrpVerifyResponse as u8,
                                tlv::Error::Unknown,
                            ),
                        )?;
                        Ok(Step::Verify { a_pub, a_proof })
                    }
                    x if x == StepNumber::ExchangeRequest as u8 => {
                        let data = decoded.remove(&(Type::EncryptedData as u8)).ok_or(
                            tlv::ErrorContainer::new(
                                StepNumber::ExchangeResponse as u8,
                                tlv::Error::Unknown,
                            ),
                        )?;
                        Ok(Step::Exchange { data })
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
        event_emitter: pointer::EventEmitter,
    ) -> BoxFuture<'_, Result<tlv::Container, tlv::ErrorContainer>> {
        async move {
            let is_last = matches!(step, Step::Exchange { .. });
            let result = match step {
                Step::Start => handle_start(self, config, storage)
                    .await
                    .map_err(|err| (StepNumber::SrpStartResponse, err)),
                Step::Verify { a_pub, a_proof } => {
                    // Only a proof for a setup this connection started is a guess at the code.
                    let guess = self.session.is_some();
                    let result = handle_verify(self, &a_pub, &a_proof).await;
                    if guess {
                        self.shared.record_proof(result.is_ok());
                    }
                    result.map_err(|err| (StepNumber::SrpVerifyResponse, err))
                }
                Step::Exchange { data } => {
                    handle_exchange(self, config, storage, event_emitter, &data)
                        .await
                        .map_err(|err| (StepNumber::ExchangeResponse, err))
                }
            }
            .map_err(|(step, err)| tlv::ErrorContainer::new(step as u8, err));
            // The setup is over once it has succeeded or failed: let another connection start one. A refused M1 has no
            // session of this connection to end.
            if is_last || result.is_err() {
                self.session = None;
                self.token = None;
            }
            result
        }
        .boxed()
    }
}

async fn handle_start(
    handler: &mut PairSetup,
    config: pointer::Config,
    storage: pointer::Storage,
) -> Result<tlv::Container, tlv::Error> {
    info!("pair setup M1: received SRP start request");

    // Only an unpaired accessory accepts pair setup; further controllers are added over `/pairings`.
    if storage.lock().await.count_pairings().await? > 0 {
        return Err(tlv::Error::Unavailable);
    }

    if handler.shared.too_many_failures() {
        return Err(tlv::Error::MaxTries);
    }

    if !handler.shared.claim(&mut handler.token) {
        return Err(tlv::Error::Busy);
    }

    let mut salt = [0; 16]; // s
    let mut b = [0; 64];
    SysRng
        .try_fill_bytes(&mut salt)
        .expect("SysRng failed to fill bytes");
    SysRng.try_fill_bytes(&mut b).expect("SysRng err");

    // TODO - respect pairing flags (specification p. 35 - 7.) for split pair setup

    let pin = config.lock().await.pin.to_string();
    // v = g^x, where x = H(s | H(I | ":" | P))
    let verifier =
        ClientG3072::<Sha512>::new().compute_verifier(b"Pair-Setup", pin.as_bytes(), &salt);
    // B = k*v + g^b
    let b_pub = ServerG3072::<Sha512>::new().compute_public_ephemeral(&b, &verifier);

    handler.session = Some(Session {
        salt,
        verifier,
        b,
        b_pub: b_pub.clone(),
        shared_secret: None,
    });

    info!("pair setup M2: sending SRP start response");

    Ok(vec![
        Value::State(StepNumber::SrpStartResponse as u8),
        Value::PublicKey(b_pub),
        Value::Salt(salt),
    ])
}

async fn handle_verify(
    handler: &mut PairSetup,
    a_pub: &[u8],
    a_proof: &[u8],
) -> Result<tlv::Container, tlv::Error> {
    info!("pair setup M3: received SRP verify request");

    match handler.session {
        None => Err(tlv::Error::Unknown),
        Some(ref mut session) => {
            let shared_secret = compute_shared_secret::<Sha512>(
                &session.b,
                &session.verifier,
                a_pub,
                &G3072::generator(),
            )?;

            let b_proof = verify_client_proof::<Sha512>(
                &session.b_pub,
                a_pub,
                a_proof,
                &session.salt,
                &shared_secret,
                &G3072::generator(),
            )?;

            session.shared_secret = Some(shared_secret);

            info!("pair setup M4: sending SRP verify response");

            Ok(vec![
                Value::State(StepNumber::SrpVerifyResponse as u8),
                Value::Proof(b_proof),
            ])
        }
    }
}

async fn handle_exchange(
    handler: &mut PairSetup,
    config: pointer::Config,
    storage: pointer::Storage,
    event_emitter: pointer::EventEmitter,
    data: &[u8],
) -> Result<tlv::Container, tlv::Error> {
    info!("pair setup M5: received exchange request");

    match handler.session {
        None => Err(tlv::Error::Unknown),
        Some(ref mut session) => match session.shared_secret {
            None => Err(tlv::Error::Unknown),
            Some(ref shared_secret) => {
                let (encrypted_data, auth_tag) =
                    data.split_last_chunk::<16>().ok_or(tlv::Error::Unknown)?;
                let encrypted_data = encrypted_data.to_vec();

                let encryption_key = hkdf_extract_and_expand(
                    b"Pair-Setup-Encrypt-Salt",
                    shared_secret,
                    b"Pair-Setup-Encrypt-Info",
                )?;

                let mut nonce = vec![0; 4];
                nonce.extend(b"PS-Msg05");

                let aead = ChaCha20Poly1305::new(encryption_key.as_slice().try_into().unwrap());

                let mut decrypted_data = Vec::new();
                decrypted_data.extend_from_slice(&encrypted_data);
                aead.decrypt_inout_detached(
                    nonce.as_slice().try_into().unwrap(),
                    &[],
                    decrypted_data.as_mut_slice().into(),
                    auth_tag.into(),
                )?;

                let sub_tlv = tlv::decode(&decrypted_data)?;
                let device_pairing_id = sub_tlv
                    .get(&(Type::Identifier as u8))
                    .ok_or(tlv::Error::Unknown)?;
                let pub_key: [u8; 32] = sub_tlv
                    .get(&(Type::PublicKey as u8))
                    .ok_or(tlv::Error::Unknown)?
                    .as_slice()
                    .try_into()
                    .map_err(|_| tlv::Error::Unknown)?;
                let sig = sub_tlv
                    .get(&(Type::Signature as u8))
                    .ok_or(tlv::Error::Unknown)?
                    .as_slice();

                let device_ltpk = ed25519_dalek::VerifyingKey::from_bytes(&pub_key)?;
                let device_signature = ed25519_dalek::Signature::from_slice(sig)?;

                let device_x = hkdf_extract_and_expand(
                    b"Pair-Setup-Controller-Sign-Salt",
                    shared_secret,
                    b"Pair-Setup-Controller-Sign-Info",
                )?;

                let mut device_info: Vec<u8> = Vec::new();
                device_info.extend(&device_x);
                device_info.extend(device_pairing_id);
                device_info.extend(device_ltpk.as_bytes());

                if device_ltpk
                    .verify_strict(&device_info, &device_signature)
                    .is_err()
                {
                    return Err(tlv::Error::Authentication);
                }

                let uuid_str = str::from_utf8(device_pairing_id)?;
                let pairing_uuid = Uuid::parse_str(uuid_str)?;
                let mut pairing_ltpk = [0; 32];
                pairing_ltpk[..32].copy_from_slice(&device_ltpk.as_bytes()[..32]);

                if let Some(max_peers) = config.lock().await.max_peers {
                    if storage.lock().await.count_pairings().await? + 1 > max_peers {
                        return Err(tlv::Error::MaxPeers);
                    }
                }

                let pairing =
                    Pairing::new(pairing_uuid, Permissions::Admin, device_ltpk.to_bytes());
                storage.lock().await.save_pairing(&pairing).await?;

                debug!("pairing: {:?}", pairing);

                let accessory_x = hkdf_extract_and_expand(
                    b"Pair-Setup-Accessory-Sign-Salt",
                    shared_secret,
                    b"Pair-Setup-Accessory-Sign-Info",
                )?;

                let config = config.lock().await;
                let device_id = config.device_id.to_string();

                let mut accessory_info: Vec<u8> = Vec::new();
                accessory_info.extend(&accessory_x);
                accessory_info.extend(device_id.as_bytes());
                accessory_info.extend(config.device_ed25519_keypair.verifying_key().as_bytes());
                let accessory_signature = config
                    .device_ed25519_keypair
                    .sign(accessory_info.as_slice());

                let encoded_sub_tlv = vec![
                    Value::Identifier(device_id),
                    Value::PublicKey(
                        config
                            .device_ed25519_keypair
                            .verifying_key()
                            .as_bytes()
                            .to_vec(),
                    ),
                    Value::Signature(accessory_signature.to_bytes().to_vec()),
                ]
                .encode();

                drop(config);

                let mut nonce = vec![0; 4];
                nonce.extend(b"PS-Msg06");

                let mut encrypted_data = Vec::new();
                encrypted_data.extend_from_slice(&encoded_sub_tlv);
                let auth_tag = aead.encrypt_inout_detached(
                    nonce.as_slice().try_into().unwrap(),
                    &[],
                    encrypted_data.as_mut_slice().into(),
                )?;
                encrypted_data.extend(&auth_tag);

                event_emitter
                    .lock()
                    .await
                    .emit(&Event::ControllerPaired { id: pairing.id })
                    .await;

                info!("pair setup M6: sending exchange response");

                Ok(vec![
                    Value::State(StepNumber::ExchangeResponse as u8),
                    Value::EncryptedData(encrypted_data),
                ])
            }
        },
    }
}

/// Computes the SRP session key K = H(S), where S = (A * v^u)^b % N and u = H(A | B).
///
/// `srp` 0.6 returns the raw premaster secret S from `SrpServer::process_reply` and checks a
/// simplified client proof M1 = H(A | B | S), neither of which matches HAP. HAP needs K = H(S)
/// and the RFC 5054 proof, so the key is derived here and the proof is checked by
/// `verify_client_proof`. The result matches `srp` 0.5's `SrpServer::get_key`.
fn compute_shared_secret<D: Digest>(
    b: &[u8],
    verifier: &[u8],
    a_pub: &[u8],
    group: &BoxedMontyForm,
) -> Result<Vec<u8>, SrpAuthError> {
    let a_pub = BoxedUint::from_be_slice_vartime(a_pub);
    let n = group.params().modulus().as_nz_ref();
    // Safeguard against a malicious A
    if (a_pub.clone().resize(n.bits_precision()) % n)
        .is_zero()
        .into()
    {
        return Err(SrpAuthError::IllegalParameter { name: "a_pub" });
    }

    let server = ServerG3072::<D>::new();
    let b_pub = server.compute_public_ephemeral(b, verifier);
    let u = compute_u::<D>(&a_pub.to_be_bytes_trimmed_vartime(), &b_pub);
    let premaster_secret = server.compute_premaster_secret(
        &a_pub,
        &BoxedUint::from_be_slice_vartime(verifier),
        &u,
        &BoxedUint::from_be_slice_vartime(b),
    );

    Ok(D::digest(premaster_secret.to_be_bytes_trimmed_vartime()).to_vec())
}

fn verify_client_proof<D: Digest>(
    b_pub: &[u8],
    a_pub: &[u8],
    a_proof: &[u8],
    salt: &[u8],
    key: &[u8],
    group: &BoxedMontyForm,
) -> Result<Vec<u8>, tlv::Error> {
    let n_bytes = group.params().modulus().to_be_bytes();
    let g_bytes = group.retrieve().to_be_bytes_trimmed_vartime();
    let mut dhn = D::new();
    dhn.update(&n_bytes);
    let hn = dhn.finalize();

    let mut dhg = D::new();
    dhg.update(&g_bytes);
    let hg = dhg.finalize();

    let hng: Vec<u8> = hn.iter().zip(hg.iter()).map(|(a, b)| a ^ b).collect();

    let mut dhi = D::new();
    dhi.update(b"Pair-Setup");
    let hi = dhi.finalize();

    let mut d = D::new();
    // M = H(H(N) xor H(g), H(I), s, A, B, K)
    d.update(&hng);
    d.update(&hi);
    d.update(salt);
    d.update(a_pub);
    d.update(b_pub);
    d.update(key);

    if a_proof == &d.finalize()[..] {
        // H(A, M, K)
        let mut d = D::new();
        d.update(a_pub);
        d.update(a_proof);
        d.update(key);
        Ok(d.finalize().to_vec())
    } else {
        Err(tlv::Error::Authentication)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_verify_client_proof() {
        let b_pub = [
            66, 254, 195, 54, 248, 36, 231, 56, 186, 118, 54, 42, 5, 66, 113, 73, 150, 54, 54, 156,
            16, 76, 252, 50, 206, 135, 204, 173, 159, 174, 68, 125, 23, 251, 75, 215, 136, 102,
            165, 73, 107, 249, 205, 158, 32, 192, 157, 134, 17, 70, 51, 225, 74, 3, 195, 74, 124,
            137, 26, 48, 245, 253, 212, 197, 29, 141, 12, 5, 36, 191, 77, 203, 137, 72, 27, 38,
            231, 136, 43, 60, 134, 137, 192, 134, 218, 13, 90, 232, 166, 245, 168, 29, 34, 91, 121,
            185, 82, 144, 146, 215, 6, 120, 204, 126, 217, 146, 135, 243, 55, 1, 99, 159, 192, 53,
            80, 103, 19, 87, 253, 193, 104, 98, 228, 167, 138, 214, 84, 135, 232, 225, 185, 158,
            114, 48, 228, 110, 137, 109, 32, 21, 227, 177, 18, 241, 240, 240, 125, 115, 135, 46,
            249, 172, 206, 170, 41, 76, 169, 163, 62, 77, 94, 51, 116, 69, 188, 218, 171, 90, 171,
            128, 163, 84, 233, 52, 134, 77, 70, 130, 207, 84, 55, 218, 155, 199, 67, 214, 10, 25,
            142, 134, 34, 65, 43, 52, 113, 92, 234, 213, 101, 32, 12, 34, 87, 31, 82, 132, 175,
            144, 116, 36, 47, 119, 221, 46, 103, 44, 80, 74, 201, 196, 249, 230, 127, 123, 80, 118,
            216, 163, 249, 186, 218, 184, 181, 144, 72, 187, 101, 164, 150, 209, 45, 247, 70, 184,
            92, 155, 146, 175, 162, 54, 95, 155, 174, 116, 38, 190, 166, 137, 133, 51, 253, 21,
            169, 129, 167, 61, 102, 49, 115, 24, 245, 130, 171, 6, 196, 177, 44, 49, 149, 39, 239,
            142, 253, 49, 123, 226, 140, 40, 43, 193, 131, 20, 30, 17, 57, 252, 1, 68, 55, 1, 227,
            226, 24, 73, 204, 237, 230, 2, 81, 203, 54, 204, 157, 174, 22, 134, 126, 132, 106, 66,
            115, 27, 189, 157, 131, 173, 205, 36, 140, 160, 183, 171, 62, 97, 7, 73, 93, 114, 199,
            50, 192, 22, 56, 132, 172, 61, 208, 84, 102, 85, 60, 216, 170, 249, 29, 66, 158, 48,
            221, 78, 166, 50, 20, 203, 99, 206, 6, 112, 163, 194, 43, 165, 176, 193, 62, 157, 184,
            57, 235, 221, 175, 46, 7, 152,
        ];
        let a_pub = [
            21, 187, 129, 247, 180, 115, 7, 3, 46, 219, 190, 0, 89, 8, 126, 225, 37, 159, 98, 137,
            226, 202, 13, 228, 31, 55, 17, 244, 180, 120, 159, 97, 141, 126, 131, 219, 227, 64, 81,
            24, 99, 206, 12, 218, 27, 95, 43, 216, 151, 228, 46, 89, 133, 153, 100, 55, 134, 206,
            65, 165, 244, 228, 121, 88, 78, 54, 19, 220, 48, 86, 150, 92, 21, 168, 219, 226, 214,
            254, 33, 26, 135, 134, 247, 49, 58, 114, 245, 76, 67, 182, 223, 191, 93, 1, 131, 58,
            76, 62, 49, 123, 11, 10, 164, 221, 249, 114, 77, 154, 179, 95, 207, 127, 9, 154, 30,
            91, 99, 67, 160, 94, 33, 239, 178, 32, 173, 245, 25, 91, 153, 189, 34, 216, 16, 100,
            160, 145, 150, 208, 85, 135, 237, 13, 225, 234, 144, 137, 224, 217, 187, 77, 10, 51,
            240, 45, 72, 9, 184, 164, 195, 153, 55, 66, 98, 110, 208, 204, 45, 204, 14, 46, 195,
            119, 25, 83, 120, 223, 17, 167, 79, 75, 68, 182, 105, 97, 176, 15, 153, 95, 170, 16,
            33, 172, 134, 114, 73, 69, 5, 49, 78, 133, 250, 44, 136, 75, 179, 33, 213, 48, 77, 236,
            16, 148, 221, 74, 185, 209, 83, 94, 167, 180, 101, 170, 91, 129, 143, 228, 180, 251,
            185, 210, 16, 74, 26, 248, 65, 208, 73, 182, 161, 120, 59, 223, 98, 166, 58, 94, 69,
            250, 93, 75, 29, 36, 41, 211, 242, 115, 253, 65, 28, 204, 117, 167, 194, 113, 98, 180,
            54, 96, 170, 81, 125, 134, 19, 213, 2, 213, 178, 163, 108, 74, 215, 177, 52, 217, 75,
            225, 144, 220, 3, 164, 87, 156, 233, 1, 99, 218, 251, 89, 45, 165, 227, 98, 232, 143,
            165, 141, 246, 196, 230, 209, 136, 35, 75, 218, 63, 15, 94, 150, 79, 113, 245, 247, 28,
            139, 115, 136, 232, 175, 49, 228, 11, 70, 234, 131, 126, 167, 31, 234, 202, 34, 27,
            240, 195, 201, 1, 29, 98, 229, 254, 146, 87, 223, 113, 5, 218, 217, 250, 58, 115, 53,
            9, 162, 175, 42, 176, 10, 195, 48, 155, 56, 58, 246, 219, 98, 166, 41, 34, 216, 225,
            29, 28, 1, 18, 89,
        ];
        let a_proof = [
            33, 202, 204, 21, 29, 11, 142, 163, 254, 113, 245, 137, 104, 89, 101, 247, 182, 215,
            41, 42, 213, 171, 173, 142, 172, 183, 214, 187, 204, 48, 253, 153, 224, 246, 18, 246,
            72, 5, 95, 165, 27, 245, 255, 22, 229, 250, 129, 33, 8, 40, 1, 194, 131, 19, 51, 75,
            37, 179, 34, 60, 222, 13, 182, 81,
        ];
        let salt = [
            67, 81, 86, 223, 10, 171, 140, 180, 0, 188, 111, 77, 228, 110, 173, 185,
        ];
        let shared_secret = [
            39, 162, 132, 15, 245, 98, 72, 107, 190, 101, 117, 162, 228, 189, 241, 14, 132, 216,
            104, 7, 65, 72, 90, 154, 86, 129, 171, 235, 197, 55, 174, 216, 183, 170, 12, 101, 219,
            128, 62, 155, 113, 212, 250, 40, 137, 178, 199, 215, 68, 139, 218, 112, 205, 68, 52,
            66, 95, 11, 116, 251, 143, 93, 206, 89,
        ];

        let b_proof = verify_client_proof::<Sha512>(
            &b_pub,
            &a_pub,
            &a_proof,
            &salt,
            &shared_secret,
            &G3072::generator(),
        )
        .unwrap();

        assert_eq!(
            b_proof,
            vec![
                53, 222, 231, 209, 7, 123, 202, 208, 135, 119, 183, 90, 79, 154, 55, 155, 63, 56,
                215, 210, 4, 20, 229, 119, 234, 168, 107, 137, 48, 172, 180, 244, 184, 142, 170,
                120, 188, 106, 94, 135, 122, 4, 211, 21, 190, 26, 121, 180, 13, 192, 173, 246, 172,
                223, 161, 192, 52, 251, 187, 66, 52, 170, 18, 85
            ]
        );
    }

    /// The expected key was computed by `srp` 0.5's `SrpServer::get_key`, which pair setup used before
    /// the move to `srp` 0.6, for the same fixed salt, PIN and ephemeral secrets.
    #[test]
    fn test_compute_shared_secret_matches_srp_0_5() {
        let salt: [u8; 16] = core::array::from_fn(|i| i as u8 + 1);
        let b: [u8; 64] = core::array::from_fn(|i| (i as u8).wrapping_mul(7).wrapping_add(3));
        let a: [u8; 64] = core::array::from_fn(|i| (i as u8).wrapping_mul(11).wrapping_add(5));

        let verifier =
            ClientG3072::<Sha512>::new().compute_verifier(b"Pair-Setup", b"111-22-333", &salt);
        let a_pub = ClientG3072::<Sha512>::new().compute_public_ephemeral(&a);

        let shared_secret =
            compute_shared_secret::<Sha512>(&b, &verifier, &a_pub, &G3072::generator()).unwrap();

        assert_eq!(
            shared_secret,
            vec![
                110, 251, 114, 52, 239, 245, 168, 186, 190, 207, 147, 7, 154, 217, 30, 29, 201,
                235, 41, 112, 86, 71, 124, 249, 188, 26, 100, 118, 26, 98, 199, 193, 133, 84, 66,
                140, 24, 184, 218, 45, 131, 44, 154, 166, 161, 213, 183, 66, 144, 69, 147, 90, 3,
                57, 238, 67, 57, 207, 167, 116, 11, 193, 62, 250
            ]
        );
    }

    #[test]
    fn test_compute_shared_secret_rejects_zero_a_pub() {
        let verifier =
            ClientG3072::<Sha512>::new().compute_verifier(b"Pair-Setup", b"111-22-333", &[1; 16]);
        let group = G3072::generator();

        assert!(compute_shared_secret::<Sha512>(&[3; 64], &verifier, &[0], &group).is_err());
        assert!(
            compute_shared_secret::<Sha512>(
                &[3; 64],
                &verifier,
                &group.params().modulus().to_be_bytes(),
                &group
            )
            .is_err()
        );
    }
}
