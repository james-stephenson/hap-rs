use byteorder::{ByteOrder, LittleEndian};
use bytes::{Buf, BytesMut};
use chacha20poly1305::{
    ChaCha20Poly1305,
    aead::{AeadInPlace, KeyInit},
};
use generic_array::GenericArray;

use futures::{
    Stream,
    channel::{
        mpsc::{self, UnboundedReceiver, UnboundedSender},
        oneshot,
    },
    io::Error,
};
use log::{debug, error};
use std::{
    cmp::min,
    future::Future,
    io::{self, ErrorKind},
    pin::Pin,
    sync::{Arc, Mutex, RwLock},
    task::{Context, Poll, Waker},
};
use tokio::{
    io::{AsyncRead, AsyncWrite, ReadBuf},
    net::TcpStream,
};
use uuid::Uuid;

use crate::Result;

#[derive(Debug)]
pub struct StreamWrapper {
    incoming_receiver: UnboundedReceiver<Vec<u8>>,
    outgoing_sender: UnboundedSender<Vec<u8>>,
    incoming_waker: Arc<Mutex<Option<Waker>>>,
    outgoing_waker: Arc<Mutex<Option<Waker>>>,
    incoming_buf: BytesMut,
}

impl StreamWrapper {
    pub fn new(
        incoming_receiver: UnboundedReceiver<Vec<u8>>,
        outgoing_sender: UnboundedSender<Vec<u8>>,
        incoming_waker: Arc<Mutex<Option<Waker>>>,
        outgoing_waker: Arc<Mutex<Option<Waker>>>,
    ) -> StreamWrapper {
        StreamWrapper {
            incoming_receiver,
            outgoing_sender,
            incoming_waker,
            outgoing_waker,
            incoming_buf: BytesMut::new(),
        }
    }

    fn poll_receiver(&mut self, cx: &mut Context) -> Poll<usize> {
        debug!("polling incoming TCP stream receiver");

        match Stream::poll_next(Pin::new(&mut self.incoming_receiver), cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(Some(incoming)) => {
                let r_len = incoming.len();
                self.incoming_buf.extend_from_slice(&incoming);

                debug!("received {} Bytes on incoming TCP stream receiver", r_len);

                Poll::Ready(r_len)
            }
            Poll::Ready(None) => {
                debug!("received 0 Bytes on incoming TCP stream receiver");
                Poll::Ready(0)
            }
        }
    }
}

impl AsyncRead for StreamWrapper {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context,
        buf: &mut ReadBuf,
    ) -> Poll<std::result::Result<(), io::Error>> {
        let stream_wrapper = Pin::into_inner(self);

        // What an earlier, smaller read left over is handed out before anything more is waited for.
        let received = if stream_wrapper.incoming_buf.is_empty() {
            stream_wrapper.poll_receiver(cx)
        } else {
            Poll::Ready(stream_wrapper.incoming_buf.len())
        };

        match received {
            Poll::Pending => Poll::Pending,
            Poll::Ready(_r_len) => {
                let r_len = min(buf.remaining(), stream_wrapper.incoming_buf.len());
                buf.put_slice(&stream_wrapper.incoming_buf[..r_len]);
                stream_wrapper.incoming_buf.advance(r_len);

                if let Some(waker) = stream_wrapper
                    .outgoing_waker
                    .lock()
                    .expect("accessing outgoing_waker")
                    .take()
                {
                    waker.wake()
                }
                if let Some(waker) = stream_wrapper
                    .incoming_waker
                    .lock()
                    .expect("accessing incoming_waker")
                    .take()
                {
                    waker.wake()
                }

                Poll::Ready(Ok(()))
            }
        }
    }
}

impl AsyncWrite for StreamWrapper {
    fn poll_write(
        self: Pin<&mut Self>,
        _cx: &mut Context,
        buf: &[u8],
    ) -> Poll<std::result::Result<usize, io::Error>> {
        let stream_wrapper = Pin::into_inner(self);

        debug!("writing {} Bytes to outgoing TCP stream sender", buf.len());

        stream_wrapper
            .outgoing_sender
            .unbounded_send(buf.to_vec())
            .map_err(|_| io::Error::other("couldn't write"))?;

        if let Some(waker) = stream_wrapper
            .outgoing_waker
            .lock()
            .expect("accessing outgoing_waker")
            .take()
        {
            waker.wake()
        }
        if let Some(waker) = stream_wrapper
            .incoming_waker
            .lock()
            .expect("accessing incoming_waker")
            .take()
        {
            waker.wake()
        }

        let w_len = buf.len();

        debug!("wrote {} Bytes to outgoing TCP stream sender", w_len);

        Poll::Ready(Ok(w_len))
    }

    fn poll_flush(
        self: Pin<&mut Self>,
        _cx: &mut Context,
    ) -> Poll<std::result::Result<(), io::Error>> {
        // let stream_wrapper = Pin::into_inner(self);
        // Poll::Ready(Write::flush(stream_wrapper))
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(
        self: Pin<&mut Self>,
        _cx: &mut Context,
    ) -> Poll<std::result::Result<(), io::Error>> {
        Poll::Ready(Ok(()))
    }
}

/// The length prefix of a frame, which is also its additional authenticated data.
const AAD_LEN: usize = 2;
const AUTH_TAG_LEN: usize = 16;
const FRAME_DATA_MAX_LEN: usize = 1024;

#[derive(Debug)]
pub struct Session {
    pub controller_id: Uuid,
    pub shared_secret: [u8; 32],
}

#[derive(Debug)]
pub struct EncryptedStream {
    stream: TcpStream,
    incoming_sender: UnboundedSender<Vec<u8>>,
    outgoing_receiver: UnboundedReceiver<Vec<u8>>,
    incoming_waker: Arc<Mutex<Option<Waker>>>,
    outgoing_waker: Arc<Mutex<Option<Waker>>>,
    session_receiver: oneshot::Receiver<Session>,
    pub controller_id: Arc<RwLock<Option<Uuid>>>,
    shared_secret: Option<[u8; 32]>,
    decrypt_count: u64,
    encrypt_count: u64,
    /// Bytes read from the socket that do not yet make a whole frame.
    encrypted_buf: BytesMut,
    /// Decrypted bytes the reader has not taken yet.
    decrypted_buf: BytesMut,
    /// Bytes ready for the socket that it has not accepted yet. Each frame is encrypted once, because both sides count
    /// frames for the nonce.
    unsent: BytesMut,
}

impl EncryptedStream {
    #[allow(clippy::type_complexity)] // the parts of one new stream
    pub fn new(
        stream: TcpStream,
    ) -> (
        EncryptedStream,
        UnboundedReceiver<Vec<u8>>,
        UnboundedSender<Vec<u8>>,
        oneshot::Sender<Session>,
        Arc<Mutex<Option<Waker>>>,
        Arc<Mutex<Option<Waker>>>,
    ) {
        let (sender, receiver) = oneshot::channel();
        let (incoming_sender, incoming_receiver) = mpsc::unbounded();
        let (outgoing_sender, outgoing_receiver) = mpsc::unbounded();
        let incoming_waker = Arc::new(Mutex::new(None));
        let outgoing_waker = Arc::new(Mutex::new(None));
        (
            EncryptedStream {
                stream,
                incoming_sender,
                outgoing_receiver,
                incoming_waker: incoming_waker.clone(),
                outgoing_waker: outgoing_waker.clone(),
                session_receiver: receiver,
                controller_id: Arc::new(RwLock::new(None)),
                shared_secret: None,
                decrypt_count: 0,
                encrypt_count: 0,
                encrypted_buf: BytesMut::new(),
                decrypted_buf: BytesMut::new(),
                unsent: BytesMut::new(),
            },
            incoming_receiver,
            outgoing_sender,
            sender,
            incoming_waker,
            outgoing_waker,
        )
    }

    /// Decrypts the next frame, if the whole of it has arrived.
    fn decrypt_frame(&mut self, shared_secret: &[u8; 32]) -> std::result::Result<bool, io::Error> {
        if self.encrypted_buf.len() < AAD_LEN {
            return Ok(false);
        }
        let data_len = LittleEndian::read_u16(&self.encrypted_buf[..AAD_LEN]) as usize;
        if data_len > FRAME_DATA_MAX_LEN {
            return Err(io::Error::new(ErrorKind::InvalidData, "frame too long"));
        }
        let frame_len = AAD_LEN + data_len + AUTH_TAG_LEN;
        if self.encrypted_buf.len() < frame_len {
            return Ok(false);
        }

        let frame = self.encrypted_buf.split_to(frame_len);
        let (aad, rest) = frame.split_at(AAD_LEN);
        let (data, auth_tag) = rest.split_at(data_len);
        let decrypted = decrypt_chunk(shared_secret, aad, data, auth_tag, &mut self.decrypt_count)
            .map_err(|_| io::Error::new(ErrorKind::InvalidData, "decryption failed"))?;
        self.decrypted_buf.extend_from_slice(&decrypted);

        Ok(true)
    }

    /// Adds data to the bytes waiting for the socket, encrypted in frames once the session has started.
    fn queue(&mut self, data: &[u8]) -> std::result::Result<(), io::Error> {
        let Some(shared_secret) = self.shared_secret else {
            self.unsent.extend_from_slice(data);
            return Ok(());
        };
        for part in data.chunks(FRAME_DATA_MAX_LEN) {
            let (aad, encrypted, auth_tag) =
                encrypt_chunk(&shared_secret, part, &mut self.encrypt_count)
                    .map_err(|_| io::Error::other("encryption failed"))?;
            self.unsent.extend_from_slice(&aad);
            self.unsent.extend_from_slice(&encrypted);
            self.unsent.extend_from_slice(&auth_tag);
        }
        Ok(())
    }

    /// Writes waiting bytes until none are left, or the socket cannot take more and will wake the task when it can.
    fn poll_unsent(&mut self, cx: &mut Context) -> Poll<std::result::Result<(), io::Error>> {
        while !self.unsent.is_empty() {
            match Pin::new(&mut self.stream).poll_write(cx, &self.unsent) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Ok(0)) => return Poll::Ready(Err(ErrorKind::WriteZero.into())),
                Poll::Ready(Ok(written)) => self.unsent.advance(written),
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
            }
        }
        Poll::Ready(Ok(()))
    }

    fn poll_outgoing(
        self: Pin<&mut Self>,
        cx: &mut Context,
    ) -> Poll<std::result::Result<(), io::Error>> {
        let encrypted_stream = Pin::into_inner(self);
        loop {
            // Take no more from the channel while the socket still has to accept what is queued.
            match encrypted_stream.poll_unsent(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => {
                    error!("error writing to outgoing stream: {}", e);
                    return Poll::Ready(Err(e));
                }
                Poll::Ready(Ok(())) => {}
            }
            match Stream::poll_next(Pin::new(&mut encrypted_stream.outgoing_receiver), cx) {
                Poll::Pending => {
                    *encrypted_stream
                        .outgoing_waker
                        .lock()
                        .expect("setting outgoing_waker") = Some(cx.waker().clone());
                    return Poll::Pending;
                }
                Poll::Ready(Some(data)) => {
                    debug!("writing {} Bytes to outgoing TCP stream", data.len());
                    encrypted_stream.queue(&data)?;
                }
                Poll::Ready(None) => {
                    debug!("outgoing TCP stream ended");

                    return Poll::Ready(Ok(()));
                }
            }
        }
    }

    fn poll_incoming(
        self: Pin<&mut Self>,
        cx: &mut Context,
    ) -> Poll<std::result::Result<(), io::Error>> {
        let encrypted_stream = Pin::into_inner(self);

        let mut data_inner = [0; 1536];
        let mut data = ReadBuf::new(&mut data_inner);

        loop {
            match AsyncRead::poll_read(Pin::new(encrypted_stream), cx, &mut data) {
                Poll::Pending => {
                    *encrypted_stream
                        .incoming_waker
                        .lock()
                        .expect("setting incoming_waker") = Some(cx.waker().clone());
                    return Poll::Pending;
                }
                Poll::Ready(Err(e)) => match e.kind() {
                    ErrorKind::WouldBlock => {
                        *encrypted_stream
                            .incoming_waker
                            .lock()
                            .expect("setting incoming_waker") = Some(cx.waker().clone());
                        return Poll::Pending;
                    }
                    _ => {
                        return Poll::Ready(Err(e));
                    }
                },
                Poll::Ready(Ok(())) => {
                    let data_filled = data.filled();

                    if data_filled.is_empty() {
                        return Poll::Ready(Ok(()));
                    }

                    encrypted_stream
                        .incoming_sender
                        .unbounded_send(data_filled.to_vec())
                        .map_err(|_| io::Error::other("couldn't send incoming data"))?;

                    data.clear();
                }
            }
        }
    }
}

impl Future for EncryptedStream {
    type Output = std::result::Result<(), io::Error>;

    #[allow(unused_must_use)]
    fn poll(self: Pin<&mut Self>, cx: &mut Context) -> Poll<Self::Output> {
        let encrypted_stream = Pin::into_inner(self);
        EncryptedStream::poll_outgoing(Pin::new(encrypted_stream), cx)?;
        EncryptedStream::poll_incoming(Pin::new(encrypted_stream), cx)
    }
}

impl AsyncRead for EncryptedStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context,
        buf: &mut ReadBuf,
    ) -> Poll<std::result::Result<(), io::Error>> {
        let encrypted_stream = Pin::into_inner(self);

        if encrypted_stream.shared_secret.is_none() {
            match encrypted_stream.session_receiver.try_recv() {
                Ok(Some(session)) => {
                    *encrypted_stream
                        .controller_id
                        .write()
                        .expect("setting controller_id") = Some(session.controller_id);
                    encrypted_stream.shared_secret = Some(session.shared_secret);
                }
                _ => {
                    return AsyncRead::poll_read(Pin::new(&mut encrypted_stream.stream), cx, buf);
                }
            }
        }
        let shared_secret = encrypted_stream
            .shared_secret
            .expect("the session has started");

        // TCP splits and joins frames as it likes, so decrypt whatever whole frames have arrived and keep the rest.
        loop {
            if !encrypted_stream.decrypted_buf.is_empty() {
                let len = min(buf.remaining(), encrypted_stream.decrypted_buf.len());
                buf.put_slice(&encrypted_stream.decrypted_buf.split_to(len));
                return Poll::Ready(Ok(()));
            }
            if encrypted_stream.decrypt_frame(&shared_secret)? {
                continue;
            }

            let mut chunk = [0; FRAME_DATA_MAX_LEN + AAD_LEN + AUTH_TAG_LEN];
            let mut read = ReadBuf::new(&mut chunk);
            match Pin::new(&mut encrypted_stream.stream).poll_read(cx, &mut read) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                // The controller closed the connection.
                Poll::Ready(Ok(())) if read.filled().is_empty() => return Poll::Ready(Ok(())),
                Poll::Ready(Ok(())) => encrypted_stream
                    .encrypted_buf
                    .extend_from_slice(read.filled()),
            }
        }
    }
}

impl AsyncWrite for EncryptedStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context,
        buf: &[u8],
    ) -> Poll<std::result::Result<usize, Error>> {
        let encrypted_stream = Pin::into_inner(self);

        match encrypted_stream.poll_unsent(cx) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
            Poll::Ready(Ok(())) => {}
        }
        encrypted_stream.queue(buf)?;
        // What the socket does not take now stays queued.
        if let Poll::Ready(Err(e)) = encrypted_stream.poll_unsent(cx) {
            return Poll::Ready(Err(e));
        }

        Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context) -> Poll<std::result::Result<(), Error>> {
        let encrypted_stream = Pin::into_inner(self);

        match encrypted_stream.poll_unsent(cx) {
            Poll::Ready(Ok(())) => {
                AsyncWrite::poll_flush(Pin::new(&mut encrypted_stream.stream), cx)
            }
            other => other,
        }
    }

    fn poll_shutdown(
        self: Pin<&mut Self>,
        _cx: &mut Context,
    ) -> Poll<std::result::Result<(), Error>> {
        Poll::Ready(Ok(()))
    }
}

fn decrypt_chunk(
    shared_secret: &[u8; 32],
    aad: &[u8],
    data: &[u8],
    auth_tag: &[u8],
    count: &mut u64,
) -> Result<Vec<u8>> {
    let read_key = compute_read_key(shared_secret)?;
    let aead = ChaCha20Poly1305::new(GenericArray::from_slice(&read_key).as_0_14());

    let mut nonce = vec![0; 4];
    let mut suffix = vec![0; 8];
    LittleEndian::write_u64(&mut suffix, *count);
    nonce.extend(suffix);
    *count += 1;

    let mut buffer = Vec::new();
    buffer.extend_from_slice(data);
    aead.decrypt_in_place_detached(
        GenericArray::from_slice(&nonce).as_0_14(),
        aad,
        &mut buffer,
        GenericArray::from_slice(auth_tag).as_0_14(),
    )?;

    Ok(buffer)
}

fn encrypt_chunk(
    shared_secret: &[u8; 32],
    data: &[u8],
    count: &mut u64,
) -> Result<([u8; 2], Vec<u8>, [u8; 16])> {
    let write_key = compute_write_key(shared_secret)?;
    let chachakey = GenericArray::from_slice(&write_key);
    let aead = ChaCha20Poly1305::new(chachakey.as_0_14());

    let mut nonce = vec![0; 4];
    let mut suffix = vec![0; 8];
    LittleEndian::write_u64(&mut suffix, *count);
    nonce.extend(suffix);
    *count += 1;

    let mut aad = [0; 2];
    LittleEndian::write_u16(&mut aad, data.len() as u16);

    let mut buffer = Vec::new();
    buffer.extend_from_slice(data);
    let auth_tag = aead.encrypt_in_place_detached(
        GenericArray::from_slice(&nonce).as_0_14(),
        &aad,
        &mut buffer,
    )?;

    Ok((aad, buffer, auth_tag.into()))
}

fn compute_read_key(shared_secret: &[u8; 32]) -> Result<[u8; 32]> {
    compute_key(shared_secret, b"Control-Write-Encryption-Key")
}

fn compute_write_key(shared_secret: &[u8; 32]) -> Result<[u8; 32]> {
    compute_key(shared_secret, b"Control-Read-Encryption-Key")
}

fn compute_key(shared_secret: &[u8; 32], info: &[u8]) -> Result<[u8; 32]> {
    super::hkdf_extract_and_expand(b"Control-Salt", shared_secret, info)
}

#[cfg(test)]
mod tests {
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    use super::*;

    const SECRET: [u8; 32] = [7; 32];

    /// Connects a controller to an `EncryptedStream` whose session is already established.
    async fn connect() -> (
        TcpStream,
        UnboundedReceiver<Vec<u8>>,
        UnboundedSender<Vec<u8>>,
    ) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let controller = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (stream, _) = listener.accept().await.unwrap();
        let (encrypted_stream, incoming, outgoing, session_sender, _, _) =
            EncryptedStream::new(stream);
        session_sender
            .send(Session {
                controller_id: Uuid::nil(),
                shared_secret: SECRET,
            })
            .unwrap();
        tokio::spawn(encrypted_stream);
        (controller, incoming, outgoing)
    }

    /// Encrypts a message as a controller does. The keys of the two directions are swapped on the other side.
    fn controller_frames(message: &[u8]) -> Vec<u8> {
        let key = compute_read_key(&SECRET).unwrap();
        let aead = ChaCha20Poly1305::new(GenericArray::from_slice(&key).as_0_14());
        let mut frames = Vec::new();
        for (count, data) in message.chunks(FRAME_DATA_MAX_LEN).enumerate() {
            let mut nonce = [0; 12];
            LittleEndian::write_u64(&mut nonce[4..], count as u64);
            let aad = (data.len() as u16).to_le_bytes();
            let mut buffer = data.to_vec();
            let auth_tag = aead
                .encrypt_in_place_detached(
                    GenericArray::from_slice(&nonce).as_0_14(),
                    &aad,
                    &mut buffer,
                )
                .unwrap();
            frames.extend_from_slice(&aad);
            frames.extend_from_slice(&buffer);
            frames.extend_from_slice(&auth_tag);
        }
        frames
    }

    async fn receive(incoming: &mut UnboundedReceiver<Vec<u8>>, len: usize) -> Vec<u8> {
        use futures::StreamExt;

        let mut message = Vec::new();
        while message.len() < len {
            let next = tokio::time::timeout(std::time::Duration::from_secs(5), incoming.next());
            message.extend(next.await.expect("the message is incomplete").unwrap());
        }
        message
    }

    fn message(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    #[tokio::test]
    async fn requests_of_several_frames_are_read() {
        for len in [1, 1024, 1025, 5000] {
            let (mut controller, mut incoming, _outgoing) = connect().await;
            controller
                .write_all(&controller_frames(&message(len)))
                .await
                .unwrap();
            assert_eq!(receive(&mut incoming, len).await, message(len));
        }
    }

    #[tokio::test]
    async fn one_read_can_end_a_frame_and_hold_the_next() {
        let (mut controller, mut incoming, _outgoing) = connect().await;
        // the second write ends the first frame and holds all of the next one
        let mut frames = controller_frames(&message(1034));
        let rest = frames.split_off(600);
        controller.write_all(&frames).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        controller.write_all(&rest).await.unwrap();
        assert_eq!(receive(&mut incoming, 1034).await, message(1034));
    }

    #[tokio::test]
    async fn frames_can_arrive_in_pieces() {
        let (mut controller, mut incoming, _outgoing) = connect().await;
        controller.set_nodelay(true).unwrap();
        for piece in controller_frames(&message(1500)).chunks(97) {
            controller.write_all(piece).await.unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        }
        assert_eq!(receive(&mut incoming, 1500).await, message(1500));
    }

    #[tokio::test]
    async fn long_responses_are_sent_completely() {
        // more than the socket buffers hold, so the stream has to wait for the controller
        let expected = message(4_000_000);
        let (mut controller, mut incoming, outgoing) = connect().await;
        // the session starts with the first request
        controller
            .write_all(&controller_frames(b"x"))
            .await
            .unwrap();
        receive(&mut incoming, 1).await;
        outgoing.unbounded_send(expected.clone()).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;

        let key = compute_write_key(&SECRET).unwrap();
        let aead = ChaCha20Poly1305::new(GenericArray::from_slice(&key).as_0_14());
        let mut received = Vec::new();
        let mut count = 0_u64;
        while received.len() < expected.len() {
            let mut aad = [0; AAD_LEN];
            tokio::time::timeout(
                std::time::Duration::from_secs(5),
                controller.read_exact(&mut aad),
            )
            .await
            .unwrap_or_else(|_| {
                panic!(
                    "stopped after {} of {} bytes",
                    received.len(),
                    expected.len()
                )
            })
            .unwrap();
            let mut data = vec![0; u16::from_le_bytes(aad) as usize];
            assert!(
                data.len() <= FRAME_DATA_MAX_LEN,
                "the frames are damaged after {} bytes",
                received.len()
            );
            controller.read_exact(&mut data).await.unwrap();
            let mut auth_tag = [0; AUTH_TAG_LEN];
            controller.read_exact(&mut auth_tag).await.unwrap();
            let mut nonce = [0; 12];
            LittleEndian::write_u64(&mut nonce[4..], count);
            aead.decrypt_in_place_detached(
                GenericArray::from_slice(&nonce).as_0_14(),
                &aad,
                &mut data,
                GenericArray::from_slice(&auth_tag).as_0_14(),
            )
            .unwrap();
            received.extend(data);
            count += 1;
        }
        assert!(received == expected, "the data is damaged");
    }
}
