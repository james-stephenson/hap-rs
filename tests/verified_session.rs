//! Accessory endpoints answer only a connection that has completed pair verify (#8).
//!
//! Each test runs a real server on 127.0.0.1 and talks to it over TCP, with its own controller side of pair verify and
//! of the encrypted session.

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use base64::prelude::{BASE64_STANDARD, Engine};
use chacha20poly1305::{ChaCha20Poly1305, KeyInit, Nonce, aead::Aead, aead::Payload};
use ed25519_dalek::{Signer, SigningKey};
use futures::future::{BoxFuture, FutureExt};
use hap::{
    Config, HapType, MacAddress, Pin,
    accessory::{
        AccessoryCategory, AccessoryInformation, HapAccessory, lightbulb::LightbulbAccessory,
        switch::SwitchAccessory,
    },
    camera::{
        AudioCodec, Endpoint, PreparedStream, Resolution, SampleRate, SelectedStreamConfiguration,
        SetupEndpointsRequest, StreamHandler, StreamSessions, SupportedAudioStreamConfiguration,
        SupportedVideoStreamConfiguration, VideoLevel, VideoProfile,
    },
    characteristic::{CharacteristicCallbacks, HapCharacteristic},
    pairing::{Pairing, Permissions},
    serde_json::{Value, json},
    server::{IpServer, Server},
    service::HapService,
    service::{
        accessory_information::AccessoryInformationService,
        camera_stream_management::CameraStreamManagementService,
    },
    storage::{FileStorage, Storage},
};
use sha2::Sha512;
use x25519_dalek::{X25519_BASEPOINT_BYTES, x25519};

const PAIRING_ID: &str = "a1b2c3d4-0000-4000-8000-000000000001";
const CONTROLLER_KEY: [u8; 32] = [5; 32];
const OTHER_ID: &str = "a1b2c3d4-0000-4000-8000-000000000002";
const OTHER_KEY: [u8; 32] = [6; 32];

/// A runtime that outlives the tests, so that their servers keep running.
fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap()
    })
}

/// Keeps the errors that the TLV conversions log.
struct TlvErrors(std::sync::Mutex<Vec<String>>);

impl log::Log for TlvErrors {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() == log::Level::Error && metadata.target() == "hap::tlv"
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            self.0.lock().unwrap().push(record.args().to_string());
        }
    }

    fn flush(&self) {}
}

static TLV_ERRORS: TlvErrors = TlvErrors(std::sync::Mutex::new(Vec::new()));

struct TestServer {
    /// The storage directory.
    dir: std::path::PathBuf,
    /// What the streaming camera's application was asked to do.
    log: Log,
    stream: StreamIds,
    port: u16,
    /// How often the lightbulb's write callback ran.
    writes: Arc<AtomicUsize>,
    /// The instance ID of the lightbulb's power state.
    power: u64,
}

fn start_server(name: &str, paired: bool) -> TestServer {
    runtime().block_on(async {
        let dir = std::env::temp_dir().join(format!("hap-session-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut storage = FileStorage::new(&dir).await.unwrap();
        if paired {
            for (id, key) in [(PAIRING_ID, CONTROLLER_KEY), (OTHER_ID, OTHER_KEY)] {
                let public_key = SigningKey::from_bytes(&key).verifying_key().to_bytes();
                let pairing = Pairing::new(id.parse().unwrap(), Permissions::Admin, public_key);
                storage.save_pairing(&pairing).await.unwrap();
            }
        }
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let config = Config {
            host: "127.0.0.1".parse().unwrap(),
            port,
            pin: Pin::new([1, 1, 1, 2, 2, 3, 3, 3]).unwrap(),
            name: "Test Lightbulb".into(),
            device_id: MacAddress::from([10, 20, 30, 40, 50, 60]),
            category: AccessoryCategory::Lightbulb,
            ..Default::default()
        };
        let server = IpServer::new(config, storage).await.unwrap();
        let mut bulb = LightbulbAccessory::new(1, AccessoryInformation::default()).unwrap();
        let writes = Arc::new(AtomicUsize::new(0));
        let log = Log::default();
        let counter = writes.clone();
        bulb.lightbulb
            .power_state
            .on_update(Some(move |_: &bool, _: &bool| {
                counter.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }));
        let power = serde_json::to_value(&bulb.lightbulb.power_state).unwrap()["iid"]
            .as_u64()
            .unwrap();
        server.add_accessory(bulb).await.unwrap();
        let camera = Camera(SwitchAccessory::new(2, AccessoryInformation::default()).unwrap());
        server.add_accessory(camera).await.unwrap();
        let stream = StreamingCamera::new(3, log.clone()).await;
        let ids = StreamIds {
            setup: stream.stream.setup_endpoint.get_id(),
            selected: stream.stream.selected_stream_configuration.get_id(),
            status: stream.stream.streaming_status.get_id(),
        };
        server.add_accessory(stream).await.unwrap();
        tokio::spawn(async move { server.run_handle().await.unwrap() });
        tokio::time::sleep(Duration::from_millis(500)).await;
        TestServer {
            dir,
            port,
            writes,
            power,
            log,
            stream: ids,
        }
    })
}

fn hkdf(salt: &[u8], secret: &[u8], info: &[u8]) -> [u8; 32] {
    let mut key = [0; 32];
    hkdf::Hkdf::<Sha512>::new(Some(salt), secret)
        .expand(info, &mut key)
        .unwrap();
    key
}

fn nonce(suffix: &[u8]) -> Nonce {
    let mut nonce = [0; 12];
    nonce[4..].copy_from_slice(suffix);
    nonce.into()
}

fn tlv(items: &[(u8, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (kind, value) in items {
        for part in value.chunks(255) {
            out.extend([*kind, part.len() as u8]);
            out.extend_from_slice(part);
        }
    }
    out
}

fn tlv_value(mut body: &[u8], wanted: u8) -> Option<Vec<u8>> {
    let mut value = None;
    while body.len() >= 2 {
        let len = body[1] as usize;
        if body[0] == wanted {
            value
                .get_or_insert_with(Vec::new)
                .extend_from_slice(&body[2..2 + len]);
        }
        body = &body[2 + len..];
    }
    value
}

struct Session {
    write_key: [u8; 32],
    read_key: [u8; 32],
    sent: u64,
    received: u64,
}

struct Conn {
    stream: TcpStream,
    /// The headers of the last response, lowercased.
    headers: String,
    session: Option<Session>,
    /// Plaintext received and not yet used.
    buffer: Vec<u8>,
}

impl Conn {
    fn open(server: &TestServer) -> Conn {
        let stream = TcpStream::connect(("127.0.0.1", server.port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        Conn {
            stream,
            headers: String::new(),
            session: None,
            buffer: Vec::new(),
        }
    }

    fn verified(server: &TestServer) -> Conn {
        Conn::verified_as(server, PAIRING_ID, CONTROLLER_KEY)
    }

    fn verified_as(server: &TestServer, id: &str, long_term_key: [u8; 32]) -> Conn {
        let (mut conn, m4, shared) = Conn::pair_verify(server, id, long_term_key);
        assert_eq!(
            (tlv_value(&m4, 6), tlv_value(&m4, 7)),
            (Some(vec![4]), None),
            "pair verify failed"
        );

        conn.session = Some(Session {
            write_key: hkdf(b"Control-Salt", &shared, b"Control-Write-Encryption-Key"),
            read_key: hkdf(b"Control-Salt", &shared, b"Control-Read-Encryption-Key"),
            sent: 0,
            received: 0,
        });
        conn
    }

    /// Runs pair verify, and returns the connection, the M4 response and the shared secret.
    fn pair_verify(
        server: &TestServer,
        id: &str,
        long_term_key: [u8; 32],
    ) -> (Conn, Vec<u8>, [u8; 32]) {
        let mut conn = Conn::open(server);
        let secret = [7; 32];
        let public = x25519(secret, X25519_BASEPOINT_BYTES);
        let (_, m2) = conn.request("POST", "/pair-verify", &tlv(&[(6, &[1]), (3, &public)]));
        let accessory: [u8; 32] = tlv_value(&m2, 3)
            .expect("M2 has a public key")
            .try_into()
            .unwrap();
        let shared = x25519(secret, accessory);

        let message = [&public[..], id.as_bytes(), &accessory[..]].concat();
        let signature = SigningKey::from_bytes(&long_term_key)
            .sign(&message)
            .to_bytes();
        let inner = tlv(&[(1, id.as_bytes()), (10, &signature)]);
        let key = hkdf(
            b"Pair-Verify-Encrypt-Salt",
            &shared,
            b"Pair-Verify-Encrypt-Info",
        );
        let sealed = ChaCha20Poly1305::new(&key.into())
            .encrypt(&nonce(b"PV-Msg03"), inner.as_slice())
            .unwrap();
        let (_, m4) = conn.request("POST", "/pair-verify", &tlv(&[(6, &[3]), (5, &sealed)]));
        (conn, m4, shared)
    }

    fn send(&mut self, data: &[u8]) {
        let Some(session) = self.session.as_mut() else {
            return self.stream.write_all(data).unwrap();
        };
        let mut out = Vec::new();
        for part in data.chunks(1024) {
            let length = (part.len() as u16).to_le_bytes();
            let sealed = ChaCha20Poly1305::new(&session.write_key.into())
                .encrypt(
                    &nonce(&session.sent.to_le_bytes()),
                    Payload {
                        msg: part,
                        aad: &length,
                    },
                )
                .unwrap();
            session.sent += 1;
            out.extend_from_slice(&length);
            out.extend(sealed);
        }
        self.stream.write_all(&out).unwrap();
    }

    /// Reads more plaintext into the buffer. Returns false when nothing arrives before the timeout.
    fn receive(&mut self) -> bool {
        let Some(session) = self.session.as_mut() else {
            let mut chunk = [0; 4096];
            return match self.stream.read(&mut chunk) {
                Ok(0) | Err(_) => false,
                Ok(n) => {
                    self.buffer.extend_from_slice(&chunk[..n]);
                    true
                }
            };
        };
        let mut length = [0; 2];
        if self.stream.read_exact(&mut length).is_err() {
            return false;
        }
        let mut sealed = vec![0; u16::from_le_bytes(length) as usize + 16];
        self.stream.read_exact(&mut sealed).unwrap();
        let part = ChaCha20Poly1305::new(&session.read_key.into())
            .decrypt(
                &nonce(&session.received.to_le_bytes()),
                Payload {
                    msg: &sealed,
                    aad: &length,
                },
            )
            .expect("frame decrypts");
        session.received += 1;
        self.buffer.extend(part);
        true
    }

    fn request(&mut self, method: &str, path: &str, body: &[u8]) -> (u16, Vec<u8>) {
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: test\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        self.send(&[head.as_bytes(), body].concat());
        loop {
            if let Some(end) = self.buffer.windows(4).position(|w| w == b"\r\n\r\n") {
                let headers = String::from_utf8_lossy(&self.buffer[..end]).to_lowercase();
                let status = headers.split_whitespace().nth(1).unwrap().parse().unwrap();
                let length = headers
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length:"))
                    .map_or(0, |v| v.trim().parse().unwrap());
                if self.buffer.len() >= end + 4 + length {
                    let body = self.buffer[end + 4..end + 4 + length].to_vec();
                    self.buffer.drain(..end + 4 + length);
                    self.headers = headers;
                    return (status, body);
                }
            }
            assert!(self.receive(), "no response to {method} {path}");
        }
    }
}

fn write_body(server: &TestServer, field: &str, value: bool) -> Vec<u8> {
    let mut characteristic = json!({ "aid": 1, "iid": server.power });
    characteristic[field] = value.into();
    serde_json::to_vec(&json!({ "characteristics": [characteristic] })).unwrap()
}

fn power_state(conn: &mut Conn, server: &TestServer) -> Value {
    let (status, body) = conn.request(
        "GET",
        &format!("/characteristics?id=1.{}", server.power),
        b"",
    );
    assert_eq!(status, 200);
    serde_json::from_slice::<Value>(&body).unwrap()["characteristics"][0]["value"].clone()
}

/// An accessory that takes pictures: as big as a camera's when 1920 wide, and failing when 1 wide.
struct Camera(SwitchAccessory);

impl HapAccessory for Camera {
    fn get_id(&self) -> u64 {
        self.0.get_id()
    }

    fn set_id(&mut self, id: u64) {
        self.0.set_id(id)
    }

    fn get_service(&self, hap_type: HapType) -> Option<&dyn HapService> {
        self.0.get_service(hap_type)
    }

    fn get_mut_service(&mut self, hap_type: HapType) -> Option<&mut dyn HapService> {
        self.0.get_mut_service(hap_type)
    }

    fn get_services(&self) -> Vec<&dyn HapService> {
        self.0.get_services()
    }

    fn get_mut_services(&mut self) -> Vec<&mut dyn HapService> {
        self.0.get_mut_services()
    }

    fn snapshot(
        &mut self,
        width: u32,
        height: u32,
    ) -> Option<BoxFuture<'static, std::io::Result<Vec<u8>>>> {
        Some(
            async move {
                match width {
                    1 => Err(std::io::Error::other("the lens cap is on")),
                    1920 => Ok(vec![0xd8; 1_000_000]),
                    _ => Ok(format!("{width}x{height}").into_bytes()),
                }
            }
            .boxed(),
        )
    }
}

impl serde::Serialize for Camera {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

fn image(width: u32, aid: Option<u64>) -> Vec<u8> {
    let mut body = json!({ "resource-type": "image", "image-width": width, "image-height": 360 });
    if let Some(aid) = aid {
        body["aid"] = aid.into();
    }
    serde_json::to_vec(&body).unwrap()
}

#[test]
fn a_verified_controller_gets_a_snapshot() {
    let server = start_server("snapshot", true);
    let mut conn = Conn::verified(&server);

    for aid in [None, Some(2)] {
        let (status, body) = conn.request("POST", "/resource", &image(640, aid));
        assert_eq!((status, body.as_slice()), (200, &b"640x360"[..]));
        assert!(
            conn.headers.contains("content-type: image/jpeg"),
            "{}",
            conn.headers
        );
    }
    let (status, body) = conn.request("POST", "/resource", &image(1920, None));
    assert_eq!((status, body.len()), (200, 1_000_000));
    assert!(body.iter().all(|byte| *byte == 0xd8));
}

#[test]
fn a_snapshot_that_cannot_be_taken_is_an_error() {
    let server = start_server("no-snapshot", true);
    let mut conn = Conn::verified(&server);
    let other_type = br#"{"resource-type":"sound","image-width":1,"image-height":1}"#;
    let cases: [(&[u8], u16, i32); 6] = [
        (&image(640, Some(1)), 404, -70409),
        (&image(640, Some(99)), 404, -70409),
        (b"not json", 400, -70410),
        (b"{}", 400, -70410),
        (other_type, 400, -70410),
        (&image(1, None), 500, -70402),
    ];
    for (body, code, hap_status) in cases {
        let (status, response) = conn.request("POST", "/resource", body);
        assert_eq!(status, code, "{}", String::from_utf8_lossy(body));
        assert_eq!(
            serde_json::from_slice::<Value>(&response).unwrap(),
            json!({ "status": hap_status })
        );
    }
}

#[test]
fn unverified_requests_are_refused_and_change_nothing() {
    let server = start_server("refused", true);
    let read = format!("/characteristics?id=1.{}", server.power);
    let write = write_body(&server, "value", true);
    let list_pairings = tlv(&[(6, &[1]), (0, &[5])]);
    let picture = image(640, None);
    let cases: [(&str, &str, &[u8]); 6] = [
        ("GET", "/accessories", b""),
        ("GET", &read, b""),
        ("PUT", "/characteristics", &write),
        ("POST", "/pairings", &list_pairings),
        ("POST", "/resource", &picture),
        ("GET", "/no-such-route", b""),
    ];
    for (method, path, body) in cases {
        let (status, response) = Conn::open(&server).request(method, path, body);
        assert_eq!(status, 470, "{method} {path}");
        assert_eq!(
            serde_json::from_slice::<Value>(&response).unwrap(),
            json!({ "status": -70401 })
        );
    }
    assert_eq!(
        server.writes.load(Ordering::SeqCst),
        0,
        "a refused write ran the callback"
    );
    assert_eq!(
        power_state(&mut Conn::verified(&server), &server),
        json!(false)
    );
}

#[test]
fn a_verified_controller_can_list_read_write_and_receive_events() {
    let server = start_server("verified", true);
    let mut watcher = Conn::verified(&server);
    let (status, body) = watcher.request("GET", "/accessories", b"");
    assert_eq!(status, 200);
    assert!(
        serde_json::from_slice::<Value>(&body).unwrap()["accessories"][0]["services"].is_array()
    );
    assert_eq!(power_state(&mut watcher, &server), json!(false));
    let (status, _) = watcher.request("PUT", "/characteristics", &write_body(&server, "ev", true));
    assert_eq!(status, 204);

    let mut writer = Conn::verified(&server);
    let (status, _) = writer.request(
        "PUT",
        "/characteristics",
        &write_body(&server, "value", true),
    );
    assert_eq!(status, 204);
    assert_eq!(server.writes.load(Ordering::SeqCst), 1);
    assert_eq!(power_state(&mut writer, &server), json!(true));

    assert!(watcher.receive(), "no event arrived");
    assert!(watcher.buffer.starts_with(b"EVENT/1.0 200 OK"));
}

#[test]
fn a_refused_connection_receives_no_events() {
    let server = start_server("events", true);
    let mut stranger = Conn::open(&server);
    let (status, _) = stranger.request("PUT", "/characteristics", &write_body(&server, "ev", true));
    assert_eq!(status, 470);

    let (status, _) = Conn::verified(&server).request(
        "PUT",
        "/characteristics",
        &write_body(&server, "value", true),
    );
    assert_eq!(status, 204);

    stranger
        .stream
        .set_read_timeout(Some(Duration::from_secs(1)))
        .unwrap();
    assert!(
        !stranger.receive(),
        "an unverified connection received an event"
    );
}

#[test]
fn an_unknown_controller_is_told_to_pair() {
    log::set_logger(&TLV_ERRORS).expect("no other test sets a logger");
    log::set_max_level(log::LevelFilter::Error);
    let logged = |what: &str| {
        TLV_ERRORS
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|m| m.contains(what))
    };
    let server = start_server("unknown-controller", true);
    let unknown = "a1b2c3d4-0000-4000-8000-000000000003";

    let (_, m4, _) = Conn::pair_verify(&server, unknown, [9; 32]);
    assert_eq!(
        (tlv_value(&m4, 6), tlv_value(&m4, 7)),
        (Some(vec![4]), Some(vec![2]))
    );
    assert!(
        !logged("NotFound"),
        "a missing pairing was logged as an error"
    );

    // A pairing that is there and cannot be read is a storage fault, not an unknown controller.
    let file = server
        .dir
        .join("pairings")
        .join(format!("{PAIRING_ID}.json"));
    std::fs::write(file, b"not json").unwrap();
    let (_, m4, _) = Conn::pair_verify(&server, PAIRING_ID, CONTROLLER_KEY);
    assert_eq!(tlv_value(&m4, 7), Some(vec![1]));
    assert!(logged("Json"), "the storage fault was not logged");
}

#[test]
fn pair_setup_and_identify_answer_as_before() {
    let unpaired = start_server("unpaired", false);
    let (status, body) =
        Conn::open(&unpaired).request("POST", "/pair-setup", &tlv(&[(6, &[1]), (0, &[0])]));
    assert_eq!((status, tlv_value(&body, 7)), (200, None));
    assert_eq!(
        Conn::open(&unpaired).request("POST", "/identify", b"").0,
        204
    );

    let paired = start_server("paired", true);
    assert_eq!(Conn::open(&paired).request("POST", "/identify", b"").0, 400);
}

fn remove_pairing(conn: &mut Conn, id: &str) {
    let body = tlv(&[(6, &[1]), (0, &[4]), (1, id.as_bytes())]);
    let (status, response) = conn.request("POST", "/pairings", &body);
    assert_eq!((status, tlv_value(&response, 7)), (200, None));
}

#[test]
fn a_removed_pairing_loses_its_open_sessions() {
    let server = start_server("removed", true);
    let mut admin = Conn::verified(&server);
    let mut other = Conn::verified_as(&server, OTHER_ID, OTHER_KEY);
    let (status, _) = other.request("PUT", "/characteristics", &write_body(&server, "ev", true));
    assert_eq!(status, 204);

    remove_pairing(&mut admin, OTHER_ID);

    assert_eq!(other.request("GET", "/accessories", b"").0, 470);
    assert_eq!(other.request("POST", "/resource", &image(640, None)).0, 470);
    let write = write_body(&server, "value", true);
    assert_eq!(other.request("PUT", "/characteristics", &write).0, 470);
    assert_eq!(server.writes.load(Ordering::SeqCst), 0);

    // The controller that remains still works, and the removed one hears nothing of it.
    assert_eq!(admin.request("PUT", "/characteristics", &write).0, 204);
    other
        .stream
        .set_read_timeout(Some(Duration::from_secs(1)))
        .unwrap();
    assert!(!other.receive(), "a removed controller received an event");

    // Removing its own pairing is still answered, and ends that session too.
    remove_pairing(&mut admin, PAIRING_ID);
    assert_eq!(admin.request("GET", "/accessories", b"").0, 470);
}

type Log = Arc<std::sync::Mutex<Vec<String>>>;

#[derive(Clone, Copy)]
struct StreamIds {
    setup: u64,
    selected: u64,
    status: u64,
}

/// An application that records what it is asked to do.
struct Recorder(Log);

impl Recorder {
    fn note(&self, what: impl Into<String>) {
        self.0.lock().unwrap().push(what.into());
    }
}

#[async_trait::async_trait]
impl StreamHandler for Recorder {
    async fn prepare(&self, request: &SetupEndpointsRequest) -> std::io::Result<PreparedStream> {
        self.note(format!(
            "prepare {} {}",
            request.session_id[0], request.controller.video_port
        ));
        Ok(PreparedStream {
            accessory: Endpoint {
                address: "127.0.0.1".parse().unwrap(),
                video_port: 5000,
                audio_port: 5002,
            },
            video_ssrc: 7,
            audio_ssrc: 8,
        })
    }

    async fn start(
        &self,
        request: &SetupEndpointsRequest,
        selected: &SelectedStreamConfiguration,
    ) -> std::io::Result<()> {
        let width = selected.video.and_then(|v| v.resolution).map(|r| r.width);
        self.note(format!("start {} {width:?}", request.session_id[0]));
        Ok(())
    }

    async fn reconfigure(&self, _: &SelectedStreamConfiguration) -> std::io::Result<()> {
        self.note("reconfigure");
        Ok(())
    }

    async fn stop(&self, session_id: [u8; 16]) {
        self.note(format!("stop {}", session_id[0]));
    }
}

struct StreamingCamera {
    id: u64,
    information: AccessoryInformationService,
    stream: CameraStreamManagementService,
    sessions: StreamSessions,
}

impl StreamingCamera {
    async fn new(id: u64, log: Log) -> StreamingCamera {
        let mut stream = CameraStreamManagementService::new(20, id);
        let sessions = StreamSessions::new(Arc::new(Recorder(log)));
        let video = SupportedVideoStreamConfiguration {
            profiles: vec![VideoProfile::Main],
            levels: vec![VideoLevel::Level4_0],
            resolutions: vec![Resolution {
                width: 640,
                height: 360,
                frames_per_second: 30,
            }],
        };
        let audio = SupportedAudioStreamConfiguration {
            codecs: vec![(AudioCodec::Opus, SampleRate::Khz24)],
            comfort_noise: false,
        };
        sessions
            .configure(&mut stream, &video, &audio)
            .await
            .unwrap();
        StreamingCamera {
            id,
            information: AccessoryInformation::default().to_service(1, id).unwrap(),
            stream,
            sessions,
        }
    }
}

impl HapAccessory for StreamingCamera {
    fn get_id(&self) -> u64 {
        self.id
    }

    fn set_id(&mut self, id: u64) {
        self.id = id;
    }

    fn get_service(&self, hap_type: HapType) -> Option<&dyn HapService> {
        self.get_services()
            .into_iter()
            .find(|s| s.get_type() == hap_type)
    }

    fn get_mut_service(&mut self, hap_type: HapType) -> Option<&mut dyn HapService> {
        self.get_mut_services()
            .into_iter()
            .find(|s| s.get_type() == hap_type)
    }

    fn get_services(&self) -> Vec<&dyn HapService> {
        vec![&self.information, &self.stream]
    }

    fn get_mut_services(&mut self) -> Vec<&mut dyn HapService> {
        vec![&mut self.information, &mut self.stream]
    }

    fn written(&mut self, iid: u64, connection: u64) -> Option<BoxFuture<'_, std::io::Result<()>>> {
        Some(
            self.sessions
                .written(&mut self.stream, iid, connection)
                .boxed(),
        )
    }

    fn connection_ended(&mut self, connection: u64) -> Option<BoxFuture<'_, ()>> {
        Some(
            self.sessions
                .connection_ended(&mut self.stream, connection)
                .boxed(),
        )
    }
}

impl serde::Serialize for StreamingCamera {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("HapAccessory", 2)?;
        state.serialize_field("aid", &self.id)?;
        state.serialize_field("services", &self.get_services())?;
        state.end()
    }
}

/// A `SetupEndpoints` request for the session whose ID is all `id`.
fn setup_request(id: u8) -> Vec<u8> {
    let address = tlv(&[
        (1, &[0]),
        (2, b"127.0.0.1"),
        (3, &6000u16.to_le_bytes()),
        (4, &6002u16.to_le_bytes()),
    ]);
    let srtp = tlv(&[(1, &[0]), (2, &[id; 16]), (3, &[id; 14])]);
    tlv(&[(1, &[id; 16]), (3, &address), (4, &srtp), (5, &srtp)])
}

/// A selected stream configuration: command 1 starts 640x360, command 0 ends.
fn selection(id: u8, command: u8) -> Vec<u8> {
    let session = tlv(&[(1, &[id; 16]), (2, &[command])]);
    let attributes = tlv(&[
        (1, &640u16.to_le_bytes()),
        (2, &360u16.to_le_bytes()),
        (3, &[30]),
    ]);
    let video = tlv(&[(3, &attributes)]);
    tlv(&[(1, &session), (2, &video)])
}

/// Writes a TLV8 characteristic of the streaming camera and returns the response.
fn write_tlv(conn: &mut Conn, iid: u64, value: &[u8]) -> (u16, Vec<u8>) {
    let value = BASE64_STANDARD.encode(value);
    let body = json!({ "characteristics": [{ "aid": 3, "iid": iid, "value": value }] });
    conn.request(
        "PUT",
        "/characteristics",
        &serde_json::to_vec(&body).unwrap(),
    )
}

fn read_tlv(conn: &mut Conn, iid: u64) -> Vec<u8> {
    let (status, body) = conn.request("GET", &format!("/characteristics?id=3.{iid}"), b"");
    assert_eq!(status, 200);
    let body: Value = serde_json::from_slice(&body).unwrap();
    BASE64_STANDARD
        .decode(body["characteristics"][0]["value"].as_str().unwrap())
        .unwrap()
}

/// Waits for the application's log to read as expected.
fn expect_log(server: &TestServer, expected: &[&str]) {
    for _ in 0..50 {
        if *server.log.lock().unwrap() == expected {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(*server.log.lock().unwrap(), expected);
}

#[test]
fn a_controller_sets_up_starts_and_ends_a_stream() {
    let server = start_server("stream", true);
    let ids = server.stream;
    let mut conn = Conn::verified(&server);

    assert_eq!(write_tlv(&mut conn, ids.setup, &setup_request(1)).0, 204);
    let answer = read_tlv(&mut conn, ids.setup);
    assert_eq!(
        (tlv_value(&answer, 1), tlv_value(&answer, 2)),
        (Some(vec![1; 16]), Some(vec![0]))
    );
    assert_eq!(tlv_value(&answer, 6), Some(7u32.to_le_bytes().to_vec()));
    assert_eq!(read_tlv(&mut conn, ids.status), [1, 1, 1]);
    assert_eq!(write_tlv(&mut conn, ids.selected, &selection(1, 1)).0, 204);

    // Only one stream at a time.
    let mut second = Conn::verified(&server);
    assert_eq!(write_tlv(&mut second, ids.setup, &setup_request(2)).0, 204);
    assert_eq!(
        tlv_value(&read_tlv(&mut second, ids.setup), 2),
        Some(vec![1])
    );

    assert_eq!(write_tlv(&mut conn, ids.selected, &selection(1, 0)).0, 204);
    assert_eq!(read_tlv(&mut conn, ids.status), [1, 1, 0]);
    expect_log(&server, &["prepare 1 6000", "start 1 Some(640)", "stop 1"]);
}

#[test]
fn a_stream_ends_with_its_connection_or_pairing() {
    let server = start_server("stream-ends", true);
    let ids = server.stream;

    let mut conn = Conn::verified(&server);
    write_tlv(&mut conn, ids.setup, &setup_request(3));
    write_tlv(&mut conn, ids.selected, &selection(3, 1));
    drop(conn);
    expect_log(&server, &["prepare 3 6000", "start 3 Some(640)", "stop 3"]);

    let mut other = Conn::verified_as(&server, OTHER_ID, OTHER_KEY);
    write_tlv(&mut other, ids.setup, &setup_request(4));
    remove_pairing(&mut Conn::verified(&server), OTHER_ID);
    expect_log(
        &server,
        &[
            "prepare 3 6000",
            "start 3 Some(640)",
            "stop 3",
            "prepare 4 6000",
            "stop 4",
        ],
    );
}

#[test]
fn a_malformed_stream_value_is_an_error() {
    let server = start_server("stream-malformed", true);
    let mut conn = Conn::verified(&server);
    for (iid, value) in [
        (server.stream.setup, vec![1]),
        (server.stream.selected, vec![1, 0]),
        (server.stream.selected, selection(9, 1)),
    ] {
        let (status, body) = write_tlv(&mut conn, iid, &value);
        // 400 when every write of a request fails, as here; 207 when only some do.
        assert_eq!(status, 400);
        assert!(String::from_utf8_lossy(&body).contains("-70402"));
    }
    expect_log(&server, &[]);
}
