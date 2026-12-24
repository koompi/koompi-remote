/// Errors returned by kr-media.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum MediaError {
    /// The display index does not exist (any more).
    #[error("no display with index {0}")]
    InvalidDisplay(u32),
    /// macOS Screen Recording permission is not granted to this process.
    #[error("screen recording permission not granted")]
    PermissionDenied,
    /// The OS capture API failed.
    #[error("screen capture failed: {0}")]
    Capture(String),
    /// Windows is showing its secure desktop (a UAC prompt, the lock or sign-in
    /// screen), which programs cannot capture. Capture resumes when it closes.
    #[error("Windows is showing a protected screen")]
    ScreenBlocked,
    /// Linux on Wayland: the person at the computer said no in the desktop's own
    /// question, didn't answer it, or stopped sharing later. Final for this
    /// stream: asking again by itself would undo their choice.
    #[error("{0}")]
    Refused(&'static str),
    /// A frame handed to the encoder was malformed (size/length mismatch).
    #[error("invalid frame: {0}")]
    InvalidFrame(String),
    /// Resizing failed.
    #[error("resize failed: {0}")]
    Resize(String),
    /// JPEG encoding failed.
    #[error("jpeg encoding failed: {0}")]
    Encode(String),
    /// The capture thread has stopped; the stream must be recreated.
    #[error("video stream closed")]
    StreamClosed,
    /// Not supported on this platform.
    #[error("not supported on this platform: {0}")]
    Unsupported(&'static str),
    /// Spawning a helper process or thread failed.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}
