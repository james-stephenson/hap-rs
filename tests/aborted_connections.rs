//! A client that resets its connection must not stop the server (#27).

use std::{
    io::{Read, Write},
    net::{Ipv6Addr, SocketAddr, TcpListener, TcpStream},
    time::Duration,
};

use hap::{
    Config,
    accessory::{AccessoryInformation, lightbulb::LightbulbAccessory},
    server::{IpServer, Server},
    storage::FileStorage,
};
use socket2::{Domain, Socket, Type};

/// Connects and resets at once: a linger of zero makes the close send RST instead of FIN.
fn connect_and_reset(address: SocketAddr) -> std::io::Result<()> {
    let socket = Socket::new(Domain::IPV6, Type::STREAM, None)?;
    socket.connect_timeout(&address.into(), Duration::from_secs(1))?;
    socket.set_linger(Some(Duration::ZERO))
}

fn identify(address: SocketAddr) -> std::io::Result<String> {
    let mut stream = TcpStream::connect_timeout(&address, Duration::from_secs(5))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.write_all(b"POST /identify HTTP/1.1\r\nHost: test\r\nContent-Length: 0\r\n\r\n")?;
    let mut response = [0; 12];
    stream.read_exact(&mut response)?;
    Ok(String::from_utf8_lossy(&response).into_owned())
}

#[test]
fn the_server_survives_reset_connections() {
    // The runtime is leaked: dropping one while a server exists aborts the process (#32).
    let runtime = Box::leak(Box::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap(),
    ));
    let port = TcpListener::bind("[::1]:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    runtime.block_on(async {
        let dir = std::env::temp_dir().join(format!("hap-aborted-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let storage = FileStorage::new(&dir).await.unwrap();
        let config = Config {
            host: "::1".parse().unwrap(),
            port,
            ..Default::default()
        };
        let server = IpServer::new(config, storage).await.unwrap();
        server
            .add_accessory(LightbulbAccessory::new(1, AccessoryInformation::default()).unwrap())
            .await
            .unwrap();
        tokio::spawn(async move {
            let result = server.run_handle().await;
            eprintln!("the server stopped: {result:?}");
            // Keep the server alive, so that the test fails on the assertion below.
            std::future::pending::<()>().await;
        });
        tokio::time::sleep(Duration::from_millis(500)).await;
    });

    let address: SocketAddr = (Ipv6Addr::LOCALHOST, port).into();
    // Several clients at once, so that resets land between `accept` and the server's use of the connection.
    let clients: Vec<_> = (0..8)
        .map(|_| {
            std::thread::spawn(move || {
                for _ in 0..500 {
                    // A refused connection is judged by the request below.
                    let _ = connect_and_reset(address);
                }
            })
        })
        .collect();
    for client in clients {
        client.join().unwrap();
    }
    let response = identify(address).expect("no answer after the resets");
    assert_eq!(response, "HTTP/1.1 204");
}
