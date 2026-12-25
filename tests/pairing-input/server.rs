//! The server under test and a minimal client.

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    sync::OnceLock,
    time::Duration,
};

use hap::{
    Config,
    accessory::{AccessoryInformation, lightbulb::LightbulbAccessory},
    pairing::{Pairing, Permissions},
    server::{IpServer, Server},
    storage::{FileStorage, Storage},
};

/// The runtime is never dropped: dropping one while a server exists aborts the process (#32).
fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap()
    })
}

/// Starts an unpaired lightbulb server in its own temporary directory and returns its port.
pub fn start(name: &str) -> u16 {
    serve(name, false)
}

/// Starts a server that already has a paired controller.
pub fn start_paired(name: &str) -> u16 {
    serve(name, true)
}

fn serve(name: &str, paired: bool) -> u16 {
    runtime().block_on(async {
        let dir = std::env::temp_dir().join(format!("hap-pairing-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut storage = FileStorage::new(&dir).await.unwrap();
        if paired {
            let pairing = Pairing::new(uuid::Uuid::new_v4(), Permissions::Admin, [1; 32]);
            storage.save_pairing(&pairing).await.unwrap();
        }
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let config = Config {
            host: "127.0.0.1".parse().unwrap(),
            port,
            ..Default::default()
        };
        let server = IpServer::new(config, storage).await.unwrap();
        let bulb = LightbulbAccessory::new(1, AccessoryInformation::default()).unwrap();
        server.add_accessory(bulb).await.unwrap();
        tokio::spawn(async move { server.run_handle().await.unwrap() });
        tokio::time::sleep(Duration::from_millis(500)).await;
        port
    })
}

pub struct Conn(TcpStream);

impl Conn {
    pub fn open(port: u16) -> Conn {
        let stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        Conn(stream)
    }

    pub fn post(&mut self, path: &str, body: &[u8]) -> (u16, Vec<u8>) {
        let head = format!(
            "POST {path} HTTP/1.1\r\nHost: test\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        self.0.write_all(&[head.as_bytes(), body].concat()).unwrap();
        let mut data = Vec::new();
        let mut chunk = [0; 4096];
        loop {
            if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
                let headers = String::from_utf8_lossy(&data[..end]).to_lowercase();
                let status = headers.split_whitespace().nth(1).unwrap().parse().unwrap();
                let length = headers
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length:"))
                    .map_or(0, |value| value.trim().parse().unwrap());
                if data.len() >= end + 4 + length {
                    return (status, data[end + 4..end + 4 + length].to_vec());
                }
            }
            let read = self.0.read(&mut chunk).expect("no response");
            assert!(read > 0, "the server closed the connection");
            data.extend_from_slice(&chunk[..read]);
        }
    }
}

/// Encodes TLV8 items.
pub fn tlv(items: &[(u8, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    for (kind, value) in items {
        for part in value.chunks(255) {
            out.extend([*kind, part.len() as u8]);
            out.extend_from_slice(part);
        }
    }
    out
}

/// The error code in a pairing response, if it has one.
pub fn tlv_error(mut body: &[u8]) -> Option<u8> {
    while let [kind, length, tail @ ..] = body {
        let (value, rest) = tail.split_at_checked(usize::from(*length))?;
        if *kind == 0x07 {
            return value.first().copied();
        }
        body = rest;
    }
    None
}
