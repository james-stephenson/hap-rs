//! A server can be stopped without aborting the program (#32).

use std::{net::TcpListener, time::Duration};

use hap::{
    Config,
    server::{IpServer, Server},
    storage::FileStorage,
};

async fn server(name: &str) -> IpServer {
    let dir = std::env::temp_dir().join(format!("hap-shutdown-{name}-{}", std::process::id()));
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
    IpServer::new(config, FileStorage::new(&dir).await.unwrap())
        .await
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_can_be_stopped_and_dropped() {
    let server = server("stopped").await;
    let result = tokio::time::timeout(Duration::from_secs(1), server.run_handle()).await;
    assert!(result.is_err(), "the server ended by itself: {result:?}");
    drop(server);
}

#[test]
fn a_runtime_can_be_shut_down_while_its_server_runs() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let server = server("runtime").await;
        tokio::spawn(async move { server.run_handle().await.unwrap() });
        tokio::time::sleep(Duration::from_millis(500)).await;
    });
    drop(runtime);
}
