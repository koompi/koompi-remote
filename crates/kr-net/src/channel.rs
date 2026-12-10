//! End-to-end encrypted session channel: Noise XX handshake, identity binding,
//! fragmentation/reassembly of `SessionMsg`s, and the split sender/receiver.
//!
//! Wire format after the relay hello (all frames are `u32` BE length + bytes):
//!
//! 1. Noise XX handshake messages (`-> e`, `<- e, ee, s, es`, `-> s, se`) with
//!    prologue `"koompi-remote/v1/noise\0" || relay token`.
//! 2. Noise transport messages (≤ 65 535 bytes). Each decrypts to a *chunk*:
//!    `flags: u8` (bit 0 = final chunk of a message, other bits must be 0)
//!    followed by up to 65 518 bytes of a postcard-encoded `SessionMsg`.
//!    A message is the concatenation of its chunks; chunks of different
//!    messages are never interleaved.
//! 3. The first message each side sends is `SessionMsg::Identity`, an ed25519
//!    signature over `CHANNEL_BINDING_CONTEXT || role || handshake_hash`
//!    (role = `'I'` viewer / `'R'` host). Each side checks the key equals the
//!    one the rendezvous server reported and the signature is valid.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use kr_proto::PeerId;
use kr_proto::rendezvous::RelayToken;
use kr_proto::session::SessionMsg;
use snow::StatelessTransportState;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, BufReader, BufWriter, ReadHalf, WriteHalf};
use tokio::sync::{Notify, mpsc, oneshot};

use crate::NetError;
use crate::framing::{read_frame, write_frame};
use crate::identity::{CHANNEL_BINDING_CONTEXT, Identity, peer_id_for_key, verify_parts};

/// Noise protocol name used for every session.
pub const NOISE_PARAMS: &str = "Noise_XX_25519_ChaChaPoly_BLAKE2s";
/// Max Noise transport message (ciphertext incl. tag).
pub const NOISE_MAX_MSG_LEN: usize = 65_535;
const NOISE_TAG_LEN: usize = 16;
/// Max plaintext per Noise message (65 519 bytes) — one chunk incl. its 1-byte header.
pub const MAX_CHUNK_PLAINTEXT: usize = NOISE_MAX_MSG_LEN - NOISE_TAG_LEN;
const CHUNK_HEADER_LEN: usize = 1;
const MAX_CHUNK_DATA: usize = MAX_CHUNK_PLAINTEXT - CHUNK_HEADER_LEN;
const FLAG_FINAL: u8 = 0x01;
/// Upper bound on one encoded `SessionMsg` after reassembly (64 MiB). Also the
/// default receive limit; [`SessionReceiver::set_max_message_len`] can lower it.
pub const MAX_SESSION_MSG_LEN: usize = 64 * 1024 * 1024;
/// Cap on the peer's first message (`SessionMsg::Identity`) during
/// [`establish_channel`], before the peer is authenticated.
pub const PRE_IDENTITY_MAX_LEN: usize = 64 * 1024;

const PROLOGUE_PREFIX: &[u8] = b"koompi-remote/v1/noise\0";
const OUTGOING_QUEUE: usize = 32;
const INCOMING_QUEUE: usize = 8;
const IO_BUF: usize = 128 * 1024;
/// A single frame (≤ 64 KiB) that cannot be written for this long means the
/// peer stopped reading or vanished without closing (≈ < 17 kbit/s): fail the
/// channel instead of blocking senders (and leaking the socket) forever.
pub const WRITE_STALL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);

/// Which end of the Noise handshake we are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelRole {
    /// The viewer (dials with `RelayRole::Initiator`).
    Initiator,
    /// The host being controlled (`RelayRole::Responder`).
    Responder,
}

impl ChannelRole {
    fn binding_byte(self) -> u8 {
        match self {
            ChannelRole::Initiator => b'I',
            ChannelRole::Responder => b'R',
        }
    }

    fn peer(self) -> Self {
        match self {
            ChannelRole::Initiator => ChannelRole::Responder,
            ChannelRole::Responder => ChannelRole::Initiator,
        }
    }
}

/// Options for opening a channel (see [`crate::open_viewer_channel_with`]).
#[derive(Debug, Clone)]
pub struct ChannelOptions {
    /// Initial receive limit for one reassembled message, in bytes (default
    /// and maximum [`MAX_SESSION_MSG_LEN`]). Setting it here instead of calling
    /// [`SecureChannel::set_max_message_len`] after opening closes the small
    /// window in which the reader task could accept a large first message.
    pub max_message_len: usize,
}

impl Default for ChannelOptions {
    fn default() -> Self {
        Self {
            max_message_len: MAX_SESSION_MSG_LEN,
        }
    }
}

/// An authenticated, end-to-end encrypted session channel.
///
/// Use it directly (`send` / `recv`) or [`split`](Self::split) it into a
/// cloneable [`SessionSender`] and a [`SessionReceiver`]. Background tasks own
/// the socket; the connection closes once every sender **and** the receiver
/// have been dropped (or the peer closes it).
#[derive(Debug)]
pub struct SecureChannel {
    sender: SessionSender,
    receiver: SessionReceiver,
}

impl SecureChannel {
    /// Split into a cloneable sender and the single receiver.
    pub fn split(self) -> (SessionSender, SessionReceiver) {
        (self.sender, self.receiver)
    }

    /// The peer's ed25519 public key (verified against the rendezvous-reported key).
    pub fn peer_public_key(&self) -> [u8; 32] {
        self.sender.peer_public_key
    }

    /// The peer's address, derived from its verified public key.
    pub fn peer_id(&self) -> PeerId {
        peer_id_for_key(&self.sender.peer_public_key)
    }

    /// See [`SessionSender::send`].
    pub async fn send(&self, msg: &SessionMsg) -> Result<(), NetError> {
        self.sender.send(msg).await
    }

    /// See [`SessionReceiver::recv`].
    pub async fn recv(&mut self) -> Result<Option<SessionMsg>, NetError> {
        self.receiver.recv().await
    }

    /// See [`SessionReceiver::set_max_message_len`].
    pub fn set_max_message_len(&self, len: usize) {
        self.receiver.set_max_message_len(len)
    }

    /// See [`SessionReceiver::max_message_len`].
    pub fn max_message_len(&self) -> usize {
        self.receiver.max_message_len()
    }
}

/// Sending half of a [`SecureChannel`]. Cheap to clone; any number of tasks
/// may send concurrently. Messages are written whole and in the order their
/// `send` calls enqueued them.
#[derive(Debug, Clone)]
pub struct SessionSender {
    tx: mpsc::Sender<Outgoing>,
    peer_public_key: [u8; 32],
}

#[derive(Debug)]
struct Outgoing {
    bytes: Vec<u8>,
    done: oneshot::Sender<Result<(), NetError>>,
}

impl SessionSender {
    /// Encode, fragment, encrypt and write one message.
    ///
    /// Resolves once the message has been handed to the socket (natural
    /// back-pressure for large video frames). Errors: [`NetError::MessageTooLarge`]
    /// (channel stays usable), the write's I/O error, or
    /// [`NetError::ChannelClosed`] if the channel already failed/closed.
    ///
    /// Cancel-safe in the sense that dropping the future never corrupts the
    /// stream: once enqueued, a message is always written completely.
    pub async fn send(&self, msg: &SessionMsg) -> Result<(), NetError> {
        let bytes = kr_proto::encode(msg)?;
        if bytes.len() > MAX_SESSION_MSG_LEN {
            return Err(NetError::MessageTooLarge(bytes.len()));
        }
        let (done, result) = oneshot::channel();
        self.tx
            .send(Outgoing { bytes, done })
            .await
            .map_err(|_| NetError::ChannelClosed)?;
        result.await.map_err(|_| NetError::ChannelClosed)?
    }

    /// The peer's verified ed25519 public key.
    pub fn peer_public_key(&self) -> [u8; 32] {
        self.peer_public_key
    }

    /// `true` once the writer has stopped (write error or connection gone).
    pub fn is_closed(&self) -> bool {
        self.tx.is_closed()
    }

    /// Resolves when the writer has stopped.
    pub async fn closed(&self) {
        self.tx.closed().await
    }
}

/// Receiving half of a [`SecureChannel`].
#[derive(Debug)]
pub struct SessionReceiver {
    rx: mpsc::Receiver<Result<SessionMsg, NetError>>,
    peer_public_key: [u8; 32],
    shared: Arc<RecvShared>,
    /// Messages returned by `recv` so far.
    consumed: u64,
}

/// Receive-side state shared by a [`SessionReceiver`] and its reader task.
#[derive(Debug)]
struct RecvShared {
    /// Current per-message limit (bytes), ≤ `MAX_SESSION_MSG_LEN`.
    max_len: AtomicUsize,
    /// Published by the consumer at the start of every `recv()`: it has
    /// finished handling this many messages and wants the next one.
    acked: AtomicU64,
    /// Wakes the reader when `max_len` or `acked` changes.
    wake: Notify,
}

impl SessionReceiver {
    /// Next whole message from the peer.
    ///
    /// * `Ok(Some(msg))` — a message.
    /// * `Ok(None)` — the peer closed the connection cleanly (or the channel
    ///   ended after a previously returned error).
    /// * `Err(_)` — the connection failed (I/O error, tampered data, EOF in the
    ///   middle of a message...). No further messages will follow.
    ///
    /// **Cancel-safe**: a background task reads the socket, so this can be used
    /// in `tokio::select!` without losing data.
    ///
    /// Messages from a newer peer that this build cannot decode (e.g. a
    /// `SessionMsg` variant appended later) are skipped with a warning.
    pub async fn recv(&mut self) -> Result<Option<SessionMsg>, NetError> {
        // Calling recv() means every previously returned message has been
        // handled (for a sequential consumer), so any limit change made while
        // handling them is already visible to the reader.
        self.shared.acked.store(self.consumed, Ordering::SeqCst);
        self.shared.wake.notify_one();
        match self.rx.recv().await {
            Some(Ok(msg)) => {
                self.consumed += 1;
                Ok(Some(msg))
            }
            Some(Err(e)) => Err(e),
            None => Ok(None),
        }
    }

    /// Limit the size of each incoming (reassembled) message, in bytes.
    /// Values above [`MAX_SESSION_MSG_LEN`] (the default) are clamped to it.
    ///
    /// Intended use: a small limit (e.g. 64 KiB) until the peer is authorised,
    /// then back to the default. Semantics are race-free for a consumer that
    /// handles messages one at a time: a change made while handling message
    /// *N* applies to message *N+1* and later, even though the reader task
    /// reads ahead. Concretely, when a message would exceed the limit the
    /// reader pauses (holding at most `limit` + one 64 KiB chunk) until either
    /// the limit is raised, or the consumer has handled every earlier message
    /// and calls `recv()` again — only then does `recv()` return
    /// [`NetError::MessageTooLarge`], and the channel is **closed**
    /// (subsequent calls return `Ok(None)`).
    pub fn set_max_message_len(&self, len: usize) {
        self.shared
            .max_len
            .store(len.min(MAX_SESSION_MSG_LEN), Ordering::SeqCst);
        self.shared.wake.notify_one();
    }

    /// Current per-message receive limit in bytes.
    pub fn max_message_len(&self) -> usize {
        self.shared.max_len.load(Ordering::SeqCst)
    }

    /// The peer's verified ed25519 public key.
    pub fn peer_public_key(&self) -> [u8; 32] {
        self.peer_public_key
    }
}

/// Run the Noise XX handshake and identity binding over an already-connected
/// byte stream (normally a paired relay socket), then start the channel tasks.
///
/// `expected_peer_key` is the ed25519 key the rendezvous server reported for
/// the peer; the channel is rejected with [`NetError::IdentityMismatch`] if the
/// peer proves a different key. `token` is mixed into the Noise prologue so
/// both ends must agree on the session they are setting up.
///
/// Exposed for tests and future direct (LAN / hole-punched) transports. Must
/// be called inside a Tokio runtime. Has no timeout of its own. The peer's
/// first (pre-authentication) message is capped at [`PRE_IDENTITY_MAX_LEN`].
pub async fn establish_channel<S>(
    stream: S,
    role: ChannelRole,
    identity: &Identity,
    expected_peer_key: &[u8; 32],
    token: &RelayToken,
) -> Result<SecureChannel, NetError>
where
    S: AsyncRead + AsyncWrite + Send + Unpin + 'static,
{
    establish_channel_with(
        stream,
        role,
        identity,
        expected_peer_key,
        token,
        ChannelOptions::default(),
    )
    .await
}

/// [`establish_channel`] with [`ChannelOptions`] (e.g. a small initial receive limit).
pub async fn establish_channel_with<S>(
    stream: S,
    role: ChannelRole,
    identity: &Identity,
    expected_peer_key: &[u8; 32],
    token: &RelayToken,
    options: ChannelOptions,
) -> Result<SecureChannel, NetError>
where
    S: AsyncRead + AsyncWrite + Send + Unpin + 'static,
{
    let mut stream = stream;
    let (hash, transport) = noise_handshake(&mut stream, role, token).await?;
    let transport = Arc::new(transport);

    let (read_half, write_half) = tokio::io::split(stream);
    let mut writer = NoiseWriter::new(write_half, transport.clone());
    let mut reader = NoiseReader::new(read_half, transport);

    // Identity binding: send ours, then verify theirs.
    let signature = identity.sign_channel_binding(role.binding_byte(), &hash);
    let ours = SessionMsg::Identity {
        public_key: identity.public_key(),
        signature: signature.to_vec(),
    };
    writer.write_message(&kr_proto::encode(&ours)?).await?;

    let first = reader
        .read_message(PRE_IDENTITY_MAX_LEN)
        .await?
        .ok_or_else(|| NetError::Protocol("peer closed the channel before identifying".into()))?;
    let (peer_key, peer_sig) = match kr_proto::decode::<SessionMsg>(&first) {
        Ok(SessionMsg::Identity {
            public_key,
            signature,
        }) => (public_key, signature),
        Ok(_) | Err(_) => {
            return Err(NetError::Protocol(
                "first session message must be Identity".into(),
            ));
        }
    };
    if peer_key != *expected_peer_key {
        tracing::warn!(
            expected = %peer_id_for_key(expected_peer_key),
            presented = %peer_id_for_key(&peer_key),
            "peer presented an unexpected identity key"
        );
        return Err(NetError::IdentityMismatch);
    }
    verify_parts(
        &peer_key,
        &[
            CHANNEL_BINDING_CONTEXT,
            &[role.peer().binding_byte()],
            &hash,
        ],
        &peer_sig,
    )?;

    let shared = Arc::new(RecvShared {
        max_len: AtomicUsize::new(options.max_message_len.min(MAX_SESSION_MSG_LEN)),
        acked: AtomicU64::new(0),
        wake: Notify::new(),
    });
    let (out_tx, out_rx) = mpsc::channel(OUTGOING_QUEUE);
    let (in_tx, in_rx) = mpsc::channel(INCOMING_QUEUE);
    tokio::spawn(writer_task(writer, out_rx));
    tokio::spawn(reader_task(reader, in_tx, shared.clone()));

    tracing::debug!(peer = %peer_id_for_key(&peer_key), ?role, "secure channel established");
    Ok(SecureChannel {
        sender: SessionSender {
            tx: out_tx,
            peer_public_key: peer_key,
        },
        receiver: SessionReceiver {
            rx: in_rx,
            peer_public_key: peer_key,
            shared,
            consumed: 0,
        },
    })
}

async fn noise_handshake<S>(
    stream: &mut S,
    role: ChannelRole,
    token: &RelayToken,
) -> Result<([u8; 32], StatelessTransportState), NetError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let params: snow::params::NoiseParams = NOISE_PARAMS.parse().map_err(NetError::noise)?;
    let builder = snow::Builder::new(params);
    // Fresh static X25519 key per session: authentication comes from the
    // ed25519 identity binding, not from the Noise static key.
    let keypair = builder.generate_keypair().map_err(NetError::noise)?;
    let prologue = [PROLOGUE_PREFIX, token.as_slice()].concat();
    let builder = builder
        .local_private_key(&keypair.private)
        .map_err(NetError::noise)?
        .prologue(&prologue)
        .map_err(NetError::noise)?;
    let mut hs = match role {
        ChannelRole::Initiator => builder.build_initiator(),
        ChannelRole::Responder => builder.build_responder(),
    }
    .map_err(NetError::noise)?;

    let mut msg = vec![0u8; NOISE_MAX_MSG_LEN];
    let mut payload = vec![0u8; NOISE_MAX_MSG_LEN];
    let mut frame = Vec::new();
    while !hs.is_handshake_finished() {
        if hs.is_my_turn() {
            let n = hs.write_message(&[], &mut msg).map_err(NetError::noise)?;
            write_frame(stream, &msg[..n]).await?;
            stream.flush().await?;
        } else {
            if !read_frame(stream, NOISE_MAX_MSG_LEN, &mut frame).await? {
                return Err(NetError::Protocol(
                    "connection closed during the Noise handshake".into(),
                ));
            }
            hs.read_message(&frame, &mut payload)
                .map_err(NetError::noise)?;
        }
    }
    let hash: [u8; 32] = hs
        .get_handshake_hash()
        .try_into()
        .map_err(|_| NetError::Noise("unexpected handshake hash length".into()))?;
    let transport = hs
        .into_stateless_transport_mode()
        .map_err(NetError::noise)?;
    Ok((hash, transport))
}

/// Encrypting, fragmenting writer. Owns the outgoing nonce.
struct NoiseWriter<W> {
    io: BufWriter<W>,
    transport: Arc<StatelessTransportState>,
    nonce: u64,
    plain: Vec<u8>,
    cipher: Vec<u8>,
}

impl<W: AsyncWrite + Unpin> NoiseWriter<W> {
    fn new(io: W, transport: Arc<StatelessTransportState>) -> Self {
        Self {
            io: BufWriter::with_capacity(IO_BUF, io),
            transport,
            nonce: 0,
            plain: vec![0u8; MAX_CHUNK_PLAINTEXT],
            cipher: vec![0u8; NOISE_MAX_MSG_LEN],
        }
    }

    async fn write_message(&mut self, bytes: &[u8]) -> Result<(), NetError> {
        if bytes.len() > MAX_SESSION_MSG_LEN {
            return Err(NetError::MessageTooLarge(bytes.len()));
        }
        let mut offset = 0;
        loop {
            let end = (offset + MAX_CHUNK_DATA).min(bytes.len());
            let data = &bytes[offset..end];
            let last = end == bytes.len();
            self.plain[0] = if last { FLAG_FINAL } else { 0 };
            self.plain[CHUNK_HEADER_LEN..CHUNK_HEADER_LEN + data.len()].copy_from_slice(data);
            let n = self
                .transport
                .write_message(
                    self.nonce,
                    &self.plain[..CHUNK_HEADER_LEN + data.len()],
                    &mut self.cipher,
                )
                .map_err(NetError::noise)?;
            self.nonce = self
                .nonce
                .checked_add(1)
                .ok_or_else(|| NetError::Noise("nonce exhausted".into()))?;
            tokio::time::timeout(
                WRITE_STALL_TIMEOUT,
                write_frame(&mut self.io, &self.cipher[..n]),
            )
            .await
            .map_err(|_| NetError::Timeout("peer stopped reading"))??;
            offset = end;
            if last {
                break;
            }
        }
        tokio::time::timeout(WRITE_STALL_TIMEOUT, self.io.flush())
            .await
            .map_err(|_| NetError::Timeout("peer stopped reading"))??;
        Ok(())
    }
}

/// Decrypting, reassembling reader. Owns the incoming nonce.
struct NoiseReader<R> {
    io: BufReader<R>,
    transport: Arc<StatelessTransportState>,
    nonce: u64,
    frame: Vec<u8>,
    plain: Vec<u8>,
    /// Data length of the chunk currently decrypted in `plain[1..]`.
    chunk_len: usize,
    message: Vec<u8>,
}

impl<R: AsyncRead + Unpin> NoiseReader<R> {
    fn new(io: R, transport: Arc<StatelessTransportState>) -> Self {
        Self {
            io: BufReader::with_capacity(IO_BUF, io),
            transport,
            nonce: 0,
            frame: Vec::with_capacity(NOISE_MAX_MSG_LEN),
            plain: vec![0u8; NOISE_MAX_MSG_LEN],
            chunk_len: 0,
            message: Vec::new(),
        }
    }

    /// Read and decrypt the next chunk into `plain` (data length in
    /// `chunk_len`). Returns whether it is the final chunk of a message, or
    /// `Ok(None)` on clean EOF at a message boundary.
    async fn read_chunk(&mut self) -> Result<Option<bool>, NetError> {
        if !read_frame(&mut self.io, NOISE_MAX_MSG_LEN, &mut self.frame).await? {
            if self.message.is_empty() {
                return Ok(None);
            }
            return Err(NetError::Protocol(
                "connection closed in the middle of a message".into(),
            ));
        }
        let n = self
            .transport
            .read_message(self.nonce, &self.frame, &mut self.plain)
            .map_err(|_| {
                NetError::Noise("decryption failed (corrupted or tampered data)".into())
            })?;
        self.nonce = self
            .nonce
            .checked_add(1)
            .ok_or_else(|| NetError::Noise("nonce exhausted".into()))?;
        let Some(&flags) = self.plain[..n].first() else {
            return Err(NetError::Protocol("empty chunk".into()));
        };
        if flags & !FLAG_FINAL != 0 {
            return Err(NetError::Protocol(format!(
                "unknown chunk flags {flags:#04x}"
            )));
        }
        self.chunk_len = n - CHUNK_HEADER_LEN;
        Ok(Some(flags & FLAG_FINAL != 0))
    }

    /// Size of the message so far plus the pending chunk.
    fn pending_total(&self) -> usize {
        self.message.len() + self.chunk_len
    }

    fn append_chunk(&mut self) {
        self.message
            .extend_from_slice(&self.plain[CHUNK_HEADER_LEN..CHUNK_HEADER_LEN + self.chunk_len]);
        self.chunk_len = 0;
    }

    fn take_message(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.message)
    }

    /// Next reassembled message with a fixed size limit (used before the
    /// channel tasks start); `Ok(None)` on clean EOF at a message boundary.
    async fn read_message(&mut self, limit: usize) -> Result<Option<Vec<u8>>, NetError> {
        loop {
            let Some(is_final) = self.read_chunk().await? else {
                return Ok(None);
            };
            let total = self.pending_total();
            if total > limit {
                return Err(NetError::MessageTooLarge(total));
            }
            self.append_chunk();
            if is_final {
                return Ok(Some(self.take_message()));
            }
        }
    }
}

async fn writer_task<S: AsyncWrite>(
    mut writer: NoiseWriter<WriteHalf<S>>,
    mut rx: mpsc::Receiver<Outgoing>,
) {
    while let Some(out) = rx.recv().await {
        let result = writer.write_message(&out.bytes).await;
        let failed = result.is_err();
        if let Err(e) = &result {
            tracing::debug!(error = %e, "secure channel write failed");
        }
        let _ = out.done.send(result);
        if failed {
            return;
        }
    }
    // Every sender dropped: half-close so the peer sees a clean EOF.
    let _ = writer.io.shutdown().await;
}

async fn reader_task<S: AsyncRead>(
    mut reader: NoiseReader<ReadHalf<S>>,
    tx: mpsc::Sender<Result<SessionMsg, NetError>>,
    shared: Arc<RecvShared>,
) {
    let mut delivered: u64 = 0;
    loop {
        let chunk = tokio::select! {
            // Receiver dropped: stop reading (lets the socket close).
            _ = tx.closed() => return,
            chunk = reader.read_chunk() => chunk,
        };
        let is_final = match chunk {
            Ok(Some(is_final)) => is_final,
            Ok(None) => return,
            Err(e) => {
                let _ = tx.send(Err(e)).await;
                return;
            }
        };
        match admit(&shared, reader.pending_total(), delivered, &tx).await {
            Admit::Yes => reader.append_chunk(),
            Admit::TooLarge(total) => {
                tracing::warn!(
                    len = total,
                    limit = shared.max_len.load(Ordering::SeqCst),
                    "peer message exceeds the receive limit; closing channel"
                );
                let _ = tx.send(Err(NetError::MessageTooLarge(total))).await;
                return;
            }
            Admit::Closed => return,
        }
        if !is_final {
            continue;
        }
        let bytes = reader.take_message();
        match kr_proto::decode::<SessionMsg>(&bytes) {
            Ok(msg) => {
                if tx.send(Ok(msg)).await.is_err() {
                    return;
                }
                delivered += 1;
            }
            // Authenticated by AEAD, so this is a newer/incompatible peer,
            // not corruption: skip rather than kill the session.
            Err(e) => {
                tracing::warn!(error = %e, len = bytes.len(), "skipping undecodable session message")
            }
        }
    }
}

enum Admit {
    Yes,
    TooLarge(usize),
    Closed,
}

/// Decide whether a message of `total` bytes (so far) may keep growing.
///
/// Over the limit, wait — holding at most the limit plus one chunk — until the
/// limit is raised or the consumer has handled all `delivered` messages and is
/// asking for more (then the limit is final and the message is refused).
async fn admit(
    shared: &RecvShared,
    total: usize,
    delivered: u64,
    tx: &mpsc::Sender<Result<SessionMsg, NetError>>,
) -> Admit {
    if total <= shared.max_len.load(Ordering::SeqCst) {
        return Admit::Yes;
    }
    loop {
        let notified = shared.wake.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        let caught_up = shared.acked.load(Ordering::SeqCst) >= delivered;
        // Re-read the limit *after* observing `acked`: changes made before the
        // consumer's recv() call are visible now.
        if total <= shared.max_len.load(Ordering::SeqCst) {
            return Admit::Yes;
        }
        if caught_up {
            return Admit::TooLarge(total);
        }
        tokio::select! {
            _ = tx.closed() => return Admit::Closed,
            _ = &mut notified => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kr_proto::session::{FrameRect, VideoCodec, VideoFrame};

    async fn pair(
        viewer: &Identity,
        host: &Identity,
        viewer_expects: [u8; 32],
        host_expects: [u8; 32],
    ) -> (
        Result<SecureChannel, NetError>,
        Result<SecureChannel, NetError>,
    ) {
        let (a, b) = tokio::io::duplex(256 * 1024);
        let token = [3u8; 16];
        tokio::join!(
            establish_channel(a, ChannelRole::Initiator, viewer, &viewer_expects, &token),
            establish_channel(b, ChannelRole::Responder, host, &host_expects, &token),
        )
    }

    fn big_frame(len: usize) -> SessionMsg {
        let data: Vec<u8> = (0..len).map(|i| (i * 31 % 251) as u8).collect();
        SessionMsg::VideoFrame(VideoFrame {
            seq: 1,
            display: 0,
            width: 3840,
            height: 2160,
            codec: VideoCodec::Jpeg,
            keyframe: true,
            captured_ms: 0,
            rects: vec![FrameRect {
                x: 0,
                y: 0,
                w: 3840,
                h: 2160,
                data,
            }],
            cursor: None,
            cursor_in_frame: false,
        })
    }

    #[tokio::test]
    async fn roundtrip_including_fragment_boundaries() {
        let v = Identity::generate().unwrap();
        let h = Identity::generate().unwrap();
        let (vc, hc) = pair(&v, &h, h.public_key(), v.public_key()).await;
        let (vc, mut hc) = (vc.unwrap(), hc.unwrap());
        assert_eq!(vc.peer_public_key(), h.public_key());
        assert_eq!(hc.peer_id(), v.peer_id());

        let (tx, _rx) = vc.split();
        // Sizes around exact chunk multiples exercise the final-flag logic.
        let mut sizes = vec![0, 1, 1000, 3 * 1024 * 1024];
        for k in 1..=3 {
            for d in [-40i64, -30, -20, 0, 20] {
                sizes.push((k * MAX_CHUNK_DATA as i64 + d) as usize);
            }
        }
        let msgs: Vec<SessionMsg> = sizes.iter().map(|&n| big_frame(n)).collect();
        let sender = tokio::spawn({
            let msgs = msgs.clone();
            async move {
                for m in &msgs {
                    tx.send(m).await.unwrap();
                }
            }
        });
        for m in &msgs {
            assert_eq!(hc.recv().await.unwrap().as_ref(), Some(m));
        }
        sender.await.unwrap();
        // All senders dropped => clean EOF.
        assert!(hc.recv().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn wrong_expected_key_is_rejected() {
        let v = Identity::generate().unwrap();
        let h = Identity::generate().unwrap();
        let other = Identity::generate().unwrap();
        let (vc, hc) = pair(&v, &h, h.public_key(), other.public_key()).await;
        assert!(matches!(hc, Err(NetError::IdentityMismatch)));
        // The viewer may finish its side, but the channel then dies.
        if let Ok(mut vc) = vc {
            assert!(!matches!(vc.recv().await, Ok(Some(_))));
        }
    }

    #[tokio::test]
    async fn token_mismatch_fails_handshake() {
        let v = Identity::generate().unwrap();
        let h = Identity::generate().unwrap();
        let (a, b) = tokio::io::duplex(64 * 1024);
        let (vk, hk) = (v.public_key(), h.public_key());
        let (t1, t2) = ([1u8; 16], [2u8; 16]);
        let (r1, r2) = tokio::join!(
            establish_channel(a, ChannelRole::Initiator, &v, &hk, &t1),
            establish_channel(b, ChannelRole::Responder, &h, &vk, &t2),
        );
        assert!(r1.is_err() || r2.is_err());
        assert!(r2.is_err(), "responder must reject a different prologue");
    }

    #[tokio::test]
    async fn oversized_message_is_refused_but_channel_survives() {
        let v = Identity::generate().unwrap();
        let h = Identity::generate().unwrap();
        let (vc, hc) = pair(&v, &h, h.public_key(), v.public_key()).await;
        let (vc, mut hc) = (vc.unwrap(), hc.unwrap());
        let huge = big_frame(MAX_SESSION_MSG_LEN + 1);
        assert!(matches!(
            vc.send(&huge).await,
            Err(NetError::MessageTooLarge(_))
        ));
        let small = SessionMsg::Chat {
            text: "still alive".into(),
        };
        vc.send(&small).await.unwrap();
        assert_eq!(hc.recv().await.unwrap(), Some(small));
    }

    #[tokio::test]
    async fn receive_limit_refuses_oversized_message_and_closes() {
        let v = Identity::generate().unwrap();
        let h = Identity::generate().unwrap();
        let (vc, hc) = pair(&v, &h, h.public_key(), v.public_key()).await;
        let (vc, mut hc) = (vc.unwrap(), hc.unwrap());
        hc.set_max_message_len(64 * 1024);
        assert_eq!(hc.max_message_len(), 64 * 1024);
        let small = SessionMsg::Chat {
            text: "hello".into(),
        };
        vc.send(&small).await.unwrap();
        vc.send(&big_frame(100 * 1024)).await.unwrap();
        assert_eq!(hc.recv().await.unwrap(), Some(small));
        match hc.recv().await {
            Err(NetError::MessageTooLarge(n)) => {
                assert!(n > 64 * 1024 && n <= 64 * 1024 + MAX_CHUNK_DATA)
            }
            other => panic!("expected MessageTooLarge, got {other:?}"),
        }
        // Chosen behaviour: the receive side is closed afterwards.
        assert!(hc.recv().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn limit_is_clamped_to_hard_maximum() {
        let v = Identity::generate().unwrap();
        let h = Identity::generate().unwrap();
        let (_vc, hc) = pair(&v, &h, h.public_key(), v.public_key()).await;
        let hc = hc.unwrap();
        hc.set_max_message_len(usize::MAX);
        assert_eq!(hc.max_message_len(), MAX_SESSION_MSG_LEN);
    }

    /// kr-session's pattern: small limit until "Accepted", then raise. The peer
    /// sends a large message right behind the small one, so the reader task
    /// is already reassembling it when the consumer raises the limit.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn limit_raised_while_handling_applies_to_next_message() {
        for round in 0..20 {
            let v = Identity::generate().unwrap();
            let h = Identity::generate().unwrap();
            // Pipe big enough that both messages are fully written before the
            // consumer starts, so the reader task is already reassembling the
            // big one while "accepted" is being handled.
            let (a, b) = tokio::io::duplex(4 * 1024 * 1024);
            let token = [9u8; 16];
            let opts = ChannelOptions {
                max_message_len: 64 * 1024,
            };
            let (vk, hk) = (v.public_key(), h.public_key());
            let (vc, hc) = tokio::join!(
                establish_channel(a, ChannelRole::Initiator, &v, &hk, &token),
                establish_channel_with(b, ChannelRole::Responder, &h, &vk, &token, opts),
            );
            let (vc, mut hc) = (vc.unwrap(), hc.unwrap());
            let accepted = SessionMsg::Chat {
                text: format!("accepted {round}"),
            };
            let big = big_frame(1024 * 1024 + round);
            vc.send(&accepted).await.unwrap();
            vc.send(&big).await.unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            // Consumer in a select! loop (recv gets cancelled by the ticker).
            let mut tick = tokio::time::interval(std::time::Duration::from_micros(200));
            let first = loop {
                tokio::select! {
                    m = hc.recv() => break m,
                    _ = tick.tick() => {}
                }
            };
            assert_eq!(first.unwrap(), Some(accepted));
            tokio::task::yield_now().await; // give the reader time to run ahead
            hc.set_max_message_len(MAX_SESSION_MSG_LEN);
            let second = loop {
                tokio::select! {
                    m = hc.recv() => break m,
                    _ = tick.tick() => {}
                }
            };
            assert_eq!(second.unwrap(), Some(big), "round {round}");
            drop(vc);
        }
    }

    #[tokio::test]
    async fn initial_limit_from_options_applies_to_first_message() {
        let v = Identity::generate().unwrap();
        let h = Identity::generate().unwrap();
        let (a, b) = tokio::io::duplex(256 * 1024);
        let token = [4u8; 16];
        let opts = ChannelOptions {
            max_message_len: 64 * 1024,
        };
        let (vk, hk) = (v.public_key(), h.public_key());
        let (vc, hc) = tokio::join!(
            establish_channel(a, ChannelRole::Initiator, &v, &hk, &token),
            establish_channel_with(b, ChannelRole::Responder, &h, &vk, &token, opts),
        );
        let (vc, mut hc) = (vc.unwrap(), hc.unwrap());
        vc.send(&big_frame(200 * 1024)).await.unwrap();
        assert!(matches!(hc.recv().await, Err(NetError::MessageTooLarge(_))));
    }

    #[tokio::test]
    async fn pre_identity_message_is_capped() {
        let h = Identity::generate().unwrap();
        let v = Identity::generate().unwrap();
        let (mut a, b) = tokio::io::duplex(1024 * 1024);
        let token = [6u8; 16];
        // A malicious initiator completes Noise, then sends a 100 KiB "Identity".
        let mallory = async move {
            let (_hash, transport) = noise_handshake(&mut a, ChannelRole::Initiator, &token)
                .await
                .unwrap();
            let (read_half, write_half) = tokio::io::split(a);
            let mut writer = NoiseWriter::new(write_half, Arc::new(transport));
            let huge = SessionMsg::Identity {
                public_key: [0u8; 32],
                signature: vec![0u8; 100 * 1024],
            };
            let _ = writer
                .write_message(&kr_proto::encode(&huge).unwrap())
                .await;
            (read_half, writer)
        };
        let vk = v.public_key();
        let (_keep, result) = tokio::join!(
            mallory,
            establish_channel(b, ChannelRole::Responder, &h, &vk, &token)
        );
        match result {
            Err(NetError::MessageTooLarge(n)) => assert!(n > PRE_IDENTITY_MAX_LEN),
            other => panic!("expected MessageTooLarge, got {other:?}"),
        }
    }
}
