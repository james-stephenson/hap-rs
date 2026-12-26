//! A running server can be stopped and run again (#121).

use std::{
    io::Read,
    net::{TcpListener, TcpStream},
    time::Duration,
};

use hap::{
    Config,
    server::{IpServer, Server},
    storage::FileStorage,
};

#[tokio::test(flavor = "multi_thread")]
async fn stopping_closes_connections_frees_the_port_and_allows_a_restart() {
    let dir = std::env::temp_dir().join(format!("hap-stop-{}", std::process::id()));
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
    let server = IpServer::new(config, FileStorage::new(&dir).await.unwrap())
        .await
        .unwrap();

    for round in 0..2 {
        let serving = server.clone();
        let running = tokio::spawn(async move { serving.run_handle().await });
        tokio::time::sleep(Duration::from_millis(500)).await;
        let mut connection = TcpStream::connect(("127.0.0.1", port)).unwrap();
        connection
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        tokio::time::sleep(Duration::from_millis(200)).await;

        server.stop().await.unwrap();

        let ended = tokio::time::timeout(Duration::from_secs(5), running).await;
        assert!(matches!(ended, Ok(Ok(Ok(())))), "round {round}: {ended:?}");
        assert_eq!(connection.read(&mut [0; 16]).unwrap(), 0, "round {round}");
        // The port is free again.
        drop(TcpListener::bind(("127.0.0.1", port)).unwrap());
    }
    std::fs::remove_dir_all(dir).ok();
}
