//! Peer <-> peer session messages. Only ever sent inside the E2E Noise channel.
//!
//! Roles: the **viewer** controls, the **host** is controlled.
//!
//! Handshake inside the encrypted channel:
//! 1. both -> `Identity`: binds the Noise handshake hash to the ed25519 key the
//!    rendezvous server vouched for; mismatch => abort.
//! 2. viewer -> `ViewerHello`
//! 3. host -> `HostHello`: tells the viewer what auth the host requires.
//! 4. viewer -> `AuthRequest`: password if it has one, else waits for the accept prompt.
//! 5. host -> `AuthResult`: after the password check and/or the user clicking Accept.
//! 6. host -> `DisplayList`, then a stream of `VideoFrame`.
//! 7. viewer -> `Input`, `Clipboard`, `Chat`, `FrameAck`, ...

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SessionMsg {
    // ---- channel binding / auth -------------------------------------------------
    /// `signature` = ed25519 sig (64 bytes) over the Noise handshake hash.
    Identity { public_key: [u8; 32], signature: Vec<u8> },
    ViewerHello(PeerInfo),
    HostHello { info: PeerInfo, auth: AuthMode },
    AuthRequest { password: Option<String>, requested: Permissions },
    AuthResult(AuthResult),

    // ---- video ------------------------------------------------------------------
    DisplayList { displays: Vec<DisplayInfo>, active: u32 },
    VideoFrame(VideoFrame),
    /// Viewer acknowledges a frame; host uses it for flow control (keep at most a
    /// few frames in flight so latency stays low on slow links).
    FrameAck { seq: u64 },
    SelectDisplay { index: u32 },
    SetQuality(Quality),
    /// Viewer asks for a full refresh (e.g. after resizing / tab switch).
    RequestKeyframe,

    // ---- input / clipboard / chat ---------------------------------------------
    Input(InputEvent),
    Clipboard(ClipboardData),
    Chat { text: String },

    // ---- file transfer (ARCHITECTURE §3.1), both directions while the host has
    // granted `file_transfer`. Ids: viewer odd, host even. ---------------------
    /// Sender: I want to send this file (`name` = base name, `size` in bytes).
    FileOffer { transfer_id: u32, name: String, size: u64 },
    /// Receiver: ready, the temporary file exists.
    FileAccept { transfer_id: u32 },
    /// Sender: the next bytes (`offset` contiguous from 0, `data` ≤ 256 KiB).
    FileChunk { transfer_id: u32, offset: u64, data: Vec<u8> },
    /// Sender: every byte sent. Receiver's reply: saved under its final name.
    FileDone { transfer_id: u32 },
    /// Either side: stop. `reason` is a transfer reason code string.
    FileCancel { transfer_id: u32, reason: String },

    // ---- control --------------------------------------------------------------
    Ping { nonce: u64, sent_ms: u64 },
    Pong { nonce: u64, sent_ms: u64 },
    /// Host granted/revoked permissions mid-session.
    PermissionsChanged(Permissions),
    Close { reason: CloseReason },

    // ---- appended later: postcard numbers variants by position, so new
    // variants go here and never move the ones above ------------------------
    /// Receiver: bytes of a transfer written so far (flow control, §3.1).
    FileAck { transfer_id: u32, received: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerInfo {
    pub display_name: String,
    /// e.g. "macOS 15.2", "Windows 11", "Linux (KOOMPI OS)"
    pub os: String,
    pub app_version: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuthMode {
    /// The person at the host must click Accept.
    Interactive,
    /// Unattended access: a correct password is enough.
    Password,
    /// Password if supplied and correct, otherwise fall back to the Accept prompt.
    PasswordOrInteractive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Permissions {
    pub view: bool,
    pub control_input: bool,
    pub clipboard: bool,
    pub file_transfer: bool,
}

impl Permissions {
    pub const FULL: Self = Self { view: true, control_input: true, clipboard: true, file_transfer: true };
    pub const VIEW_ONLY: Self = Self { view: true, control_input: false, clipboard: false, file_transfer: false };
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuthResult {
    Accepted { granted: Permissions },
    Rejected { reason: RejectReason },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RejectReason {
    DeclinedByUser,
    WrongPassword,
    Timeout,
    TooManyAttempts,
    HostBusy,
    /// The viewer did not complete authentication in time (distinct from the
    /// host user not answering the accept prompt, which is `Timeout`).
    AuthTimeout,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloseReason {
    UserClosed,
    HostEnded,
    ProtocolError,
    Timeout,
    /// The host's screen capture failed (e.g. permission revoked).
    CaptureFailed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayInfo {
    pub index: u32,
    pub name: String,
    /// Physical pixels (what the capturer produces).
    pub width: u32,
    pub height: u32,
    /// Backing scale factor (2.0 on Retina).
    pub scale_milli: u32,
    pub primary: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality {
    /// Lower resolution / quality, prioritise frame rate.
    Speed,
    Balanced,
    /// Full resolution, high JPEG quality.
    Best,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VideoCodec {
    /// Each rect is an independent baseline JPEG.
    Jpeg,
    /// Reserved: Annex-B H.264 access unit in a single full-frame rect (WebCodecs on the viewer).
    H264,
}

/// One update of the remote screen. `rects` cover only regions that changed
/// since the previous frame unless `keyframe` is set, in which case they cover
/// the whole `width x height` surface.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VideoFrame {
    pub seq: u64,
    pub display: u32,
    /// Size of the full (possibly downscaled) frame surface in pixels.
    pub width: u32,
    pub height: u32,
    pub codec: VideoCodec,
    pub keyframe: bool,
    /// Host capture time, ms since UNIX epoch (for latency stats).
    pub captured_ms: u64,
    pub rects: Vec<FrameRect>,
    /// Remote cursor position in frame pixels, if known.
    pub cursor: Option<(u32, u32)>,
    /// The host's cursor is already drawn into the pixels (macOS ScreenCaptureKit);
    /// the viewer must not draw its own remote-cursor marker.
    pub cursor_in_frame: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrameRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

/// Coordinates are normalised to the active display: 0.0 = left/top, 1.0 = right/bottom.
/// The host maps them to its own logical (point) coordinates, which sidesteps
/// HiDPI and viewer-side scaling mismatches.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum InputEvent {
    MouseMove { x: f32, y: f32 },
    MouseButton { button: MouseButton, down: bool, x: f32, y: f32 },
    /// Scroll deltas in pixels (browser WheelEvent deltaMode=0 semantics).
    Wheel { dx: f32, dy: f32 },
    /// Physical key using the W3C `KeyboardEvent.code` name, e.g. "KeyA",
    /// "ShiftLeft", "Enter", "ArrowUp", "F5". The host maps it to a native keycode.
    Key { code: String, down: bool },
    /// Committed text (IME / paste-as-typing). Injected as unicode, not keycodes.
    Text { text: String },
    /// Viewer released all keys (window blur) — host must release anything still held.
    ReleaseAll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipboardData {
    Text(String),
    /// PNG-encoded image.
    ImagePng(Vec<u8>),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_video_frame() {
        let msg = SessionMsg::VideoFrame(VideoFrame {
            seq: 7,
            display: 0,
            width: 1920,
            height: 1080,
            codec: VideoCodec::Jpeg,
            keyframe: true,
            captured_ms: 1,
            rects: vec![FrameRect { x: 0, y: 0, w: 64, h: 64, data: vec![0xFF, 0xD8, 0xFF] }],
            cursor: Some((10, 20)),
            cursor_in_frame: false,
        });
        let bytes = crate::encode(&msg).unwrap();
        let back: SessionMsg = crate::decode(&bytes).unwrap();
        assert_eq!(msg, back);
    }

    #[test]
    fn roundtrip_input() {
        let msg = SessionMsg::Input(InputEvent::Key { code: "KeyA".into(), down: true });
        let back: SessionMsg = crate::decode(&crate::encode(&msg).unwrap()).unwrap();
        assert_eq!(msg, back);
    }

    #[test]
    fn roundtrip_file_transfer() {
        for msg in [
            SessionMsg::FileOffer { transfer_id: 1, name: "report.pdf".into(), size: 64 << 30 },
            SessionMsg::FileAccept { transfer_id: 1 },
            SessionMsg::FileChunk { transfer_id: 1, offset: 65_536, data: vec![7; 300] },
            SessionMsg::FileDone { transfer_id: 2 },
            SessionMsg::FileCancel { transfer_id: 3, reason: "write_failed".into() },
            SessionMsg::FileAck { transfer_id: 4, received: 524_288 },
        ] {
            let back: SessionMsg = crate::decode(&crate::encode(&msg).unwrap()).unwrap();
            assert_eq!(msg, back);
        }
    }

    /// Variants are numbered by position: `FileAck` comes after `Close`, so
    /// every earlier message keeps its number (older peers still decode them).
    #[test]
    fn variant_numbers_are_stable() {
        let tag = |msg: &SessionMsg| crate::encode(msg).unwrap()[0];
        assert_eq!(tag(&SessionMsg::FileOffer { transfer_id: 0, name: String::new(), size: 0 }), 14);
        assert_eq!(tag(&SessionMsg::FileCancel { transfer_id: 0, reason: String::new() }), 18);
        assert_eq!(tag(&SessionMsg::Close { reason: CloseReason::UserClosed }), 22);
        assert_eq!(tag(&SessionMsg::FileAck { transfer_id: 0, received: 0 }), 23);
    }
}
