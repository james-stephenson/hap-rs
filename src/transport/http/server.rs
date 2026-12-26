use futures::{
    channel::oneshot,
    future::{self, BoxFuture, Either, Future, FutureExt, TryFutureExt},
    lock::Mutex,
};
use hyper::{Body, Method, Request, Response, StatusCode, server::conn::Http, service::Service};
use log::{debug, error, info};
use std::{
    io,
    net::SocketAddr,
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};
use tokio::{net::TcpListener, sync::watch};

use crate::{
    Error, Result,
    event::Event,
    pointer,
    storage::accessory_database::connection_id,
    transport::{
        http::{
            EventObject, Status, event_response,
            handler::{
                HandlerExt, JsonHandler, TlvHandler,
                accessories::Accessories,
                characteristics::{GetCharacteristics, UpdateCharacteristics},
                identify::Identify,
                pair_setup::{PairSetup, SharedPairSetup},
                pair_verify::PairVerify,
                pairings::Pairings,
                resource::Resource,
            },
            json_response, status_response,
        },
        tcp::{EncryptedStream, Session, StreamWrapper},
    },
};

struct Handlers {
    pub pair_setup: Arc<Mutex<Box<dyn HandlerExt + Send + Sync>>>,
    pub pair_verify: Arc<Mutex<Box<dyn HandlerExt + Send + Sync>>>,
    pub accessories: Arc<Mutex<Box<dyn HandlerExt + Send + Sync>>>,
    pub get_characteristics: Arc<Mutex<Box<dyn HandlerExt + Send + Sync>>>,
    pub put_characteristics: Arc<Mutex<Box<dyn HandlerExt + Send + Sync>>>,
    pub pairings: Arc<Mutex<Box<dyn HandlerExt + Send + Sync>>>,
    pub resource: Arc<Mutex<Box<dyn HandlerExt + Send + Sync>>>,
    pub identify: Arc<Mutex<Box<dyn HandlerExt + Send + Sync>>>,
}

struct Api {
    controller_id: pointer::ControllerId,
    event_subscriptions: pointer::EventSubscriptions,
    config: pointer::Config,
    storage: pointer::Storage,
    accessory_database: pointer::AccessoryDatabase,
    event_emitter: pointer::EventEmitter,
    handlers: Handlers,
}

impl Api {
    #[allow(clippy::too_many_arguments)] // what every handler is given
    fn new(
        controller_id: pointer::ControllerId,
        event_subscriptions: pointer::EventSubscriptions,
        config: pointer::Config,
        storage: pointer::Storage,
        accessory_database: pointer::AccessoryDatabase,
        event_emitter: pointer::EventEmitter,
        session_sender: oneshot::Sender<Session>,
        shared_pair_setup: SharedPairSetup,
    ) -> Self {
        Api {
            controller_id,
            event_subscriptions,
            config,
            storage,
            accessory_database,
            event_emitter,
            handlers: Handlers {
                pair_setup: Arc::new(Mutex::new(Box::new(TlvHandler::from(PairSetup::new(
                    shared_pair_setup,
                ))))),
                pair_verify: Arc::new(Mutex::new(Box::new(TlvHandler::from(PairVerify::new(
                    session_sender,
                ))))),
                accessories: Arc::new(Mutex::new(Box::new(JsonHandler::from(Accessories::new())))),
                get_characteristics: Arc::new(Mutex::new(Box::new(JsonHandler::from(
                    GetCharacteristics::new(),
                )))),
                put_characteristics: Arc::new(Mutex::new(Box::new(JsonHandler::from(
                    UpdateCharacteristics::new(),
                )))),
                pairings: Arc::new(Mutex::new(Box::new(TlvHandler::from(Pairings::new())))),
                resource: Arc::new(Mutex::new(Box::new(JsonHandler::from(Resource::new())))),
                identify: Arc::new(Mutex::new(Box::new(JsonHandler::from(Identify::new())))),
            },
        }
    }
}

/// How long to wait after an accept that failed for a lasting cause, such as a shortage of file descriptors, so that
/// it does not become a busy loop.
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);

/// Whether a failed accept concerns only the connection that was being accepted. Such a failure uses up that
/// connection, so the next one can be accepted at once; a pause would let a client that keeps resetting hold up
/// everyone else. macOS reports a connection reset before it was accepted as `InvalidInput` without an OS error code.
fn is_client_error(error: &io::Error) -> bool {
    match error.kind() {
        io::ErrorKind::ConnectionAborted | io::ErrorKind::ConnectionReset => true,
        io::ErrorKind::InvalidInput => error.raw_os_error().is_none(),
        _ => false,
    }
}

/// Waits for the next connection. A failed accept is logged and retried, and never stops the server.
async fn next_connection<T, F, Fut>(mut accept: F) -> T
where
    F: FnMut() -> Fut,
    Fut: Future<Output = io::Result<T>>,
{
    loop {
        match accept().await {
            Ok(connection) => return connection,
            Err(e) => {
                error!("accepting a connection failed: {}", e);
                if !is_client_error(&e) {
                    tokio::time::sleep(ACCEPT_RETRY_DELAY).await;
                }
            }
        }
    }
}

/// HAP's answer to a request on a connection that has not completed pair verify.
fn unverified_response() -> Result<Response<Body>> {
    let body = serde_json::to_vec(
        &serde_json::json!({ "status": Status::InsufficientPrivileges as i32 }),
    )?;
    let status = StatusCode::from_u16(470).expect("470 is a valid status code"); // Connection Authorization Required
    json_response(body, status)
}

impl Service<Request<Body>> for Api {
    type Error = Error;
    type Future =
        Pin<Box<dyn Future<Output = std::result::Result<Self::Response, Self::Error>> + Send>>;
    type Response = Response<Body>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<std::result::Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, req: Request<Body>) -> Self::Future {
        let (parts, body) = req.into_parts();
        let method = parts.method;
        let uri = parts.uri;

        // Closed by default: until pair verify has completed on this connection, only pairing and identify are
        // answered. `controller_id` is set once, by the encrypted stream, after a successful pair verify. Identify
        // refuses itself once the accessory is paired.
        let open = matches!(uri.path(), "/pair-setup" | "/pair-verify" | "/identify");
        if !open
            && self
                .controller_id
                .read()
                .expect("reading controller_id")
                .is_none()
        {
            return future::ready(unverified_response()).boxed();
        }

        let mut handler: Option<Arc<Mutex<Box<dyn HandlerExt + Send + Sync>>>> =
            match (method, uri.path()) {
                (Method::POST, "/pair-setup") => Some(self.handlers.pair_setup.clone()),
                (Method::POST, "/pair-verify") => Some(self.handlers.pair_verify.clone()),
                (Method::GET, "/accessories") => Some(self.handlers.accessories.clone()),
                (Method::GET, "/characteristics") => {
                    Some(self.handlers.get_characteristics.clone())
                }
                (Method::PUT, "/characteristics") => {
                    Some(self.handlers.put_characteristics.clone())
                }
                (Method::POST, "/pairings") => Some(self.handlers.pairings.clone()),
                (Method::POST, "/resource") => Some(self.handlers.resource.clone()),
                (Method::POST, "/identify") => Some(self.handlers.identify.clone()),
                _ => None,
            };

        let controller_id = self.controller_id.clone();
        let event_subscriptions = self.event_subscriptions.clone();
        let config = self.config.clone();
        let storage = self.storage.clone();
        let accessory_database = self.accessory_database.clone();
        let event_emitter = self.event_emitter.clone();

        let fut = async move {
            // A session lasts no longer than its pairing: a removed controller is refused at its next request.
            if !open {
                let controller = *controller_id.read().expect("reading controller_id");
                if let Some(id) = controller {
                    if storage.lock().await.load_pairing(&id).await.is_err() {
                        return unverified_response();
                    }
                }
            }
            match handler.take() {
                Some(handler) => {
                    handler
                        .lock()
                        .await
                        .handle(
                            uri,
                            body,
                            controller_id,
                            event_subscriptions,
                            config,
                            storage,
                            accessory_database,
                            event_emitter,
                        )
                        .await
                }
                None => future::ready(status_response(StatusCode::NOT_FOUND)).await,
            }
        }
        .boxed();

        fut
    }
}

#[derive(Clone)]
pub struct Server {
    config: pointer::Config,
    storage: pointer::Storage,
    accessory_database: pointer::AccessoryDatabase,
    event_emitter: pointer::EventEmitter,
    mdns_responder: pointer::MdnsResponder,
    shared_pair_setup: SharedPairSetup,
    /// Counts the requests to stop. The accept loop and every connection end when it changes.
    stop: watch::Sender<u64>,
}

impl Server {
    pub fn new(
        config: pointer::Config,
        storage: pointer::Storage,
        accessory_database: pointer::AccessoryDatabase,
        event_emitter: pointer::EventEmitter,
        mdns_responder: pointer::MdnsResponder,
    ) -> Self {
        Server {
            config,
            storage,
            accessory_database,
            event_emitter,
            mdns_responder,
            shared_pair_setup: SharedPairSetup::default(),
            stop: watch::Sender::new(0),
        }
    }

    #[cfg(test)]
    pub(crate) async fn listener_count(&self) -> usize {
        self.event_emitter.lock().await.listener_count()
    }

    /// Ends the running accept loop and closes every open connection.
    pub fn stop(&self) {
        self.stop.send_modify(|requests| *requests += 1);
    }

    pub fn run_handle(&self) -> BoxFuture<'_, Result<()>> {
        let config = self.config.clone();
        let storage = self.storage.clone();
        let accessory_database = self.accessory_database.clone();
        let event_emitter = self.event_emitter.clone();
        let mdns_responder = self.mdns_responder.clone();
        let shared_pair_setup = self.shared_pair_setup.clone();
        let stop = self.stop.clone();

        async move {
            let mut stopped = stop.subscribe();

            let config_lock = config.lock().await;
            let socket_addr = SocketAddr::new(config_lock.host, config_lock.port);
            drop(config_lock);

            info!("binding TCP listener on {}", socket_addr);
            let listener = TcpListener::bind(socket_addr).await?;

            mdns_responder.lock().await.update_records().await;

            loop {
                let (stream, peer_addr) = {
                    let accepted = Box::pin(next_connection(|| listener.accept()));
                    match future::select(accepted, Box::pin(stopped.changed())).await {
                        Either::Left((connection, _)) => connection,
                        Either::Right(_) => break,
                    }
                };

                debug!("incoming TCP stream from {}", peer_addr);

                let (
                    encrypted_stream,
                    stream_incoming,
                    stream_outgoing,
                    session_sender,
                    incoming_waker,
                    outgoing_waker,
                ) = EncryptedStream::new(stream);
                let stream_wrapper = StreamWrapper::new(
                    stream_incoming,
                    stream_outgoing.clone(),
                    incoming_waker,
                    outgoing_waker,
                );
                let event_subscriptions = Arc::new(Mutex::new(vec![]));

                let api = Api::new(
                    encrypted_stream.controller_id.clone(),
                    event_subscriptions.clone(),
                    config.clone(),
                    storage.clone(),
                    accessory_database.clone(),
                    event_emitter.clone(),
                    session_sender,
                    shared_pair_setup.clone(),
                );

                let controller_id = encrypted_stream.controller_id.clone();
                let connection_number = connection_id(&event_subscriptions);
                let database = accessory_database.clone();
                let database_at_close = accessory_database.clone();
                let listener_id = event_emitter
                    .lock()
                    .await
                    .add_listener(Box::new(move |event| {
                        let event_subscriptions_ = event_subscriptions.clone();
                        let stream_outgoing_ = stream_outgoing.clone();
                        let controller = *controller_id.read().expect("reading controller_id");
                        let database = database.clone();
                        async move {
                            match *event {
                                // A removed controller is sent nothing more.
                                Event::ControllerUnpaired { id } if controller == Some(id) => {
                                    event_subscriptions_.lock().await.clear();
                                    // On a task of its own: ending something may emit events, which waits for this one.
                                    tokio::spawn(async move {
                                        database
                                            .lock()
                                            .await
                                            .connection_ended(connection_number)
                                            .await;
                                    });
                                }
                                Event::CharacteristicValueChanged {
                                    aid,
                                    iid,
                                    ref value,
                                } => {
                                    let mut dropped_subscriptions = vec![];
                                    for (i, &(s_aid, s_iid)) in
                                        event_subscriptions_.lock().await.iter().enumerate()
                                    {
                                        if s_aid == aid && s_iid == iid {
                                            let event = EventObject {
                                                aid,
                                                iid,
                                                value: value.clone(),
                                            };
                                            let event_res = event_response(vec![event])
                                                .expect("couldn't create event response");
                                            if stream_outgoing_.unbounded_send(event_res).is_err() {
                                                dropped_subscriptions.push(i);
                                            }
                                        }
                                    }
                                    let mut ev = event_subscriptions_.lock().await;
                                    for s in dropped_subscriptions {
                                        ev.remove(s);
                                    }
                                }
                                _ => {}
                            }
                        }
                        .boxed()
                    }));

                let mut http = Http::new();
                http.http1_only(true);
                http.http1_half_close(true);
                http.http1_keep_alive(true);
                http.http1_preserve_header_case(true);

                // Both halves of the connection are dropped, which closes the socket, when the server is stopped.
                let mut closed = stopped.clone();
                tokio::spawn(async move {
                    let stream = encrypted_stream.map_err(|e| error!("{:?}", e));
                    let _ = future::select(Box::pin(stream), Box::pin(closed.changed())).await;
                });
                let mut closed = stopped.clone();
                let connection = http
                    .serve_connection(stream_wrapper, api)
                    .map_err(|e| error!("{:?}", e));
                let event_emitter_ = event_emitter.clone();
                tokio::spawn(async move {
                    // Ended or failed, the connection will never want another event.
                    let _ = future::select(Box::pin(connection), Box::pin(closed.changed())).await;
                    event_emitter_.lock().await.remove_listener(listener_id);
                    database_at_close
                        .lock()
                        .await
                        .connection_ended(connection_number)
                        .await;
                });
            }

            info!("server stopped");
            Ok(())
        }
        .boxed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;

    /// Keeps the messages logged at error level.
    struct ErrorLog(StdMutex<Vec<String>>);

    impl log::Log for ErrorLog {
        fn enabled(&self, metadata: &log::Metadata) -> bool {
            metadata.level() == log::Level::Error
        }

        fn log(&self, record: &log::Record) {
            if self.enabled(record.metadata()) {
                self.0.lock().unwrap().push(record.args().to_string());
            }
        }

        fn flush(&self) {}
    }

    static ERRORS: ErrorLog = ErrorLog(StdMutex::new(Vec::new()));

    #[tokio::test]
    async fn a_failed_accept_is_logged_and_retried() {
        log::set_logger(&ERRORS).expect("no other test sets a logger");
        log::set_max_level(log::LevelFilter::Error);
        let client_errors = || {
            vec![
                Err(io::Error::from(io::ErrorKind::InvalidInput)),
                Err(io::Error::from(io::ErrorKind::ConnectionAborted)),
                Err(io::Error::from(io::ErrorKind::ConnectionReset)),
            ]
        };

        // A client's own failure is retried at once.
        let mut results: Vec<io::Result<u8>> = (0..10).flat_map(|_| client_errors()).collect();
        results.insert(0, Ok(7));
        let start = std::time::Instant::now();
        let connection =
            next_connection(|| future::ready(results.pop().expect("accept called too often")))
                .await;
        assert_eq!(connection, 7);
        assert!(start.elapsed() < ACCEPT_RETRY_DELAY);

        // Anything else, such as running out of file descriptors, is retried after a pause.
        let mut results = vec![
            Ok(8),
            Err(io::Error::other("too many open files")),
            Err(io::Error::other("no memory")),
        ];
        let start = std::time::Instant::now();
        let connection =
            next_connection(|| future::ready(results.pop().expect("accept called too often")))
                .await;
        assert_eq!(connection, 8);
        assert!(start.elapsed() >= 2 * ACCEPT_RETRY_DELAY);

        let logged = ERRORS
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|m| m.starts_with("accepting a connection failed"))
            .count();
        assert_eq!(logged, 32);
    }
}
