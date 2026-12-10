//! Clipboard sync: poll the local clipboard, emit changes, apply the peer's
//! clipboard and suppress the echo of what we applied.

use std::borrow::Cow;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use kr_proto::session::ClipboardData;
use tokio::sync::mpsc as tmpsc;
use tracing::{debug, warn};

use crate::InputError;

/// Local clipboard poll period.
pub const POLL_INTERVAL: Duration = Duration::from_millis(500);
/// Largest text synced (bytes).
pub const MAX_TEXT_BYTES: usize = 4 * 1024 * 1024;
/// Largest PNG synced (bytes), comfortably under the 16 MiB frame limit.
pub const MAX_PNG_BYTES: usize = 8 * 1024 * 1024;
/// Largest decoded image accepted from the peer (pixels).
const MAX_IMAGE_PIXELS: u64 = 64 * 1024 * 1024 / 4;
const BACKEND_RETRY: Duration = Duration::from_secs(5);

/// RGBA8 image as stored on the OS clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Rgba {
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Content {
    Text(String),
    Image(Rgba),
}

impl Content {
    fn fingerprint(&self) -> u64 {
        let mut h = DefaultHasher::new();
        match self {
            Content::Text(t) => {
                0u8.hash(&mut h);
                t.hash(&mut h);
            }
            Content::Image(i) => {
                1u8.hash(&mut h);
                (i.width, i.height).hash(&mut h);
                i.bytes.hash(&mut h);
            }
        }
        h.finish()
    }
}

/// OS clipboard access (real: arboard; tests: in-memory).
pub(crate) trait ClipBackend {
    /// Cheap change counter (macOS `changeCount`, Windows sequence number);
    /// `None` where the OS has none (Linux) and content must be compared.
    fn change_token(&mut self) -> Option<u64>;
    fn read_text(&mut self) -> Result<Option<String>, InputError>;
    fn read_image(&mut self) -> Result<Option<Rgba>, InputError>;
    fn write_text(&mut self, text: &str) -> Result<(), InputError>;
    fn write_image(&mut self, img: &Rgba) -> Result<(), InputError>;
    /// Whether images are polled (only where a change token makes it cheap).
    fn polls_images(&self) -> bool;
}

/// Change detection and echo suppression (pure logic over a [`ClipBackend`]).
#[derive(Debug, Default)]
pub(crate) struct SyncState {
    primed: bool,
    last_token: Option<u64>,
    last_fingerprint: Option<u64>,
}

impl SyncState {
    /// Check the local clipboard; returns data to send to the peer if it
    /// changed since the last poll and is not what the peer sent us. The
    /// content present when syncing starts is never sent.
    pub(crate) fn poll<B: ClipBackend>(&mut self, b: &mut B) -> Option<ClipboardData> {
        let token = b.change_token();
        if self.primed && token.is_some() && token == self.last_token {
            return None;
        }
        let content = match read_content(b) {
            Ok(c) => c,
            Err(e) => {
                debug!(error = %e, "clipboard read failed");
                return None;
            }
        };
        self.last_token = token;
        let fp = content.as_ref().map(Content::fingerprint);
        if !self.primed {
            self.primed = true;
            self.last_fingerprint = fp;
            return None;
        }
        let content = content?;
        if fp == self.last_fingerprint {
            return None;
        }
        self.last_fingerprint = fp;
        match content {
            Content::Text(t) if t.len() > MAX_TEXT_BYTES => {
                warn!(bytes = t.len(), "local clipboard text too large to sync");
                None
            }
            Content::Text(t) => Some(ClipboardData::Text(t)),
            Content::Image(img) => match encode_png(&img) {
                Ok(png) if png.len() <= MAX_PNG_BYTES => Some(ClipboardData::ImagePng(png)),
                Ok(png) => {
                    warn!(bytes = png.len(), "local clipboard image too large to sync");
                    None
                }
                Err(e) => {
                    warn!(error = %e, "cannot encode clipboard image");
                    None
                }
            },
        }
    }

    /// Put the peer's data on the local clipboard and remember it, so the next
    /// poll does not send it straight back.
    pub(crate) fn apply_remote<B: ClipBackend>(&mut self, b: &mut B, data: ClipboardData) -> Result<(), InputError> {
        let content = match data {
            ClipboardData::Text(t) => {
                if t.len() > MAX_TEXT_BYTES {
                    return Err(InputError::InvalidClipboard(format!("text of {} bytes", t.len())));
                }
                Content::Text(t)
            }
            ClipboardData::ImagePng(png) => {
                if png.len() > MAX_PNG_BYTES {
                    return Err(InputError::InvalidClipboard(format!("png of {} bytes", png.len())));
                }
                Content::Image(decode_png(&png)?)
            }
        };
        match &content {
            Content::Text(t) => b.write_text(t)?,
            Content::Image(i) => b.write_image(i)?,
        }
        self.primed = true;
        self.last_fingerprint = Some(content.fingerprint());
        self.last_token = b.change_token();
        Ok(())
    }
}

fn read_content<B: ClipBackend>(b: &mut B) -> Result<Option<Content>, InputError> {
    if let Some(t) = b.read_text()?
        && !t.is_empty()
    {
        return Ok(Some(Content::Text(t)));
    }
    if b.polls_images()
        && let Some(img) = b.read_image()?
    {
        return Ok(Some(Content::Image(img)));
    }
    Ok(None)
}

pub(crate) fn encode_png(img: &Rgba) -> Result<Vec<u8>, InputError> {
    use image::ImageEncoder;
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive)
        .write_image(&img.bytes, img.width, img.height, image::ExtendedColorType::Rgba8)
        .map_err(|e| InputError::InvalidClipboard(e.to_string()))?;
    Ok(out)
}

pub(crate) fn decode_png(png: &[u8]) -> Result<Rgba, InputError> {
    let bad = |e: image::ImageError| InputError::InvalidClipboard(e.to_string());
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(png), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(MAX_IMAGE_PIXELS * 4 + 1024 * 1024);
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    reader.limits(limits);
    let img = reader.decode().map_err(bad)?.to_rgba8();
    let (width, height) = img.dimensions();
    if width as u64 * height as u64 > MAX_IMAGE_PIXELS {
        return Err(InputError::InvalidClipboard(format!("image {width}x{height} too large")));
    }
    Ok(Rgba { width, height, bytes: img.into_raw() })
}

enum Cmd {
    SetRemote(ClipboardData),
    Stop,
}

/// Keeps the local clipboard in sync with a peer.
///
/// A dedicated thread polls the clipboard every 500 ms and sends local
/// changes (text; images on macOS/Windows) on the returned channel.
/// [`ClipboardSync::set_remote`] writes the peer's data locally without it
/// being echoed back. Contents are never logged. Dropping the handle (or the
/// receiver) stops the thread.
pub struct ClipboardSync {
    tx: mpsc::Sender<Cmd>,
}

impl ClipboardSync {
    /// Start syncing. Whatever is on the clipboard at this moment is *not*
    /// sent; only later changes are.
    pub fn spawn() -> (Self, tmpsc::Receiver<ClipboardData>) {
        Self::spawn_with(ArboardBackend::open)
    }

    pub(crate) fn spawn_with<B, F>(mut open: F) -> (Self, tmpsc::Receiver<ClipboardData>)
    where
        B: ClipBackend,
        F: FnMut() -> Result<B, InputError> + Send + 'static,
    {
        let (tx, rx) = mpsc::channel();
        let (out_tx, out_rx) = tmpsc::channel(16);
        let spawned = std::thread::Builder::new().name("kr-clipboard".into()).spawn(move || {
            let mut backend: Option<B> = None;
            let mut retry_at = Instant::now();
            let mut state = SyncState::default();
            let mut next_poll = Instant::now();
            loop {
                let wait = next_poll.saturating_duration_since(Instant::now());
                let cmd = match rx.recv_timeout(wait) {
                    Ok(c) => Some(c),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };
                if backend.is_none() && Instant::now() >= retry_at {
                    match open() {
                        Ok(b) => backend = Some(b),
                        Err(e) => {
                            warn!(error = %e, "clipboard unavailable");
                            retry_at = Instant::now() + BACKEND_RETRY;
                        }
                    }
                }
                match cmd {
                    Some(Cmd::Stop) => break,
                    Some(Cmd::SetRemote(data)) => match backend.as_mut() {
                        Some(b) => {
                            if let Err(e) = state.apply_remote(b, data) {
                                warn!(error = %e, "cannot apply remote clipboard");
                            }
                        }
                        None => warn!("clipboard unavailable; remote clipboard dropped"),
                    },
                    None => {}
                }
                if Instant::now() >= next_poll {
                    next_poll = Instant::now() + POLL_INTERVAL;
                    if let Some(b) = backend.as_mut()
                        && let Some(data) = state.poll(b)
                    {
                        match out_tx.try_send(data) {
                            Ok(()) => debug!("local clipboard change queued"),
                            Err(tmpsc::error::TrySendError::Full(_)) => warn!("clipboard channel full; change dropped"),
                            Err(tmpsc::error::TrySendError::Closed(_)) => break,
                        }
                    }
                }
                if out_tx.is_closed() {
                    break;
                }
            }
            debug!("clipboard thread exiting");
        });
        if let Err(e) = spawned {
            warn!(error = %e, "cannot start clipboard thread");
        }
        (Self { tx }, out_rx)
    }

    /// Apply the peer's clipboard locally (asynchronously, on the sync thread).
    pub fn set_remote(&self, data: ClipboardData) {
        let _ = self.tx.send(Cmd::SetRemote(data));
    }
}

impl Drop for ClipboardSync {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Stop);
    }
}

/// The real OS clipboard.
pub(crate) struct ArboardBackend {
    cb: arboard::Clipboard,
}

impl ArboardBackend {
    pub(crate) fn open() -> Result<Self, InputError> {
        Ok(Self { cb: arboard::Clipboard::new().map_err(|e| InputError::Clipboard(e.to_string()))? })
    }
}

fn not_available(e: &arboard::Error) -> bool {
    matches!(e, arboard::Error::ContentNotAvailable)
}

impl ClipBackend for ArboardBackend {
    fn change_token(&mut self) -> Option<u64> {
        os_change_token()
    }

    fn read_text(&mut self) -> Result<Option<String>, InputError> {
        match self.cb.get_text() {
            Ok(t) => Ok(Some(t)),
            Err(e) if not_available(&e) => Ok(None),
            Err(e) => Err(InputError::Clipboard(e.to_string())),
        }
    }

    fn read_image(&mut self) -> Result<Option<Rgba>, InputError> {
        match self.cb.get_image() {
            Ok(img) => Ok(Some(Rgba { width: img.width as u32, height: img.height as u32, bytes: img.bytes.into_owned() })),
            Err(e) if not_available(&e) => Ok(None),
            Err(e) => Err(InputError::Clipboard(e.to_string())),
        }
    }

    fn write_text(&mut self, text: &str) -> Result<(), InputError> {
        self.cb.set_text(text).map_err(|e| InputError::Clipboard(e.to_string()))
    }

    fn write_image(&mut self, img: &Rgba) -> Result<(), InputError> {
        let data = arboard::ImageData {
            width: img.width as usize,
            height: img.height as usize,
            bytes: Cow::Borrowed(&img.bytes),
        };
        self.cb.set_image(data).map_err(|e| InputError::Clipboard(e.to_string()))
    }

    fn polls_images(&self) -> bool {
        cfg!(any(target_os = "macos", windows))
    }
}

#[cfg(target_os = "macos")]
fn os_change_token() -> Option<u64> {
    use objc2_app_kit::NSPasteboard;
    let n = NSPasteboard::generalPasteboard().changeCount();
    Some(n as u64)
}

#[cfg(windows)]
fn os_change_token() -> Option<u64> {
    // SAFETY: argument-less query.
    let n = unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
    (n != 0).then_some(n as u64)
}

#[cfg(not(any(target_os = "macos", windows)))]
fn os_change_token() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    /// In-memory clipboard with an optional change counter.
    #[derive(Default)]
    struct Mem {
        content: Option<Content>,
        count: u64,
        has_token: bool,
        reads: usize,
    }

    #[derive(Clone, Default)]
    struct MemBackend(Arc<Mutex<Mem>>);

    impl MemBackend {
        fn with_token(has_token: bool) -> Self {
            let m = MemBackend::default();
            m.0.lock().unwrap().has_token = has_token;
            m
        }
        /// Simulates the user copying something.
        fn user_copies(&self, c: Content) {
            let mut m = self.0.lock().unwrap();
            m.content = Some(c);
            m.count += 1;
        }
        fn reads(&self) -> usize {
            self.0.lock().unwrap().reads
        }
        fn content(&self) -> Option<Content> {
            self.0.lock().unwrap().content.clone()
        }
    }

    impl ClipBackend for MemBackend {
        fn change_token(&mut self) -> Option<u64> {
            let m = self.0.lock().unwrap();
            m.has_token.then_some(m.count)
        }
        fn read_text(&mut self) -> Result<Option<String>, InputError> {
            let mut m = self.0.lock().unwrap();
            m.reads += 1;
            Ok(match &m.content {
                Some(Content::Text(t)) => Some(t.clone()),
                _ => None,
            })
        }
        fn read_image(&mut self) -> Result<Option<Rgba>, InputError> {
            Ok(match &self.0.lock().unwrap().content {
                Some(Content::Image(i)) => Some(i.clone()),
                _ => None,
            })
        }
        fn write_text(&mut self, text: &str) -> Result<(), InputError> {
            self.user_copies(Content::Text(text.into()));
            Ok(())
        }
        fn write_image(&mut self, img: &Rgba) -> Result<(), InputError> {
            self.user_copies(Content::Image(img.clone()));
            Ok(())
        }
        fn polls_images(&self) -> bool {
            true
        }
    }

    fn text(s: &str) -> Content {
        Content::Text(s.into())
    }

    #[test]
    fn initial_content_is_not_sent_but_changes_are() {
        for token in [true, false] {
            let mut b = MemBackend::with_token(token);
            b.user_copies(text("secret from before"));
            let mut s = SyncState::default();
            assert_eq!(s.poll(&mut b), None);
            assert_eq!(s.poll(&mut b), None);
            b.user_copies(text("hello"));
            assert_eq!(s.poll(&mut b), Some(ClipboardData::Text("hello".into())));
            assert_eq!(s.poll(&mut b), None, "same content is sent once");
        }
    }

    #[test]
    fn remote_data_is_not_echoed() {
        for token in [true, false] {
            let mut b = MemBackend::with_token(token);
            let mut s = SyncState::default();
            assert_eq!(s.poll(&mut b), None);
            s.apply_remote(&mut b, ClipboardData::Text("from peer".into())).unwrap();
            assert_eq!(b.content(), Some(text("from peer")));
            assert_eq!(s.poll(&mut b), None, "echo suppressed (token={token})");
            b.user_copies(text("local again"));
            assert_eq!(s.poll(&mut b), Some(ClipboardData::Text("local again".into())));
        }
    }

    #[test]
    fn token_avoids_reading_unchanged_clipboard() {
        let mut b = MemBackend::with_token(true);
        b.user_copies(text("x"));
        let mut s = SyncState::default();
        s.poll(&mut b);
        let reads = b.reads();
        for _ in 0..10 {
            s.poll(&mut b);
        }
        assert_eq!(b.reads(), reads, "no reads while the change counter is unchanged");
    }

    #[test]
    fn recopying_same_text_after_change_is_sent() {
        let mut b = MemBackend::with_token(true);
        let mut s = SyncState::default();
        s.poll(&mut b);
        b.user_copies(text("a"));
        assert!(s.poll(&mut b).is_some());
        b.user_copies(text("b"));
        assert!(s.poll(&mut b).is_some());
        b.user_copies(text("a"));
        assert_eq!(s.poll(&mut b), Some(ClipboardData::Text("a".into())));
    }

    #[test]
    fn images_roundtrip_as_png_and_are_not_echoed() {
        let mut b = MemBackend::with_token(true);
        let mut s = SyncState::default();
        s.poll(&mut b);
        let img = Rgba { width: 3, height: 2, bytes: (0..24).collect() };
        b.user_copies(Content::Image(img.clone()));
        let Some(ClipboardData::ImagePng(png)) = s.poll(&mut b) else { panic!("expected png") };
        assert_eq!(&png[1..4], b"PNG");
        assert_eq!(decode_png(&png).unwrap(), img);

        s.apply_remote(&mut b, ClipboardData::ImagePng(png)).unwrap();
        assert_eq!(b.content(), Some(Content::Image(img)));
        assert_eq!(s.poll(&mut b), None);
    }

    #[test]
    fn rejects_oversized_and_garbage_remote_data() {
        let mut b = MemBackend::with_token(true);
        let mut s = SyncState::default();
        assert!(s.apply_remote(&mut b, ClipboardData::Text("x".repeat(MAX_TEXT_BYTES + 1))).is_err());
        assert!(s.apply_remote(&mut b, ClipboardData::ImagePng(vec![0; 64])).is_err());
        assert!(s.apply_remote(&mut b, ClipboardData::ImagePng(vec![0; MAX_PNG_BYTES + 1])).is_err());
        assert_eq!(b.content(), None, "nothing written");
    }

    #[test]
    fn oversized_local_text_is_not_sent() {
        let mut b = MemBackend::with_token(false);
        let mut s = SyncState::default();
        s.poll(&mut b);
        b.user_copies(text(&"y".repeat(MAX_TEXT_BYTES + 1)));
        assert_eq!(s.poll(&mut b), None);
    }

    #[tokio::test]
    async fn threaded_sync_emits_changes_and_applies_remote() {
        let b = MemBackend::with_token(true);
        b.user_copies(text("before"));
        let handle = b.clone();
        let (sync, mut rx) = ClipboardSync::spawn_with(move || Ok(handle.clone()));
        tokio::time::sleep(Duration::from_millis(50)).await; // first poll primes
        b.user_copies(text("copied locally"));
        let got = tokio::time::timeout(Duration::from_secs(3), rx.recv()).await.unwrap();
        assert_eq!(got, Some(ClipboardData::Text("copied locally".into())));

        sync.set_remote(ClipboardData::Text("from peer".into()));
        tokio::time::sleep(Duration::from_millis(1200)).await; // > 2 polls
        assert_eq!(b.content(), Some(text("from peer")));
        assert!(rx.try_recv().is_err(), "remote text must not be echoed");
        drop(sync);
    }
}
