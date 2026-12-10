/// Errors returned by kr-input.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum InputError {
    /// macOS Accessibility permission is not granted to this process.
    #[error("accessibility permission not granted")]
    PermissionDenied,
    /// The input backend (CGEvent / SendInput / X11) could not be opened.
    #[error("input backend unavailable: {0}")]
    Unavailable(String),
    /// Injecting an event failed (e.g. blocked by UIPI or a secure desktop).
    #[error("input injection failed: {0}")]
    Inject(String),
    /// The injector's bounded queue is full; the event was not queued. A peer
    /// causing this is sending input faster than the OS can inject it.
    #[error("input queue full")]
    QueueFull,
    /// Clipboard access failed.
    #[error("clipboard error: {0}")]
    Clipboard(String),
    /// Clipboard payload rejected (too large or undecodable).
    #[error("invalid clipboard data: {0}")]
    InvalidClipboard(String),
    /// Display enumeration failed.
    #[error("display enumeration failed: {0}")]
    Display(#[from] kr_media::MediaError),
    /// Spawning a thread failed.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}
