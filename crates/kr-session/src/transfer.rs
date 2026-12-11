//! File transfer (ARCHITECTURE §3.1), shared by host and viewer sessions.
//!
//! Each session owns one [`Transfers`], driven from the session's task. It
//! never touches the disk itself:
//!
//! * **Sending**, one file at a time: a reader task opens the file, the
//!   session offers it, and once it is accepted the reader queues
//!   `FileChunk`s on the session's outbox while fewer than
//!   `Tuning::file_window` bytes are unacknowledged. `FileAck`s move the
//!   window; after the last chunk the session sends `FileDone` and waits for
//!   the receiver's `FileDone` (saved).
//! * **Receiving**, up to [`MAX_INCOMING`] files at once: each accepted offer
//!   gets a writer on the blocking pool that creates `<name>.<random>.part`
//!   in the downloads folder (then the session sends `FileAccept`), writes
//!   the chunks in order (each acknowledged with `FileAck` once written) and
//!   on `FileDone` renames the file to a free name. A writer that stops for
//!   any other reason deletes its `.part` file.
//!
//! A peer can't end the session through this module: every problem becomes
//! a `FileCancel` with a reason code. Received files are never opened.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use kr_net::SessionMsg;
use tokio::io::AsyncReadExt;
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tracing::{Instrument, debug, info, warn};

use crate::guard::{RateLimit, is_spoofing_char};
use crate::service::Inner;
use crate::session::{Outbox, interval, random_u64};
use crate::{Role, TransferDirection, TransferId, TransferInfo, TransferReason, TransferState};

// ------------------------------------------------------------------ limits (§3.1)

/// Largest `FileChunk` payload accepted.
pub(crate) const MAX_CHUNK: usize = 256 * 1024;
/// Payload of the chunks we send (default of `Tuning::file_chunk_size`).
pub(crate) const DEFAULT_CHUNK: usize = 64 * 1024;
/// Most bytes unacknowledged per transfer (default of `Tuning::file_window`).
pub(crate) const MAX_WINDOW: usize = 512 * 1024;
/// Most chunks in flight per transfer whatever the tuning, so file data never
/// fills the 256-message outbox.
const MAX_CHUNKS_IN_FLIGHT: usize = 16;
/// Largest file accepted.
pub(crate) const MAX_FILE_SIZE: u64 = 64 << 30;
/// Incoming transfers active at once per session.
pub(crate) const MAX_INCOMING: usize = 4;
/// Offers looked at per minute per session.
const OFFERS_PER_MINUTE: u32 = 30;
/// Longest offered name accepted, in bytes (real file names have ≤ 255).
const MAX_OFFERED_NAME_BYTES: usize = 4096;
/// Cleaned names have at most this many chars...
pub(crate) const MAX_NAME_CHARS: usize = 150;
/// ...and UTF-8 bytes, so `<name> (n).ext` and `<name>.<random>.part` stay
/// under the 255-byte name limit of common file systems.
pub(crate) const MAX_NAME_BYTES: usize = 200;
/// Longest extension (dot included) kept when a long name is shortened.
const MAX_EXT_CHARS: usize = 17;
/// `name (1).ext` up to `name (9999).ext`; beyond that the save fails.
const MAX_NUMBERED: u32 = 9999;
/// Progress events per transfer at most this often (state changes always).
const PROGRESS_EVERY: Duration = Duration::from_millis(250);
const PROGRESS_TICK: Duration = Duration::from_millis(125);

// ------------------------------------------------------------------ names

/// A file name from the peer (or a local one, for display) made safe to show
/// and to save in the downloads folder: last path component only, control
/// and bidi characters removed, `<>:"/\|?*` replaced by `_`, leading and
/// trailing dots and spaces removed, Windows device names prefixed with `_`,
/// at most [`MAX_NAME_CHARS`] chars / [`MAX_NAME_BYTES`] bytes keeping the
/// extension; `file` if nothing is left.
pub(crate) fn clean_file_name(raw: &str) -> String {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or_default();
    let replaced: String = last
        .chars()
        .filter(|&c| !c.is_control() && !is_spoofing_char(c))
        .map(|c| if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') { '_' } else { c })
        .collect();
    let mut name = trim_dots_spaces(&replaced).to_string();
    if is_device_name(&name) {
        name.insert(0, '_');
    }
    let name = shorten(&name);
    match trim_dots_spaces(&name) {
        "" => "file".to_string(),
        name => name.to_string(),
    }
}

fn trim_dots_spaces(s: &str) -> &str {
    s.trim_matches(|c: char| c == '.' || c.is_whitespace())
}

/// `CON`, `PRN`, `AUX`, `NUL`, `COM0`–`COM9`, `LPT0`–`LPT9` (also with ¹²³),
/// `CONIN$`, `CONOUT$`, with any extension, any case: names Windows opens as
/// devices instead of files.
fn is_device_name(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        return true;
    }
    let mut chars = base.chars();
    let prefix: String = chars.by_ref().take(3).collect();
    let rest: Vec<char> = chars.collect();
    matches!(prefix.as_str(), "COM" | "LPT") && matches!(rest[..], ['0'..='9' | '¹' | '²' | '³'])
}

/// `("report", ".pdf")`; no extension for `"file"` or `".hidden"`.
fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

/// At most [`MAX_NAME_CHARS`] chars and [`MAX_NAME_BYTES`] bytes, keeping
/// the extension when it is short.
fn shorten(name: &str) -> String {
    let fits = |s: &str| s.chars().count() <= MAX_NAME_CHARS && s.len() <= MAX_NAME_BYTES;
    if fits(name) {
        return name.to_string();
    }
    let (stem, ext) = split_ext(name);
    let (source, ext) = if !ext.is_empty() && ext.chars().count() <= MAX_EXT_CHARS { (stem, ext) } else { (name, "") };
    let (max_chars, max_bytes) = (MAX_NAME_CHARS - ext.chars().count(), MAX_NAME_BYTES - ext.len());
    let mut out = String::new();
    for (count, c) in source.chars().enumerate() {
        if count >= max_chars || out.len() + c.len_utf8() > max_bytes {
            break;
        }
        out.push(c);
    }
    format!("{}{ext}", out.trim_end_matches(|c: char| c == '.' || c.is_whitespace()))
}

/// `name` for `n == 0`, else `stem (n).ext`, e.g. `report (1).pdf`.
pub(crate) fn numbered_name(name: &str, n: u32) -> String {
    if n == 0 {
        return name.to_string();
    }
    let (stem, ext) = split_ext(name);
    format!("{stem} ({n}){ext}")
}

/// Create an empty placeholder under the first free name among `name`,
/// `name (1)`, ... in `dir` and return its path. Atomic: an existing file is
/// never replaced, even by another program saving at the same moment.
pub(crate) fn reserve_free_name(dir: &Path, name: &str) -> io::Result<PathBuf> {
    for n in 0..=MAX_NUMBERED {
        let path = dir.join(numbered_name(name, n));
        match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            // Windows reports an existing folder of that name as "access denied".
            Err(_) if fs::symlink_metadata(&path).is_ok() => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "no free file name left"))
}

// ------------------------------------------------------------------ sending: API side

/// What [`probe`] found at a path given to `send_files`.
pub(crate) enum Probe {
    /// A readable regular file of this size.
    File(u64),
    Folder,
    /// Relative, missing, unreadable or not a regular file.
    Unreadable,
}

/// Look at a path before it is queued (runs on the caller's thread).
pub(crate) fn probe(path: &Path) -> Probe {
    if !path.is_absolute() {
        return Probe::Unreadable;
    }
    match fs::metadata(path) {
        Ok(m) if m.is_dir() => Probe::Folder,
        // Regular files only (never a FIFO or device, which could block); the
        // open checks it is readable now.
        Ok(m) if m.is_file() && fs::File::open(path).is_ok() => Probe::File(m.len()),
        _ => Probe::Unreadable,
    }
}

/// The name a local file is shown and offered under.
pub(crate) fn send_name(path: &Path) -> String {
    let name = path.file_name().map_or_else(|| path.to_string_lossy(), |n| n.to_string_lossy());
    clean_file_name(&name)
}

/// A file the user asked to send, already registered with the service as
/// `Waiting`.
pub(crate) struct SendJob {
    pub info: TransferInfo,
    pub path: PathBuf,
}

/// `true` for the messages [`Transfers::on_msg`] handles.
pub(crate) fn is_file_msg(msg: &SessionMsg) -> bool {
    matches!(
        msg,
        SessionMsg::FileOffer { .. }
            | SessionMsg::FileAccept { .. }
            | SessionMsg::FileChunk { .. }
            | SessionMsg::FileAck { .. }
            | SessionMsg::FileDone { .. }
            | SessionMsg::FileCancel { .. }
    )
}

/// State and reason for a `FileCancel` from the peer: its `cancelled` is our
/// `peer_cancelled`, unknown codes are `invalid`.
fn from_peer(code: &str) -> (TransferState, TransferReason) {
    match code {
        "cancelled" => (TransferState::Cancelled, TransferReason::PeerCancelled),
        "not_allowed" => (TransferState::Failed, TransferReason::NotAllowed),
        "too_many" => (TransferState::Failed, TransferReason::TooMany),
        "read_failed" => (TransferState::Failed, TransferReason::ReadFailed),
        "write_failed" => (TransferState::Failed, TransferReason::WriteFailed),
        _ => (TransferState::Failed, TransferReason::Invalid),
    }
}

// ------------------------------------------------------------------ per-session state

/// What reader and writer tasks report to the session.
#[derive(Debug)]
pub(crate) enum Feedback {
    ReadOpened { id: TransferId, size: u64 },
    ReadFailed { id: TransferId },
    AllSent { id: TransferId },
    PartCreated { id: TransferId },
    Written { id: TransferId, total: u64 },
    Saved { id: TransferId, path: PathBuf },
    WriteFailed { id: TransferId },
}

/// Why [`Transfers::next`] returned; hand it to [`Transfers::handle`].
pub(crate) enum Wake {
    Feedback(Feedback),
    Progress,
}

/// A transfer's snapshot plus progress-event bookkeeping.
struct Tracked {
    info: TransferInfo,
    /// Progress not reported yet.
    dirty: bool,
    last_emit: Instant,
}

impl Tracked {
    fn new(info: TransferInfo) -> Self {
        Self { info, dirty: false, last_emit: Instant::now() }
    }

    fn id(&self) -> TransferId {
        self.info.transfer_id
    }

    fn set_progress(&mut self, transferred: u64) {
        if self.info.transferred != transferred {
            self.info.transferred = transferred;
            self.dirty = true;
        }
    }

    fn end(&mut self, state: TransferState, reason: TransferReason) {
        self.info.state = state;
        self.info.reason = Some(reason);
    }
}

/// Emit `t`'s snapshot (and store it in the service registry).
fn report(inner: &Inner, t: &mut Tracked) {
    t.dirty = false;
    t.last_emit = Instant::now();
    inner.transfer_update(t.info.clone());
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SendPhase {
    /// The reader is opening the file; the peer knows nothing yet.
    Opening,
    /// `FileOffer` sent.
    Offered,
    /// Accepted: chunks are flowing.
    Sending,
    /// Our `FileDone` sent; waiting for the receiver's.
    Finishing,
}

/// The file being sent.
struct Outgoing {
    t: Tracked,
    phase: SendPhase,
    /// `None` until accepted, then the bytes the receiver acknowledged.
    acked: watch::Sender<Option<u64>>,
    /// Bytes the reader has queued so far.
    sent: Arc<AtomicU64>,
    reader: JoinHandle<()>,
}

impl Drop for Outgoing {
    fn drop(&mut self) {
        self.reader.abort();
    }
}

/// A file being received.
struct Incoming {
    t: Tracked,
    /// `FileAccept` sent (the `.part` file exists).
    accepted: bool,
    /// Bytes received and handed to the writer.
    received: u64,
    /// Bytes acknowledged with `FileAck` (= written).
    acked: u64,
    /// The sender's `FileDone` arrived; the writer is saving.
    finishing: bool,
    writer: Option<mpsc::UnboundedSender<WriteCmd>>,
    /// Tells the writer to stop and delete the `.part` file.
    abort: Arc<AtomicBool>,
}

impl Drop for Incoming {
    fn drop(&mut self) {
        // After a save the writer is gone already; otherwise it stops at its
        // next step and deletes the `.part` file.
        self.abort.store(true, Ordering::SeqCst);
    }
}

/// Every transfer of one session (both directions).
pub(crate) struct Transfers {
    inner: Arc<Inner>,
    session_id: String,
    role: Role,
    out: Outbox,
    /// `file_transfer` is granted right now.
    allowed: bool,
    chunk: usize,
    window: u64,
    queue: VecDeque<SendJob>,
    sending: Option<Outgoing>,
    incoming: HashMap<TransferId, Incoming>,
    /// Every id the peer offered (ids are unique per session).
    seen: HashSet<TransferId>,
    offers: RateLimit,
    fb_tx: mpsc::UnboundedSender<Feedback>,
    fb_rx: mpsc::UnboundedReceiver<Feedback>,
    progress: tokio::time::Interval,
    ended: bool,
}

impl Transfers {
    pub fn new(inner: &Arc<Inner>, session_id: &str, role: Role, out: Outbox) -> Self {
        let chunk = inner.tuning.file_chunk_size.clamp(1, MAX_CHUNK);
        let window = inner.tuning.file_window.clamp(chunk, MAX_WINDOW.min(chunk * MAX_CHUNKS_IN_FLIGHT));
        let (fb_tx, fb_rx) = mpsc::unbounded_channel();
        Self {
            inner: inner.clone(),
            session_id: session_id.to_string(),
            role,
            out,
            allowed: false,
            chunk,
            window: window as u64,
            queue: VecDeque::new(),
            sending: None,
            incoming: HashMap::new(),
            seen: HashSet::new(),
            offers: RateLimit::new(OFFERS_PER_MINUTE, Duration::from_secs(60)),
            fb_tx,
            fb_rx,
            progress: interval(PROGRESS_TICK),
            ended: false,
        }
    }

    /// Ids we hand out: odd for the viewer, even for the host.
    fn ours(&self, id: TransferId) -> bool {
        (id % 2 == 1) == (self.role == Role::Viewer)
    }

    /// The session's `file_transfer` grant (on connect and on every change).
    /// Revoking it stops every transfer with `not_allowed`.
    pub fn set_allowed(&mut self, allowed: bool) {
        let was = std::mem::replace(&mut self.allowed, allowed);
        if was && !allowed {
            info!("file transfer was turned off; stopping every transfer");
            self.stop_all(TransferReason::NotAllowed, true);
        }
    }

    /// The session is over: every unfinished transfer fails with
    /// `connection_lost`, readers stop and writers delete their `.part`
    /// files. Idempotent.
    pub fn end(&mut self) {
        if std::mem::replace(&mut self.ended, true) {
            return;
        }
        self.allowed = false;
        self.stop_all(TransferReason::ConnectionLost, false);
    }

    /// Fail every transfer with `reason`; `tell_peer`: send `FileCancel` for
    /// the ones the peer knows about.
    fn stop_all(&mut self, reason: TransferReason, tell_peer: bool) {
        if let Some(s) = self.sending.take() {
            let tell = tell_peer && s.phase != SendPhase::Opening;
            self.close_send(s, TransferState::Failed, reason, tell);
        }
        for job in std::mem::take(&mut self.queue) {
            let mut t = Tracked::new(job.info);
            t.end(TransferState::Failed, reason);
            report(&self.inner, &mut t);
        }
        let mut ids: Vec<TransferId> = self.incoming.keys().copied().collect();
        ids.sort_unstable();
        for id in ids {
            self.fail_incoming(id, TransferState::Failed, reason, tell_peer);
        }
    }

    fn refuse(&self, id: TransferId, reason: TransferReason) {
        self.out.send(SessionMsg::FileCancel { transfer_id: id, reason: reason.as_str().into() });
    }

    /// Report the end of the file being sent (`tell`: the peer gets a
    /// `FileCancel` with `reason`); dropping it stops the reader.
    fn close_send(&self, mut s: Outgoing, state: TransferState, reason: TransferReason, tell: bool) {
        if tell {
            self.refuse(s.t.id(), reason);
        }
        s.t.end(state, reason);
        report(&self.inner, &mut s.t);
    }

    /// End the file being sent (if it is `id`) and start the next one.
    fn finish_send(&mut self, state: TransferState, reason: TransferReason, tell: bool) {
        if let Some(s) = self.sending.take() {
            self.close_send(s, state, reason, tell);
        }
        self.start_next();
    }

    /// End an incoming transfer; its writer deletes the `.part` file.
    fn fail_incoming(&mut self, id: TransferId, state: TransferState, reason: TransferReason, tell: bool) {
        let Some(mut inc) = self.incoming.remove(&id) else { return };
        if tell {
            self.refuse(id, reason);
        }
        inc.t.end(state, reason);
        report(&self.inner, &mut inc.t);
    }

    // ------------------------------------------------------------------ API commands

    /// Files from `Service::send_files`, in order.
    pub fn queue(&mut self, jobs: Vec<SendJob>) {
        for job in jobs {
            if self.allowed {
                self.queue.push_back(job);
            } else {
                let mut t = Tracked::new(job.info);
                t.end(TransferState::Failed, TransferReason::NotAllowed);
                report(&self.inner, &mut t);
            }
        }
        self.start_next();
    }

    fn start_next(&mut self) {
        if self.sending.is_some() || !self.allowed {
            return;
        }
        let Some(job) = self.queue.pop_front() else { return };
        let id = job.info.transfer_id;
        let (acked, acked_rx) = watch::channel(None);
        let sent = Arc::new(AtomicU64::new(0));
        let read = ReadJob {
            id,
            path: job.path,
            chunk: self.chunk,
            window: self.window,
            out: self.out.clone(),
            acked: acked_rx,
            sent: sent.clone(),
            fb: self.fb_tx.clone(),
        };
        debug!(transfer = id, "opening a file to send");
        let reader = tokio::spawn(read_file(read).in_current_span());
        self.sending = Some(Outgoing { t: Tracked::new(job.info), phase: SendPhase::Opening, acked, sent, reader });
    }

    /// The local user stops a transfer. Too late once every byte was sent
    /// (send) or the save has started (receive): it then finishes as `Done`.
    pub fn cancel(&mut self, id: TransferId) {
        if let Some(pos) = self.queue.iter().position(|j| j.info.transfer_id == id) {
            if let Some(job) = self.queue.remove(pos) {
                let mut t = Tracked::new(job.info);
                t.end(TransferState::Cancelled, TransferReason::Cancelled);
                report(&self.inner, &mut t);
            }
        } else if let Some(s) = self.sending.as_ref().filter(|s| s.t.id() == id) {
            if s.phase == SendPhase::Finishing {
                debug!(transfer = id, "every byte is sent; too late to cancel");
                return;
            }
            let tell = s.phase != SendPhase::Opening;
            info!(transfer = id, "sending cancelled");
            self.finish_send(TransferState::Cancelled, TransferReason::Cancelled, tell);
        } else if let Some(inc) = self.incoming.get(&id) {
            if inc.finishing {
                debug!(transfer = id, "already saving; too late to cancel");
                return;
            }
            info!(transfer = id, "receiving cancelled");
            self.fail_incoming(id, TransferState::Cancelled, TransferReason::Cancelled, true);
        }
    }

    // ------------------------------------------------------------------ peer messages

    /// A `File*` message from a connected peer ([`is_file_msg`]).
    pub fn on_msg(&mut self, msg: SessionMsg) {
        match msg {
            SessionMsg::FileOffer { transfer_id, name, size } => self.on_offer(transfer_id, name, size),
            SessionMsg::FileAccept { transfer_id } => self.on_accept(transfer_id),
            SessionMsg::FileChunk { transfer_id, offset, data } => self.on_chunk(transfer_id, offset, data),
            SessionMsg::FileAck { transfer_id, received } => self.on_ack(transfer_id, received),
            SessionMsg::FileDone { transfer_id } => self.on_done(transfer_id),
            SessionMsg::FileCancel { transfer_id, reason } => self.on_cancel(transfer_id, &reason),
            other => debug!(msg = crate::viewer::kind(&other), "not a file transfer message"),
        }
    }

    fn on_offer(&mut self, id: TransferId, name: String, size: u64) {
        if self.ours(id) {
            // Answering would name one of our own transfers.
            debug!(transfer = id, "offer with an id from our own range; ignoring");
            return;
        }
        if !self.offers.allow() {
            info!(transfer = id, "too many offers this minute; refusing");
            return self.refuse(id, TransferReason::TooMany);
        }
        if !self.seen.insert(id) {
            info!(transfer = id, "offer reuses a transfer id; refusing");
            if self.incoming.contains_key(&id) {
                self.fail_incoming(id, TransferState::Failed, TransferReason::Invalid, true);
            } else {
                self.refuse(id, TransferReason::Invalid);
            }
            return;
        }
        if !self.allowed {
            info!(transfer = id, "file transfer is not granted; refusing an offer");
            return self.refuse(id, TransferReason::NotAllowed);
        }
        if self.incoming.len() >= MAX_INCOMING {
            info!(transfer = id, "too many files coming in; refusing");
            return self.refuse(id, TransferReason::TooMany);
        }
        if size > MAX_FILE_SIZE || name.is_empty() || name.len() > MAX_OFFERED_NAME_BYTES {
            info!(transfer = id, size, name_len = name.len(), "offer breaks the rules; refusing");
            return self.refuse(id, TransferReason::Invalid);
        }
        let name = clean_file_name(&name);
        let (writer, rx) = mpsc::unbounded_channel();
        let abort = Arc::new(AtomicBool::new(false));
        let write = WriteJob {
            id,
            dir: self.inner.downloads.clone(),
            name: name.clone(),
            rx,
            abort: abort.clone(),
            fb: self.fb_tx.clone(),
        };
        let span = tracing::Span::current();
        tokio::task::spawn_blocking(move || span.in_scope(|| write_file(write)));
        let mut t = Tracked::new(TransferInfo {
            session_id: self.session_id.clone(),
            transfer_id: id,
            direction: TransferDirection::Receive,
            name,
            size,
            transferred: 0,
            state: TransferState::Waiting,
            reason: None,
            saved_path: None,
        });
        report(&self.inner, &mut t);
        info!(transfer = id, size, "receiving a file");
        let inc = Incoming { t, accepted: false, received: 0, acked: 0, finishing: false, writer: Some(writer), abort };
        self.incoming.insert(id, inc);
    }

    fn on_accept(&mut self, id: TransferId) {
        let Some(s) = self.sending.as_mut().filter(|s| s.t.id() == id) else { return };
        if s.phase != SendPhase::Offered {
            debug!(transfer = id, phase = ?s.phase, "unexpected FileAccept; ignoring");
            return;
        }
        s.phase = SendPhase::Sending;
        s.t.info.state = TransferState::Active;
        s.acked.send_replace(Some(0));
        report(&self.inner, &mut s.t);
    }

    fn on_chunk(&mut self, id: TransferId, offset: u64, data: Vec<u8>) {
        // Unknown or finished ids: may still be in flight after a cancel.
        let Some(inc) = self.incoming.get_mut(&id) else { return };
        let end = inc.received + data.len() as u64;
        let ok = inc.accepted
            && !inc.finishing
            && data.len() <= MAX_CHUNK
            && offset == inc.received
            && end <= inc.t.info.size
            && end - inc.acked <= MAX_WINDOW as u64;
        if !ok {
            info!(transfer = id, offset, len = data.len(), "chunk breaks the rules; cancelling");
            return self.fail_incoming(id, TransferState::Failed, TransferReason::Invalid, true);
        }
        if data.is_empty() {
            return;
        }
        inc.received = end;
        if let Some(writer) = &inc.writer {
            let _ = writer.send(WriteCmd::Data(data));
        }
    }

    fn on_ack(&mut self, id: TransferId, received: u64) {
        let Some(s) = self.sending.as_mut().filter(|s| s.t.id() == id) else { return };
        let valid = matches!(s.phase, SendPhase::Sending | SendPhase::Finishing)
            && received >= s.t.info.transferred
            && received <= s.sent.load(Ordering::SeqCst);
        if !valid {
            info!(transfer = id, received, "acknowledgement breaks the rules; cancelling");
            return self.finish_send(TransferState::Failed, TransferReason::Invalid, true);
        }
        s.acked.send_replace(Some(received));
        s.t.set_progress(received);
    }

    fn on_done(&mut self, id: TransferId) {
        if self.ours(id) {
            // The receiver saved the file we sent.
            let Some(s) = self.sending.as_ref().filter(|s| s.t.id() == id) else { return };
            if s.phase != SendPhase::Finishing {
                info!(transfer = id, "FileDone before every byte was sent; cancelling");
                return self.finish_send(TransferState::Failed, TransferReason::Invalid, true);
            }
            if let Some(mut s) = self.sending.take() {
                s.t.info.state = TransferState::Done;
                s.t.info.transferred = s.t.info.size;
                report(&self.inner, &mut s.t);
                info!(transfer = id, "file sent");
            }
            self.start_next();
        } else {
            // The sender sent every byte: save.
            let Some(inc) = self.incoming.get_mut(&id) else { return };
            if !inc.accepted || inc.finishing || inc.received != inc.t.info.size {
                info!(transfer = id, "FileDone before every byte arrived; cancelling");
                return self.fail_incoming(id, TransferState::Failed, TransferReason::Invalid, true);
            }
            inc.finishing = true;
            if let Some(writer) = inc.writer.take() {
                let _ = writer.send(WriteCmd::Finish);
            }
        }
    }

    fn on_cancel(&mut self, id: TransferId, code: &str) {
        let (state, reason) = from_peer(code);
        if self.ours(id) {
            let Some(s) = self.sending.as_ref().filter(|s| s.t.id() == id) else { return };
            if s.phase == SendPhase::Opening {
                return; // not offered yet: the peer can't mean this one
            }
            info!(transfer = id, %reason, "the receiver stopped the transfer");
            self.finish_send(state, reason, false);
        } else if let Some(inc) = self.incoming.get(&id) {
            if inc.finishing {
                debug!(transfer = id, "already saving; ignoring the sender's cancel");
                return;
            }
            info!(transfer = id, %reason, "the sender stopped the transfer");
            self.fail_incoming(id, state, reason, false);
        }
    }

    // ------------------------------------------------------------------ tasks and timers

    /// Waits for reader / writer feedback, or for progress to report.
    /// Cancel-safe (use it in the session's `select!`).
    pub async fn next(&mut self) -> Wake {
        let dirty = self.sending.as_ref().is_some_and(|s| s.t.dirty) || self.incoming.values().any(|i| i.t.dirty);
        tokio::select! {
            Some(fb) = self.fb_rx.recv() => Wake::Feedback(fb),
            _ = self.progress.tick(), if dirty => Wake::Progress,
            else => std::future::pending().await,
        }
    }

    pub fn handle(&mut self, wake: Wake) {
        match wake {
            Wake::Feedback(fb) => self.on_feedback(fb),
            Wake::Progress => self.flush_progress(),
        }
    }

    fn flush_progress(&mut self) {
        let due = |t: &Tracked| t.dirty && t.last_emit.elapsed() >= PROGRESS_EVERY;
        if let Some(s) = self.sending.as_mut().filter(|s| due(&s.t)) {
            report(&self.inner, &mut s.t);
        }
        for inc in self.incoming.values_mut().filter(|i| due(&i.t)) {
            report(&self.inner, &mut inc.t);
        }
    }

    fn on_feedback(&mut self, fb: Feedback) {
        match fb {
            Feedback::ReadOpened { id, size } => {
                let Some(s) = self.sending.as_mut().filter(|s| s.t.id() == id && s.phase == SendPhase::Opening)
                else {
                    return;
                };
                if s.t.info.size != size {
                    // Changed since `send_files` looked at it.
                    s.t.info.size = size;
                    report(&self.inner, &mut s.t);
                }
                s.phase = SendPhase::Offered;
                self.out.send(SessionMsg::FileOffer { transfer_id: id, name: s.t.info.name.clone(), size });
            }
            Feedback::ReadFailed { id } => {
                let Some(s) = self.sending.as_ref().filter(|s| s.t.id() == id) else { return };
                let tell = s.phase != SendPhase::Opening;
                info!(transfer = id, "cannot read the file to send");
                self.finish_send(TransferState::Failed, TransferReason::ReadFailed, tell);
            }
            Feedback::AllSent { id } => {
                let Some(s) = self.sending.as_mut().filter(|s| s.t.id() == id && s.phase == SendPhase::Sending)
                else {
                    return;
                };
                s.phase = SendPhase::Finishing;
                self.out.send(SessionMsg::FileDone { transfer_id: id });
            }
            Feedback::PartCreated { id } => {
                let Some(inc) = self.incoming.get_mut(&id).filter(|i| !i.accepted) else { return };
                inc.accepted = true;
                inc.t.info.state = TransferState::Active;
                report(&self.inner, &mut inc.t);
                self.out.send(SessionMsg::FileAccept { transfer_id: id });
            }
            Feedback::Written { id, total } => {
                let Some(inc) = self.incoming.get_mut(&id) else { return };
                inc.acked = total;
                inc.t.set_progress(total);
                self.out.send(SessionMsg::FileAck { transfer_id: id, received: total });
            }
            Feedback::Saved { id, path } => {
                let Some(mut inc) = self.incoming.remove(&id) else { return };
                self.out.send(SessionMsg::FileDone { transfer_id: id });
                inc.t.info.state = TransferState::Done;
                inc.t.info.transferred = inc.t.info.size;
                inc.t.info.saved_path = Some(path);
                report(&self.inner, &mut inc.t);
                info!(transfer = id, "file received and saved");
            }
            Feedback::WriteFailed { id } => {
                if self.incoming.contains_key(&id) {
                    self.fail_incoming(id, TransferState::Failed, TransferReason::WriteFailed, true);
                }
            }
        }
    }
}

impl Drop for Transfers {
    fn drop(&mut self) {
        self.end();
    }
}

// ------------------------------------------------------------------ reader (async task)

struct ReadJob {
    id: TransferId,
    path: PathBuf,
    chunk: usize,
    window: u64,
    out: Outbox,
    acked: watch::Receiver<Option<u64>>,
    sent: Arc<AtomicU64>,
    fb: mpsc::UnboundedSender<Feedback>,
}

/// Open the file, wait for `FileAccept`, then queue chunks while the window
/// has room. Aborted when the transfer ends early.
async fn read_file(job: ReadJob) {
    let ReadJob { id, path, chunk, window, out, mut acked, sent, fb } = job;
    let failed = |e: io::Error| {
        debug!(transfer = id, error = %e, "cannot read the file to send");
        let _ = fb.send(Feedback::ReadFailed { id });
    };
    let mut file = match tokio::fs::File::open(&path).await {
        Ok(file) => file,
        Err(e) => return failed(e),
    };
    let size = match file.metadata().await {
        Ok(m) if m.is_file() => m.len(),
        Ok(_) => return failed(io::Error::other("not a regular file")),
        Err(e) => return failed(e),
    };
    if fb.send(Feedback::ReadOpened { id, size }).is_err() || acked.wait_for(Option::is_some).await.is_err() {
        return;
    }
    let mut buf = vec![0u8; chunk];
    let mut offset = 0u64;
    while offset < size {
        let has_room = |a: &Option<u64>| a.is_some_and(|a| offset.saturating_sub(a) < window);
        let Ok(confirmed) = acked.wait_for(has_room).await.map(|a| (*a).unwrap_or(0)) else { return };
        let room = window - offset.saturating_sub(confirmed);
        let n = (chunk as u64).min(room).min(size - offset) as usize;
        if let Err(e) = file.read_exact(&mut buf[..n]).await {
            return failed(e);
        }
        // Counted before it is queued, so an acknowledgement can never be
        // checked against a smaller count.
        sent.store(offset + n as u64, Ordering::SeqCst);
        if !out.send(SessionMsg::FileChunk { transfer_id: id, offset, data: buf[..n].to_vec() }) {
            return; // the session is ending (writer gone or queue full)
        }
        offset += n as u64;
    }
    let _ = fb.send(Feedback::AllSent { id });
}

// ------------------------------------------------------------------ writer (blocking pool)

enum WriteCmd {
    Data(Vec<u8>),
    /// Every byte arrived: flush, close and rename to a free name.
    Finish,
}

struct WriteJob {
    id: TransferId,
    dir: PathBuf,
    name: String,
    rx: mpsc::UnboundedReceiver<WriteCmd>,
    abort: Arc<AtomicBool>,
    fb: mpsc::UnboundedSender<Feedback>,
}

/// Runs on the blocking pool for one incoming file. Whatever way it ends
/// other than a save, the `.part` file is deleted ([`Part`]'s drop).
fn write_file(job: WriteJob) {
    let WriteJob { id, dir, name, mut rx, abort, fb } = job;
    let failed = |what: &str, e: io::Error| {
        warn!(transfer = id, error = %e, "{what}");
        let _ = fb.send(Feedback::WriteFailed { id });
    };
    let mut part = match Part::create(&dir, &name) {
        Ok(part) => part,
        Err(e) => return failed("cannot create the temporary file in the downloads folder", e),
    };
    if abort.load(Ordering::SeqCst) || fb.send(Feedback::PartCreated { id }).is_err() {
        return;
    }
    let mut written = 0u64;
    while let Some(cmd) = rx.blocking_recv() {
        if abort.load(Ordering::SeqCst) {
            return;
        }
        match cmd {
            WriteCmd::Data(data) => {
                if let Err(e) = part.write(&data) {
                    return failed("cannot write the received file", e);
                }
                written += data.len() as u64;
                if fb.send(Feedback::Written { id, total: written }).is_err() {
                    return;
                }
            }
            WriteCmd::Finish => {
                match part.save(&dir, &name, &abort) {
                    Ok(path) => {
                        let _ = fb.send(Feedback::Saved { id, path });
                    }
                    Err(e) => failed("cannot save the received file", e),
                }
                return;
            }
        }
    }
}

/// The temporary `<name>.<random>.part` file. Deleted on drop unless saved.
struct Part {
    path: PathBuf,
    file: Option<fs::File>,
    saved: bool,
}

impl Part {
    fn create(dir: &Path, name: &str) -> io::Result<Self> {
        fs::create_dir_all(dir)?;
        let mut last = io::Error::other("no free temporary name");
        for _ in 0..8 {
            let path = dir.join(format!("{name}.{:08x}.part", random_u64() as u32));
            // `create_new`: never follows or replaces an existing file / link.
            match fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => return Ok(Self { path, file: Some(file), saved: false }),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => last = e,
                Err(e) => return Err(e),
            }
        }
        Err(last)
    }

    fn write(&mut self, data: &[u8]) -> io::Result<()> {
        match self.file.as_mut() {
            Some(file) => file.write_all(data),
            None => Err(io::Error::other("the temporary file is closed")),
        }
    }

    /// Flush and close, then rename to the first free name in `dir`.
    fn save(mut self, dir: &Path, name: &str, abort: &AtomicBool) -> io::Result<PathBuf> {
        if let Some(file) = self.file.take() {
            file.sync_all()?;
        }
        if abort.load(Ordering::SeqCst) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
        // Rename over our own empty placeholder (replacing it is allowed on
        // every OS), so a file someone else creates meanwhile is never touched.
        let target = reserve_free_name(dir, name)?;
        if let Err(e) = fs::rename(&self.path, &target) {
            let _ = fs::remove_file(&target);
            return Err(e);
        }
        self.saved = true;
        Ok(target)
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        // Close first (Windows can't delete an open file without share-delete).
        drop(self.file.take());
        if !self.saved
            && let Err(e) = fs::remove_file(&self.path)
            && e.kind() != io::ErrorKind::NotFound
        {
            warn!(error = %e, "cannot delete a temporary .part file");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_lose_paths() {
        assert_eq!(clean_file_name("../../etc/passwd"), "passwd");
        assert_eq!(clean_file_name(r"C:\Windows\x.exe"), "x.exe");
        assert_eq!(clean_file_name(r"..\..\boot.ini"), "boot.ini");
        assert_eq!(clean_file_name("/abs/path/report.pdf"), "report.pdf");
        assert_eq!(clean_file_name("dir/"), "file");
        assert_eq!(clean_file_name(".."), "file");
        assert_eq!(clean_file_name("C:x.exe"), "C_x.exe");
    }

    #[test]
    fn names_lose_reserved_and_invisible_characters() {
        assert_eq!(clean_file_name(r#"a<b>c:d"e|f?g*h.txt"#), "a_b_c_d_e_f_g_h.txt");
        // "invoice\u{202E}fdp.exe" would render as "invoiceexe.pdf".
        assert_eq!(clean_file_name("invoice\u{202E}fdp.exe"), "invoicefdp.exe");
        assert_eq!(clean_file_name("a\u{2066}b\u{200F}c\u{061C}.txt"), "abc.txt");
        assert_eq!(clean_file_name("tab\there\nnew\u{0}null\u{7f}del\u{9b}.txt"), "tabherenewnulldel.txt");
        assert_eq!(clean_file_name("\u{202E}\u{0007}"), "file");
        // Khmer (with its zero-width word separator) survives.
        assert_eq!(clean_file_name("របាយការណ៍\u{200B}ថ្មី.pdf"), "របាយការណ៍\u{200B}ថ្មី.pdf");
    }

    #[test]
    fn names_lose_leading_and_trailing_dots_and_spaces() {
        assert_eq!(clean_file_name(".bashrc"), "bashrc");
        assert_eq!(clean_file_name("...hidden.txt"), "hidden.txt");
        assert_eq!(clean_file_name("  spaced name.txt  "), "spaced name.txt");
        assert_eq!(clean_file_name("trailing.dots..."), "trailing.dots");
        assert_eq!(clean_file_name(". . ."), "file");
        assert_eq!(clean_file_name(""), "file");
        assert_eq!(clean_file_name("   "), "file");
    }

    #[test]
    fn windows_device_names_are_prefixed() {
        assert_eq!(clean_file_name("CON.txt"), "_CON.txt");
        assert_eq!(clean_file_name("nul"), "_nul");
        assert_eq!(clean_file_name("Aux.tar.gz"), "_Aux.tar.gz");
        assert_eq!(clean_file_name("com1.log"), "_com1.log");
        assert_eq!(clean_file_name("LPT9"), "_LPT9");
        assert_eq!(clean_file_name("COM¹.txt"), "_COM¹.txt");
        assert_eq!(clean_file_name("conin$"), "_conin$");
        assert_eq!(clean_file_name("prn .txt"), "_prn .txt");
        // Not devices.
        assert_eq!(clean_file_name("console.txt"), "console.txt");
        assert_eq!(clean_file_name("COM10.txt"), "COM10.txt");
        assert_eq!(clean_file_name("LPT.txt"), "LPT.txt");
        assert_eq!(clean_file_name("nullable.rs"), "nullable.rs");
    }

    #[test]
    fn long_names_keep_their_extension() {
        let name = clean_file_name(&format!("{}.pdf", "x".repeat(300)));
        assert_eq!(name.chars().count(), MAX_NAME_CHARS);
        assert!(name.ends_with("xx.pdf"), "{name}");
        // Bytes are capped too: 150 Khmer characters would be 450 bytes.
        let khmer = clean_file_name(&format!("{}.docx", "ក".repeat(300)));
        assert!(khmer.len() <= MAX_NAME_BYTES && khmer.ends_with("ក.docx"), "{khmer}");
        // A huge "extension" is not kept.
        let ext = clean_file_name(&format!("a.{}", "y".repeat(300)));
        assert_eq!(ext.chars().count(), MAX_NAME_CHARS);
        assert!(ext.starts_with("a.yyy"));
        // No extension: just cut, without a trailing space or dot.
        let plain = clean_file_name(&format!("{} tail", "z".repeat(149)));
        assert_eq!(plain, "z".repeat(149));
        // Short names are untouched.
        assert_eq!(clean_file_name("report.pdf"), "report.pdf");
    }

    #[test]
    fn numbered_names() {
        assert_eq!(numbered_name("report.pdf", 0), "report.pdf");
        assert_eq!(numbered_name("report.pdf", 1), "report (1).pdf");
        assert_eq!(numbered_name("archive.tar.gz", 2), "archive.tar (2).gz");
        assert_eq!(numbered_name("file", 3), "file (3)");
        assert_eq!(numbered_name("_CON.txt", 1), "_CON (1).txt");
    }

    #[test]
    fn free_name_is_the_first_unused_one() {
        let dir = tempfile::tempdir().unwrap();
        let first = reserve_free_name(dir.path(), "report.pdf").unwrap();
        assert_eq!(first, dir.path().join("report.pdf"));
        fs::write(&first, b"keep me").unwrap();
        // A folder with the next name is skipped as well.
        fs::create_dir(dir.path().join("report (1).pdf")).unwrap();
        let next = reserve_free_name(dir.path(), "report.pdf").unwrap();
        assert_eq!(next, dir.path().join("report (2).pdf"));
        assert_eq!(fs::read(&first).unwrap(), b"keep me", "an existing file is never replaced");
        assert_eq!(reserve_free_name(dir.path(), "report.pdf").unwrap(), dir.path().join("report (3).pdf"));
        assert_eq!(reserve_free_name(dir.path(), "other").unwrap(), dir.path().join("other"));
    }

    #[test]
    fn part_files_are_deleted_unless_saved() {
        let dir = tempfile::tempdir().unwrap();
        let mut part = Part::create(dir.path(), "a.txt").unwrap();
        part.write(b"partial").unwrap();
        let path = part.path.clone();
        assert!(path.file_name().unwrap().to_string_lossy().ends_with(".part"));
        drop(part);
        assert!(!path.exists());

        let mut part = Part::create(dir.path(), "a.txt").unwrap();
        part.write(b"all of it").unwrap();
        let saved = part.save(dir.path(), "a.txt", &AtomicBool::new(false)).unwrap();
        assert_eq!(saved, dir.path().join("a.txt"));
        assert_eq!(fs::read(&saved).unwrap(), b"all of it");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1, "no .part left");

        let part = Part::create(dir.path(), "b.txt").unwrap();
        assert!(part.save(dir.path(), "b.txt", &AtomicBool::new(true)).is_err());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1, "aborted: nothing saved, no .part left");
    }

    #[test]
    fn peer_cancel_codes() {
        assert_eq!(from_peer("cancelled"), (TransferState::Cancelled, TransferReason::PeerCancelled));
        assert_eq!(from_peer("write_failed"), (TransferState::Failed, TransferReason::WriteFailed));
        assert_eq!(from_peer("not_allowed"), (TransferState::Failed, TransferReason::NotAllowed));
        assert_eq!(from_peer("invalid"), (TransferState::Failed, TransferReason::Invalid));
        // Codes that only make sense locally, and unknown ones, are "invalid".
        for code in ["peer_cancelled", "folder", "connection_lost", "", "CANCELLED", "gibberish"] {
            assert_eq!(from_peer(code), (TransferState::Failed, TransferReason::Invalid), "{code}");
        }
    }

    #[test]
    fn probe_paths() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f.bin");
        fs::write(&file, [1, 2, 3]).unwrap();
        assert!(matches!(probe(&file), Probe::File(3)));
        assert!(matches!(probe(dir.path()), Probe::Folder));
        assert!(matches!(probe(&dir.path().join("missing")), Probe::Unreadable));
        assert!(matches!(probe(Path::new("relative.txt")), Probe::Unreadable));
        assert_eq!(send_name(&file), "f.bin");
    }
}
