//! No-op backends, for devices that only view (the real ones are in `system`).

use tokio::sync::broadcast;

use crate::{
    ClipboardBackend, ClipboardData, DisplayInfo, FrameStream, InputBackend, InputEvent, Quality, Result,
    ScreenBackend, SessionError,
};

// ------------------------------------------------------------------ screen

/// No screen sharing: every host session fails at stream start.
#[derive(Debug, Default, Clone, Copy)]
pub struct NullScreen;

impl ScreenBackend for NullScreen {
    fn displays(&self) -> Result<Vec<DisplayInfo>> {
        Err(SessionError::Media("screen sharing is disabled on this device".into()))
    }
    fn start(&self, _display: u32, _quality: Quality) -> Result<Box<dyn FrameStream>> {
        Err(SessionError::Media("screen sharing is disabled on this device".into()))
    }
}

// ------------------------------------------------------------------ input

/// Drops every input event (view-only devices, the CLI without `--allow-input`).
#[derive(Debug, Default, Clone, Copy)]
pub struct NullInput;

impl InputBackend for NullInput {
    fn inject(&self, _display: u32, _event: InputEvent) {}
    fn release_all(&self) {}
}

// ------------------------------------------------------------------ clipboard

/// Never reports local changes and ignores peer data.
pub struct NullClipboard {
    tx: broadcast::Sender<ClipboardData>,
}

impl Default for NullClipboard {
    fn default() -> Self {
        Self::new()
    }
}

impl NullClipboard {
    /// A clipboard that does nothing.
    pub fn new() -> Self {
        Self { tx: broadcast::channel(1).0 }
    }
}

impl ClipboardBackend for NullClipboard {
    fn subscribe(&self) -> broadcast::Receiver<ClipboardData> {
        self.tx.subscribe()
    }
    fn set(&self, _data: ClipboardData) -> Result<()> {
        Err(SessionError::Input("clipboard sync is disabled".into()))
    }
}
