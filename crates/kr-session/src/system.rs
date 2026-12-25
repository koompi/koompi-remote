//! Real backends (kr-media capture, kr-input injection and clipboard).
//!
//! Desktop only: phones and tablets have no counterpart to these, so the
//! module and its two crates are left out of iOS and Android builds
//! (ARCHITECTURE §4.5). Those processes start from [`crate::Backends::none`].

use std::sync::OnceLock;

use futures::future::BoxFuture;
use kr_input::{ClipboardSync, Injector, InputError, MAX_PNG_BYTES, MAX_TEXT_BYTES};
use kr_media::{MediaError, StreamConfig, VideoStream};
use tokio::sync::broadcast;

use crate::{
    ClipboardBackend, ClipboardData, DisplayInfo, FrameStream, InjectError, InputBackend, InputEvent, Quality, Result,
    ScreenBackend, SessionError, VideoFrame,
};

const CLIPBOARD_FANOUT: usize = 16;

fn media_error(e: MediaError) -> SessionError {
    match e {
        MediaError::PermissionDenied => SessionError::Media(
            "Screen Recording permission is not granted on this device \
             (System Settings › Privacy & Security › Screen Recording)"
                .into(),
        ),
        MediaError::InvalidDisplay(i) => SessionError::Media(format!("display {i} does not exist")),
        MediaError::ScreenBlocked => SessionError::ScreenBlocked,
        other => SessionError::Media(other.to_string()),
    }
}

// ------------------------------------------------------------------ screen

/// Screen capture through kr-media (`list_displays` / `start_stream`).
#[derive(Debug, Default, Clone, Copy)]
pub struct SystemScreen;

impl SystemScreen {
    /// The OS capturer.
    pub fn new() -> Self {
        Self
    }
}

impl ScreenBackend for SystemScreen {
    fn displays(&self) -> Result<Vec<DisplayInfo>> {
        kr_media::list_displays().map_err(media_error)
    }

    fn start(&self, display: u32, quality: Quality) -> Result<Box<dyn FrameStream>> {
        let stream = kr_media::start_stream(StreamConfig { display, quality, max_fps: 0 }).map_err(media_error)?;
        Ok(Box::new(SystemStream(stream)))
    }
}

struct SystemStream(VideoStream);

impl FrameStream for SystemStream {
    fn next_frame(&mut self) -> BoxFuture<'_, Result<Option<VideoFrame>>> {
        Box::pin(async move {
            match self.0.next_frame().await {
                Ok(frame) => Ok(Some(frame)),
                Err(MediaError::StreamClosed) => Ok(None),
                Err(e) => Err(media_error(e)),
            }
        })
    }
    fn request_keyframe(&self) {
        self.0.request_keyframe();
    }
    fn set_quality(&self, quality: Quality) {
        self.0.set_quality(quality);
    }
    fn select_display(&self, index: u32) -> Result<()> {
        self.0.select_display(index).map_err(media_error)
    }
}

// ------------------------------------------------------------------ input

/// Input injection through kr-input's [`Injector`]. The injector thread is
/// started on the first event (never for devices that are only viewed).
#[derive(Default)]
pub struct SystemInput {
    injector: OnceLock<Option<Injector>>,
}

impl SystemInput {
    /// Lazy OS injector.
    pub fn new() -> Self {
        Self::default()
    }

    fn injector(&self) -> Option<&Injector> {
        self.injector
            .get_or_init(|| match Injector::spawn() {
                Ok(i) => Some(i),
                Err(e) => {
                    tracing::error!(error = %e, "cannot start the input injector; remote input is disabled");
                    None
                }
            })
            .as_ref()
    }
}

impl InputBackend for SystemInput {
    fn inject(&self, display: u32, event: InputEvent) {
        if let Some(i) = self.injector() {
            i.inject(display, event);
        }
    }
    fn release_all(&self) {
        // Nothing can be held if the injector never started.
        if let Some(Some(i)) = self.injector.get() {
            i.release_all();
        }
    }
    fn try_inject(&self, display: u32, event: InputEvent) -> std::result::Result<(), InjectError> {
        let Some(i) = self.injector() else {
            return Err(InjectError::Unavailable("input injection is not available".into()));
        };
        i.try_inject(display, event).map_err(|e| match e {
            InputError::QueueFull => InjectError::QueueFull,
            other => InjectError::Unavailable(other.to_string()),
        })
    }
    fn cancel_pending(&self) {
        // Never starts the injector just to cancel.
        if let Some(Some(i)) = self.injector.get() {
            i.cancel_pending();
        }
    }
}

// ------------------------------------------------------------------ clipboard

/// The OS clipboard through kr-input's [`ClipboardSync`] (500 ms polling, echo
/// suppression), fanned out to every session over a broadcast channel.
/// Polling starts on the first `subscribe`/`set`, not before.
pub struct SystemClipboard {
    tx: broadcast::Sender<ClipboardData>,
    sync: OnceLock<ClipboardSync>,
}

impl Default for SystemClipboard {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemClipboard {
    /// Lazy OS clipboard.
    pub fn new() -> Self {
        Self { tx: broadcast::channel(CLIPBOARD_FANOUT).0, sync: OnceLock::new() }
    }

    fn sync(&self) -> &ClipboardSync {
        self.sync.get_or_init(|| {
            let (sync, mut changes) = ClipboardSync::spawn();
            let tx = self.tx.clone();
            let fanout = std::thread::Builder::new().name("kr-clipboard-fanout".into()).spawn(move || {
                while let Some(data) = changes.blocking_recv() {
                    // No subscribers is fine (no session wants it right now).
                    let _ = tx.send(data);
                }
            });
            if let Err(e) = fanout {
                tracing::error!(error = %e, "cannot start the clipboard fan-out thread; clipboard sync is disabled");
            }
            sync
        })
    }
}

impl ClipboardBackend for SystemClipboard {
    fn subscribe(&self) -> broadcast::Receiver<ClipboardData> {
        let _ = self.sync();
        self.tx.subscribe()
    }
    fn set(&self, data: ClipboardData) -> Result<()> {
        // Same limits kr-input enforces, checked here so refusals are known.
        let (len, max) = match &data {
            ClipboardData::Text(t) => (t.len(), MAX_TEXT_BYTES),
            ClipboardData::ImagePng(p) => (p.len(), MAX_PNG_BYTES),
        };
        if len > max {
            return Err(SessionError::Input(format!("clipboard data of {len} bytes is too large")));
        }
        self.sync().set_remote(data);
        Ok(())
    }
}
