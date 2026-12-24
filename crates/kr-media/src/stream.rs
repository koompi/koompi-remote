//! Pull-model video stream on a dedicated capture thread.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kr_proto::session::{Quality, VideoFrame};
use tokio::sync::mpsc as tmpsc;
use tracing::{debug, info, warn};

use crate::MediaError;
use crate::capture::{Grabbed, Source, Waker, cursor_fraction, now_ms, screen_blocked};
use crate::display::{DisplayLayout, display_layout, enumerate};
use crate::encoder::{FrameEncoder, FrameMeta, FrameStats};
use crate::permissions::screen_recording_granted;
use crate::quality::QualityPreset;

/// Consecutive capture failures before the waiting consumer is told about them
/// (transient failures, e.g. during a display mode switch, are retried silently).
const REPORT_AFTER_FAILURES: u32 = 3;
/// Back-off between attempts to (re)open a failed capture source.
const REOPEN_BACKOFF: Duration = Duration::from_millis(1000);

/// What to stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamConfig {
    /// Display index as in [`crate::list_displays`].
    pub display: u32,
    /// Initial quality preset.
    pub quality: Quality,
    /// Extra frame-rate cap on top of the quality preset; `0` = preset rate.
    pub max_fps: u32,
}

impl Default for StreamConfig {
    fn default() -> Self {
        Self { display: 0, quality: Quality::Balanced, max_fps: 0 }
    }
}

/// A capture session for one display (OS-backed, or fake in tests).
pub(crate) trait FrameSource {
    /// Poll sources capture now; push sources return the newest unseen frame.
    fn grab(&mut self) -> Result<Option<Grabbed>, MediaError>;
    /// Push sources only deliver frames when the screen changed.
    fn is_push(&self) -> bool;
    /// Cursor position as a fraction of the display, if known.
    fn cursor(&self) -> Option<(f32, f32)>;
    /// Whether captured pixels already include the cursor.
    fn cursor_in_frame(&self) -> bool {
        false
    }
}

/// Opens [`FrameSource`]s; lives on the capture thread. Push sources call
/// `wake` whenever a new frame is waiting.
pub(crate) trait SourceOpener {
    type Source: FrameSource;
    fn open(&mut self, display: u32, preset: &QualityPreset, fps: u32, wake: Waker)
    -> Result<Self::Source, MediaError>;
}

/// Real OS capture.
struct OsSource {
    source: Source,
    layout: DisplayLayout,
}

impl FrameSource for OsSource {
    fn grab(&mut self) -> Result<Option<Grabbed>, MediaError> {
        self.source.grab()
    }
    fn is_push(&self) -> bool {
        self.source.is_push()
    }
    fn cursor(&self) -> Option<(f32, f32)> {
        cursor_fraction(&self.layout.bounds)
    }
    fn cursor_in_frame(&self) -> bool {
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        if matches!(self.source, Source::Portal(_)) {
            return true; // asked for with CursorMode::EMBEDDED
        }
        // Besides that, only the macOS ScreenCaptureKit push path is configured with captures_cursor(true).
        cfg!(target_os = "macos") && self.source.is_push()
    }
}

struct OsOpener {
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    portal: PortalHold,
}

/// The portal session this stream uses. Held while streaming, also between two
/// displays or qualities: letting go would close it and ask the user again.
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
struct PortalHold {
    cancel: crate::portal::Cancel,
    session: Option<Arc<crate::portal::PortalSession>>,
    refused: Option<&'static str>,
}

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
impl PortalHold {
    fn session(&mut self) -> Result<Arc<crate::portal::PortalSession>, MediaError> {
        if let Some(why) = self.refused {
            return Err(MediaError::Refused(why));
        }
        let result = match &self.session {
            Some(s) if s.is_closed() => Err(MediaError::Refused(crate::portal::STOPPED)),
            Some(s) => return Ok(s.clone()),
            None => crate::portal::open(&self.cancel),
        };
        match &result {
            Ok(s) => self.session = Some(s.clone()),
            Err(MediaError::Refused(why)) => self.refused = Some(why),
            Err(_) => {}
        }
        result
    }

    fn open(&mut self, display: u32, fps: u32, wake: Waker) -> Result<OsSource, MediaError> {
        let session = self.session()?;
        let stream = session.stream(display).ok_or(MediaError::InvalidDisplay(display))?;
        let layout =
            session.layouts().into_iter().find(|l| l.index == display).ok_or(MediaError::InvalidDisplay(display))?;
        let source = crate::pipewire_stream::PipewireStream::open(session.clone(), stream.node, fps, wake)?;
        let index = display;
        info!(index, node = stream.node, "capture source opened through the desktop portal");
        Ok(OsSource { source: Source::Portal(source), layout })
    }
}

impl SourceOpener for OsOpener {
    type Source = OsSource;
    fn open(&mut self, display: u32, preset: &QualityPreset, fps: u32, wake: Waker) -> Result<OsSource, MediaError> {
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        if crate::portal::supported() {
            return self.portal.open(display, fps, wake);
        }
        let (monitor, layout) = enumerate()?
            .into_iter()
            .find(|(_, l)| l.index == display)
            .ok_or(MediaError::InvalidDisplay(display))?;
        let source = Source::open(monitor, &layout, preset, fps, wake)?;
        let index = display;
        info!(index, push = source.is_push(), w = layout.pixel_width, h = layout.pixel_height, "capture source opened");
        Ok(OsSource { source, layout })
    }
}

type DisplayCount = fn() -> Result<u32, MediaError>;

fn os_display_count() -> Result<u32, MediaError> {
    Ok(display_layout()?.len() as u32)
}

enum Cmd {
    Demand,
    /// A push source has a new frame (or ended).
    FrameReady,
    Keyframe,
    Quality(Quality),
    Display(u32),
    Stop,
}

struct Shared {
    stats: Mutex<FrameStats>,
    display: AtomicU32,
}

/// A running screen stream (see [`start_stream`]).
///
/// Dropping it stops the capture thread.
pub struct VideoStream {
    cmd: mpsc::Sender<Cmd>,
    frames: tmpsc::Receiver<Result<VideoFrame, MediaError>>,
    demand_outstanding: bool,
    shared: Arc<Shared>,
    display_count: DisplayCount,
    /// Dropped with the stream: takes an unanswered question off the screen.
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    _asking: Option<crate::portal::CancelGuard>,
}

/// Start streaming `cfg.display` on a dedicated capture thread.
///
/// Fails fast if Screen Recording permission is missing (macOS) or the display
/// does not exist; the OS capture session itself is opened on the capture
/// thread, so its errors surface from [`VideoStream::next_frame`].
pub fn start_stream(cfg: StreamConfig) -> Result<VideoStream, MediaError> {
    if !screen_recording_granted() {
        return Err(MediaError::PermissionDenied);
    }
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    {
        let (guard, cancel) = crate::portal::cancel_pair();
        let portal = PortalHold { cancel, session: None, refused: None };
        let mut stream = start_with(cfg, || OsOpener { portal }, os_display_count)?;
        stream._asking = Some(guard);
        Ok(stream)
    }
    #[cfg(not(all(target_os = "linux", not(target_env = "ohos"))))]
    start_with(cfg, || OsOpener {}, os_display_count)
}

/// `make_opener` runs on the capture thread (OS capture objects are not `Send`).
pub(crate) fn start_with<O, F>(cfg: StreamConfig, make_opener: F, display_count: DisplayCount) -> Result<VideoStream, MediaError>
where
    O: SourceOpener,
    F: FnOnce() -> O + Send + 'static,
{
    if cfg.display >= display_count()? {
        return Err(MediaError::InvalidDisplay(cfg.display));
    }
    let (cmd_tx, cmd_rx) = mpsc::channel();
    // Capacity 1 is enough: at most one demand is outstanding at a time.
    let (frame_tx, frame_rx) = tmpsc::channel(1);
    let shared = Arc::new(Shared { stats: Mutex::new(FrameStats::default()), display: AtomicU32::new(cfg.display) });
    let worker_shared = shared.clone();
    let wake_tx = cmd_tx.clone();
    std::thread::Builder::new()
        .name("kr-capture".into())
        .spawn(move || Worker::new(cfg, make_opener(), cmd_rx, wake_tx, frame_tx, worker_shared).run())?;
    info!(display = cfg.display, quality = ?cfg.quality, "video stream started");
    Ok(VideoStream {
        cmd: cmd_tx,
        frames: frame_rx,
        demand_outstanding: false,
        shared,
        display_count,
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        _asking: None,
    })
}

impl VideoStream {
    /// Pull model: waits until the next frame interval AND something changed,
    /// then returns a frame whose rects cover everything that changed since the
    /// *previously returned* frame (so backpressure never loses dirty regions).
    /// The first frame, and the first after [`Self::request_keyframe`],
    /// [`Self::set_quality`] or [`Self::select_display`], is a keyframe.
    ///
    /// Cancel-safe: if the future is dropped, the frame being prepared is
    /// returned by the next call. Capture/encode errors are not fatal (call
    /// again to keep waiting); [`MediaError::StreamClosed`] is.
    pub async fn next_frame(&mut self) -> Result<VideoFrame, MediaError> {
        if !self.demand_outstanding {
            self.cmd.send(Cmd::Demand).map_err(|_| MediaError::StreamClosed)?;
            self.demand_outstanding = true;
        }
        let res = self.frames.recv().await;
        self.demand_outstanding = false;
        res.unwrap_or(Err(MediaError::StreamClosed))
    }

    /// Make the next frame a full keyframe (even if nothing changed).
    pub fn request_keyframe(&self) {
        let _ = self.cmd.send(Cmd::Keyframe);
    }

    /// Switch quality preset; the next frame is a keyframe at the new size.
    pub fn set_quality(&self, q: Quality) {
        let _ = self.cmd.send(Cmd::Quality(q));
    }

    /// Switch to another display; the next frame is a keyframe of it.
    pub fn select_display(&self, index: u32) -> Result<(), MediaError> {
        if index >= (self.display_count)()? {
            return Err(MediaError::InvalidDisplay(index));
        }
        self.shared.display.store(index, Ordering::Relaxed);
        self.cmd.send(Cmd::Display(index)).map_err(|_| MediaError::StreamClosed)
    }

    /// Display currently being streamed.
    pub fn display(&self) -> u32 {
        self.shared.display.load(Ordering::Relaxed)
    }

    /// Timings and sizes of the most recently produced frame.
    pub fn last_stats(&self) -> FrameStats {
        self.shared.stats.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

impl Drop for VideoStream {
    fn drop(&mut self) {
        let _ = self.cmd.send(Cmd::Stop);
    }
}

struct Worker<O: SourceOpener> {
    opener: O,
    cmd_rx: mpsc::Receiver<Cmd>,
    wake_tx: mpsc::Sender<Cmd>,
    frame_tx: tmpsc::Sender<Result<VideoFrame, MediaError>>,
    shared: Arc<Shared>,
    display: u32,
    max_fps: u32,
    encoder: FrameEncoder,
    source: Option<O::Source>,
    demand: bool,
    /// A push source had nothing new; sleep until it wakes us.
    parked: bool,
    interval: Duration,
    /// Earliest time the next frame may be produced.
    next_tick: Instant,
    reopen_at: Instant,
    failures: u32,
}

impl<O: SourceOpener> Worker<O> {
    fn new(
        cfg: StreamConfig,
        opener: O,
        cmd_rx: mpsc::Receiver<Cmd>,
        wake_tx: mpsc::Sender<Cmd>,
        frame_tx: tmpsc::Sender<Result<VideoFrame, MediaError>>,
        shared: Arc<Shared>,
    ) -> Self {
        let now = Instant::now();
        let mut w = Self {
            opener,
            cmd_rx,
            wake_tx,
            frame_tx,
            shared,
            display: cfg.display,
            max_fps: cfg.max_fps,
            encoder: FrameEncoder::new(cfg.quality),
            source: None,
            demand: false,
            parked: false,
            interval: Duration::ZERO,
            next_tick: now,
            reopen_at: now,
            failures: 0,
        };
        w.update_interval();
        w
    }

    fn fps(&self) -> u32 {
        self.encoder.preset().effective_fps(self.max_fps)
    }

    fn update_interval(&mut self) {
        self.interval = Duration::from_secs_f64(1.0 / self.fps().max(1) as f64);
    }

    fn run(mut self) {
        // Open eagerly so the first frame is ready quickly.
        self.ensure_source();
        loop {
            let now = Instant::now();
            let ready = self.demand && !self.parked;
            if ready && now >= self.next_tick {
                self.tick(now);
                continue;
            }
            let wait = if ready { self.next_tick - now } else { Duration::from_millis(500) };
            let cmd = self.cmd_rx.recv_timeout(wait);
            // Any command, a new frame, or the periodic timeout re-checks the source.
            self.parked = false;
            match cmd {
                Ok(Cmd::Stop) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(cmd) => self.handle(cmd),
                Err(RecvTimeoutError::Timeout) => {}
            }
            if self.frame_tx.is_closed() {
                break;
            }
        }
        debug!("capture thread exiting");
        // Dropping `source` stops the OS capture session.
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::Demand => self.demand = true,
            Cmd::FrameReady => {}
            Cmd::Keyframe => self.encoder.request_keyframe(),
            Cmd::Quality(q) => {
                if q != self.encoder.quality() {
                    self.encoder.set_quality(q);
                    self.update_interval();
                    // Push sources bake fps and capture size in; reopen them.
                    if self.source.as_ref().is_some_and(FrameSource::is_push) {
                        self.source = None;
                        self.reopen_at = Instant::now();
                    }
                }
            }
            Cmd::Display(i) => {
                if i != self.display || self.source.is_none() {
                    self.display = i;
                    self.source = None;
                    self.encoder.reset();
                    self.reopen_at = Instant::now();
                }
            }
            Cmd::Stop => {}
        }
    }

    fn ensure_source(&mut self) -> Option<MediaError> {
        if self.source.is_some() || Instant::now() < self.reopen_at {
            return None;
        }
        let preset = self.encoder.preset();
        let tx = self.wake_tx.clone();
        let wake: Waker = Box::new(move || {
            let _ = tx.send(Cmd::FrameReady);
        });
        match self.opener.open(self.display, &preset, self.fps(), wake) {
            Ok(src) => {
                self.source = Some(src);
                None
            }
            Err(e) => {
                warn!(error = %e, display = self.display, "cannot open capture source");
                self.reopen_at = Instant::now() + REOPEN_BACKOFF;
                Some(e)
            }
        }
    }

    fn tick(&mut self, now: Instant) {
        let earliest = self.next_tick;
        self.next_tick = now + self.interval;
        if let Some(e) = self.ensure_source() {
            self.fail(e, true);
            return;
        }
        let Some(source) = self.source.as_mut() else { return };
        let grabbed = match source.grab() {
            Ok(g) => g,
            Err(e) => {
                // Re-enumerate on the next attempt: the display may be gone or
                // have changed mode.
                self.source = None;
                self.reopen_at = Instant::now() + Duration::from_millis(100);
                self.fail(e, false);
                return;
            }
        };
        let cursor = source.cursor();
        let cursor_in_frame = source.cursor_in_frame();
        let push = source.is_push();
        let (result, capture_time) = match grabbed {
            Some(g) => {
                let meta = FrameMeta { display: self.display, captured_ms: g.captured_ms, cursor, cursor_in_frame };
                (self.encoder.encode(g.frame, meta), g.capture_time)
            }
            // Push source and nothing changed: only a pending keyframe forces output.
            None if self.encoder.keyframe_pending() && self.encoder.has_reference() => {
                let meta = FrameMeta { display: self.display, captured_ms: now_ms(), cursor, cursor_in_frame };
                (self.encoder.reencode_keyframe(meta), Duration::ZERO)
            }
            None => {
                // Push source, nothing new: wait for its wake-up instead of a
                // whole interval, so frames go out as soon as they arrive.
                self.next_tick = earliest;
                self.parked = true;
                return;
            }
        };
        match result {
            Ok(Some(frame)) => {
                self.failures = 0;
                let mut stats = self.encoder.last_stats().clone();
                stats.capture = capture_time;
                *self.shared.stats.lock().unwrap_or_else(|e| e.into_inner()) = stats;
                self.send(Ok(frame));
            }
            Ok(None) => {
                self.failures = 0;
                if push {
                    self.next_tick = earliest;
                    self.parked = true;
                }
            }
            Err(e) => self.fail(e, false),
        }
    }

    fn fail(&mut self, e: MediaError, immediate: bool) {
        // Not a broken capture: it works again once the prompt is answered.
        if screen_blocked() {
            debug!(error = %e, "Windows shows a protected screen");
            self.failures = 0;
            if self.demand {
                self.send(Err(MediaError::ScreenBlocked));
            }
            return;
        }
        self.failures += 1;
        let report = immediate
            || matches!(e, MediaError::PermissionDenied | MediaError::InvalidDisplay(_) | MediaError::Refused(_))
            || self.failures >= REPORT_AFTER_FAILURES;
        if report && self.demand {
            warn!(error = %e, "reporting capture error to consumer");
            self.failures = 0;
            self.send(Err(e));
        } else {
            debug!(error = %e, failures = self.failures, "capture attempt failed");
        }
    }

    fn send(&mut self, item: Result<VideoFrame, MediaError>) {
        self.demand = false;
        if let Err(tmpsc::error::TrySendError::Full(_)) = self.frame_tx.try_send(item) {
            // Unreachable by construction (one demand => one item).
            warn!("frame channel unexpectedly full; dropping item");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoder::CapturedFrame;

    /// Shared, scriptable "screen": tests mutate it, the fake source reads it.
    #[derive(Clone)]
    struct Screen(Arc<Mutex<ScreenState>>);

    struct ScreenState {
        frames: Vec<(u32, u32, Vec<u8>)>, // per display
        version: u64,
        push: bool,
        grabs: usize,
        fail: bool,
        wakers: Vec<Waker>,
    }

    impl Screen {
        fn new(push: bool) -> Self {
            let mk = |w: u32, h: u32, v: u8| (w, h, vec![v; (w * h * 4) as usize]);
            Screen(Arc::new(Mutex::new(ScreenState {
                frames: vec![mk(256, 128, 10), mk(128, 128, 200)],
                version: 1,
                push,
                grabs: 0,
                fail: false,
                wakers: Vec::new(),
            })))
        }
        /// Change a 16x16 block of display `d` at (x, y).
        fn paint(&self, d: usize, x: u32, y: u32, v: u8) {
            self.paint_many(d, &[(x, y, v)]);
        }
        /// Change several 16x16 blocks of display `d` as one screen update (one
        /// version bump, one wake-up), so the capture thread sees all or none.
        fn paint_many(&self, d: usize, blocks: &[(u32, u32, u8)]) {
            let mut s = self.0.lock().unwrap();
            let (w, _, buf) = &mut s.frames[d];
            let w = *w;
            for &(x, y, v) in blocks {
                for yy in y..y + 16 {
                    for xx in x..x + 16 {
                        let i = ((yy * w + xx) * 4) as usize;
                        buf[i..i + 3].fill(v);
                    }
                }
            }
            s.version += 1;
            for w in &s.wakers {
                w();
            }
        }
    }

    struct FakeSource {
        screen: Screen,
        display: usize,
        seen: u64,
    }

    impl FrameSource for FakeSource {
        fn grab(&mut self) -> Result<Option<Grabbed>, MediaError> {
            let mut s = self.screen.0.lock().unwrap();
            s.grabs += 1;
            if s.fail {
                return Err(MediaError::Capture("display asleep".into()));
            }
            if s.push && s.version == self.seen {
                return Ok(None); // push: nothing new
            }
            self.seen = s.version;
            let (w, h, buf) = s.frames[self.display].clone();
            Ok(Some(Grabbed {
                frame: CapturedFrame { width: w, height: h, rgba: buf },
                captured_ms: now_ms(),
                capture_time: Duration::ZERO,
            }))
        }
        fn is_push(&self) -> bool {
            self.screen.0.lock().unwrap().push
        }
        fn cursor(&self) -> Option<(f32, f32)> {
            None
        }
    }

    struct FakeOpener(Screen);

    impl SourceOpener for FakeOpener {
        type Source = FakeSource;
        fn open(&mut self, display: u32, _p: &QualityPreset, _fps: u32, wake: Waker) -> Result<FakeSource, MediaError> {
            self.0.0.lock().unwrap().wakers.push(wake);
            Ok(FakeSource { screen: self.0.clone(), display: display as usize, seen: 0 })
        }
    }

    fn two_displays() -> Result<u32, MediaError> {
        Ok(2)
    }

    fn start(screen: &Screen) -> VideoStream {
        let s = screen.clone();
        let cfg = StreamConfig { display: 0, quality: Quality::Best, max_fps: 0 };
        start_with(cfg, move || FakeOpener(s), two_displays).unwrap()
    }

    async fn next(stream: &mut VideoStream) -> Option<VideoFrame> {
        tokio::time::timeout(Duration::from_millis(400), stream.next_frame()).await.ok().map(|r| r.unwrap())
    }

    fn covers(f: &VideoFrame, x: u32, y: u32) -> bool {
        f.rects.iter().any(|r| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h)
    }

    #[tokio::test]
    async fn pull_model_keyframe_then_deltas_only_on_change() {
        for push in [false, true] {
            let screen = Screen::new(push);
            let mut stream = start(&screen);
            let f0 = next(&mut stream).await.expect("first frame");
            assert!(f0.keyframe);
            assert_eq!((f0.width, f0.height, f0.display), (256, 128, 0));

            assert!(next(&mut stream).await.is_none(), "no change => no frame (push={push})");

            // Two changes in one screen update: one delta covers both. (They must
            // land together: the timed-out call above left its demand outstanding,
            // so the capture thread may grab the moment the first change appears,
            // as it did on GitHub's Windows runner. A later change then goes out
            // in the next frame, which the cancellation test covers.)
            screen.paint_many(0, &[(0, 0, 99), (200, 100, 42)]);
            let f1 = next(&mut stream).await.expect("delta");
            assert!(!f1.keyframe);
            assert!(covers(&f1, 5, 5) && covers(&f1, 205, 105), "push={push}: {:?}", f1.rects);
            assert_eq!(f1.seq, f0.seq + 1);
        }
    }

    #[tokio::test]
    async fn keyframe_request_on_static_screen() {
        for push in [false, true] {
            let screen = Screen::new(push);
            let mut stream = start(&screen);
            next(&mut stream).await.unwrap();
            stream.request_keyframe();
            let f = next(&mut stream).await.expect("keyframe without any change");
            assert!(f.keyframe, "push={push}");
        }
    }

    #[tokio::test]
    async fn select_display_and_quality_switch() {
        let screen = Screen::new(true);
        let mut stream = start(&screen);
        next(&mut stream).await.unwrap();
        assert!(matches!(stream.select_display(5), Err(MediaError::InvalidDisplay(5))));
        stream.select_display(1).unwrap();
        assert_eq!(stream.display(), 1);
        let f = next(&mut stream).await.expect("frame of display 1");
        assert!(f.keyframe);
        assert_eq!((f.display, f.width, f.height), (1, 128, 128));

        stream.set_quality(Quality::Speed);
        let f = next(&mut stream).await.expect("keyframe after quality change");
        assert!(f.keyframe);
        assert!(stream.last_stats().keyframe);
    }

    #[tokio::test]
    async fn frames_respect_the_interval() {
        let screen = Screen::new(false);
        let s = screen.clone();
        let cfg = StreamConfig { display: 0, quality: Quality::Best, max_fps: 10 };
        let mut stream = start_with(cfg, move || FakeOpener(s), two_displays).unwrap();
        next(&mut stream).await.unwrap();
        let t = Instant::now();
        for i in 0..3 {
            screen.paint(0, 16 * i, 0, i as u8 + 1);
            next(&mut stream).await.unwrap();
        }
        // 3 frames at <= 10 fps take at least ~300 ms (minus first-tick slack).
        assert!(t.elapsed() >= Duration::from_millis(190), "{:?}", t.elapsed());
    }

    #[tokio::test]
    async fn push_frames_go_out_as_soon_as_they_arrive() {
        let screen = Screen::new(true);
        let s = screen.clone();
        // 4 fps => 250 ms interval; a parked worker would otherwise sleep 500 ms.
        let cfg = StreamConfig { display: 0, quality: Quality::Best, max_fps: 4 };
        let mut stream = start_with(cfg, move || FakeOpener(s), two_displays).unwrap();
        next(&mut stream).await.unwrap();
        let pending = tokio::spawn(async move {
            let r = tokio::time::timeout(Duration::from_secs(2), stream.next_frame()).await;
            (r, Instant::now())
        });
        tokio::time::sleep(Duration::from_millis(300)).await; // interval elapsed, worker parked
        let painted = Instant::now();
        screen.paint(0, 64, 64, 9);
        let (r, got) = pending.await.unwrap();
        assert!(r.unwrap().is_ok());
        let latency = got.duration_since(painted);
        assert!(latency < Duration::from_millis(100), "push frame delayed {latency:?}");
    }

    #[tokio::test]
    async fn cancelled_next_frame_does_not_lose_the_frame() {
        let screen = Screen::new(false);
        let mut stream = start(&screen);
        next(&mut stream).await.unwrap();
        // Cancel a pending next_frame, then change the screen.
        assert!(tokio::time::timeout(Duration::from_millis(80), stream.next_frame()).await.is_err());
        screen.paint(0, 32, 32, 7);
        let f = next(&mut stream).await.expect("frame after cancellation");
        assert!(covers(&f, 40, 40));
    }

    #[tokio::test]
    async fn persistent_capture_errors_are_reported_not_fatal() {
        let screen = Screen::new(false);
        let mut stream = start(&screen);
        next(&mut stream).await.unwrap();
        screen.0.lock().unwrap().fail = true;
        let r = tokio::time::timeout(Duration::from_secs(2), stream.next_frame()).await.unwrap();
        assert!(matches!(r, Err(MediaError::Capture(_))), "{r:?}");
        screen.0.lock().unwrap().fail = false;
        screen.paint(0, 0, 0, 1);
        // After the source is reopened, a keyframe-or-delta arrives again.
        let r = tokio::time::timeout(Duration::from_secs(3), stream.next_frame()).await.unwrap();
        assert!(r.is_ok(), "{r:?}");
    }

    #[tokio::test]
    async fn invalid_start_display_and_closed_stream() {
        let screen = Screen::new(false);
        let s = screen.clone();
        let cfg = StreamConfig { display: 9, quality: Quality::Best, max_fps: 0 };
        assert!(matches!(start_with(cfg, move || FakeOpener(s), two_displays), Err(MediaError::InvalidDisplay(9))));

        let mut stream = start(&screen);
        next(&mut stream).await.unwrap();
        let grabs_before = screen.0.lock().unwrap().grabs;
        tokio::time::sleep(Duration::from_millis(150)).await;
        // Poll source idles while nobody asks for a frame.
        assert_eq!(screen.0.lock().unwrap().grabs, grabs_before);
        drop(stream);
    }
}
