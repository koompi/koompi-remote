//! Linux on Wayland: the picture of one shared screen, from PipeWire.
//!
//! The desktop sends a frame when the screen changes. They arrive on a thread of
//! their own, which keeps the newest one as RGBA (latest wins) and wakes the
//! capture thread.

use std::io::Cursor;
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use pipewire as pw;
use pw::spa;
use pw::spa::param::ParamType;
use pw::spa::param::format::{FormatProperties, MediaSubtype, MediaType};
use pw::spa::param::video::{VideoFormat, VideoInfoRaw};
use pw::spa::pod::{self, Pod, serialize::PodSerializer};
use pw::spa::utils::{Direction, Fraction, Rectangle, SpaTypes};
use tracing::{debug, warn};

use crate::MediaError;
use crate::capture::{Grabbed, Waker, now_ms};
use crate::encoder::CapturedFrame;
use crate::portal::PortalSession;

/// Largest side accepted, in pixels.
const MAX_SIDE: u32 = 16_384;
/// A stream paused this long has lost its picture. Starting and a new screen
/// size pause it for a moment too.
const PAUSED_IS_LOST: Duration = Duration::from_secs(3);

struct Stop;

struct Shared {
    newest: Mutex<Option<Grabbed>>,
    alive: AtomicBool,
    paused_since: Mutex<Option<Instant>>,
}

impl Shared {
    fn new() -> Self {
        Self { newest: Mutex::new(None), alive: AtomicBool::new(true), paused_since: Mutex::new(None) }
    }

    /// The desktop can end the picture without an error: the stream only pauses,
    /// and the viewer would look at a frozen screen.
    fn is_lost(&self) -> bool {
        !self.alive.load(Ordering::Relaxed) || lock(&self.paused_since).is_some_and(|t| t.elapsed() > PAUSED_IS_LOST)
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Frames of one PipeWire node. Dropping it stops them.
pub(crate) struct PipewireStream {
    shared: Arc<Shared>,
    stop: pw::channel::Sender<Stop>,
    session: Arc<PortalSession>,
}

impl PipewireStream {
    /// Receive `node`'s frames, at most `fps` a second, over the portal's connection.
    pub(crate) fn open(session: Arc<PortalSession>, node: u32, fps: u32, wake: Waker) -> Result<Self, MediaError> {
        let remote = session.pipewire_fd()?;
        let shared = Arc::new(Shared::new());
        let (stop, stopped) = pw::channel::channel();
        let worker = shared.clone();
        std::thread::Builder::new().name("kr-pipewire".into()).spawn(move || {
            let wake: Arc<dyn Fn() + Send + Sync> = {
                let wake = Mutex::new(wake);
                Arc::new(move || lock(&wake)())
            };
            if let Err(e) = run(remote, node, fps, &worker, wake.clone(), stopped) {
                warn!(error = %e, "PipeWire stream failed");
            }
            worker.alive.store(false, Ordering::Relaxed);
            wake();
        })?;
        Ok(Self { shared, stop, session })
    }

    /// The newest frame not taken yet.
    pub(crate) fn take(&self) -> Result<Option<Grabbed>, MediaError> {
        if self.session.is_closed() {
            return Err(MediaError::Refused(crate::portal::STOPPED));
        }
        match lock(&self.shared.newest).take() {
            Some(g) => Ok(Some(g)),
            None if !self.shared.is_lost() => Ok(None),
            None => Err(MediaError::Capture("the screen's picture stopped coming".into())),
        }
    }
}

impl Drop for PipewireStream {
    fn drop(&mut self) {
        let _ = self.stop.send(Stop);
    }
}

fn run(
    remote: OwnedFd,
    node: u32,
    fps: u32,
    shared: &Arc<Shared>,
    wake: Arc<dyn Fn() + Send + Sync>,
    stopped: pw::channel::Receiver<Stop>,
) -> Result<(), pw::Error> {
    pw::init();
    let main_loop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&main_loop, None)?;
    let core = context.connect_fd_rc(remote, None)?;
    let stream = pw::stream::StreamRc::new(
        core.clone(),
        "KOOMPI Remote",
        pw::properties::properties! {
            *pw::keys::MEDIA_TYPE => "Video",
            *pw::keys::MEDIA_CATEGORY => "Capture",
            *pw::keys::MEDIA_ROLE => "Screen",
            // Never get another video source (a camera, say) in place of the screen.
            *pw::keys::NODE_DONT_RECONNECT => "true",
        },
    )?;

    let quit = main_loop.downgrade();
    let _stop = stopped.attach(main_loop.loop_(), move |Stop| {
        if let Some(l) = quit.upgrade() {
            l.quit();
        }
    });
    let lost = main_loop.downgrade();
    let (states, slot) = (shared.clone(), shared.clone());
    let _listener = stream
        .add_local_listener_with_user_data(VideoInfoRaw::default())
        .state_changed(move |_, _, old, new| {
            debug!(?old, ?new, "PipeWire stream state");
            *lock(&states.paused_since) = matches!(new, pw::stream::StreamState::Paused).then(Instant::now);
            if matches!(new, pw::stream::StreamState::Error(_) | pw::stream::StreamState::Unconnected)
                && !matches!(old, pw::stream::StreamState::Unconnected)
                && let Some(l) = lost.upgrade()
            {
                l.quit();
            }
        })
        .param_changed(|_, format, id, param| {
            let Some(param) = param else { return };
            if id != ParamType::Format.as_raw() {
                return;
            }
            match format.parse(param) {
                Ok(_) => debug!(format = ?format.format(), size = ?format.size(), "PipeWire format"),
                Err(e) => warn!(error = ?e, "cannot read the PipeWire format"),
            }
        })
        .process(move |stream, format| {
            // Only the newest matters: give the older ones straight back.
            let mut newest = None;
            while let Some(b) = stream.dequeue_buffer() {
                newest = Some(b);
            }
            let Some(mut buffer) = newest else { return };
            let size = format.size();
            let Some(data) = buffer.datas_mut().first_mut() else { return };
            let chunk = data.chunk();
            if chunk.flags().contains(spa::buffer::ChunkFlags::CORRUPTED) || chunk.size() == 0 {
                return; // only the pointer moved, or nothing usable
            }
            let (offset, stride) = (chunk.offset() as usize, chunk.stride());
            let Some(bytes) = data.data() else { return };
            let Some(rgba) = to_rgba(bytes, offset, stride, size.width, size.height, format.format()) else {
                debug!(format = ?format.format(), ?size, stride, "unusable PipeWire frame");
                return;
            };
            let frame = CapturedFrame { width: size.width, height: size.height, rgba };
            let grabbed = Grabbed { frame, captured_ms: now_ms(), capture_time: Duration::ZERO };
            *lock(&slot.newest) = Some(grabbed);
            wake();
        })
        .register()?;

    let format = wanted_format(fps);
    let mut params = [Pod::from_bytes(&format).ok_or(pw::Error::CreationFailed)?];
    stream.connect(
        Direction::Input,
        Some(node),
        pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS,
        &mut params,
    )?;
    main_loop.run();
    let _ = stream.disconnect();
    Ok(())
}

/// Plain 32-bit pixels in ordinary memory (no DMA-BUF modifiers are offered).
fn wanted_format(fps: u32) -> Vec<u8> {
    let fps = fps.max(1);
    let object = pod::object!(
        SpaTypes::ObjectParamFormat,
        ParamType::EnumFormat,
        pod::property!(FormatProperties::MediaType, Id, MediaType::Video),
        pod::property!(FormatProperties::MediaSubtype, Id, MediaSubtype::Raw),
        pod::property!(
            FormatProperties::VideoFormat,
            Choice,
            Enum,
            Id,
            VideoFormat::BGRx,
            VideoFormat::BGRx,
            VideoFormat::BGRA,
            VideoFormat::RGBx,
            VideoFormat::RGBA,
            VideoFormat::xRGB,
            VideoFormat::xBGR,
        ),
        pod::property!(
            FormatProperties::VideoSize,
            Choice,
            Range,
            Rectangle,
            Rectangle { width: 1920, height: 1080 },
            Rectangle { width: 1, height: 1 },
            Rectangle { width: MAX_SIDE, height: MAX_SIDE }
        ),
        // 0/1: a frame when something changed, not at a steady rate.
        pod::property!(
            FormatProperties::VideoFramerate,
            Choice,
            Range,
            Fraction,
            Fraction { num: 0, denom: 1 },
            Fraction { num: 0, denom: 1 },
            Fraction { num: 240, denom: 1 }
        ),
        pod::property!(
            FormatProperties::VideoMaxFramerate,
            Choice,
            Range,
            Fraction,
            Fraction { num: fps, denom: 1 },
            Fraction { num: 1, denom: 1 },
            Fraction { num: fps, denom: 1 }
        ),
    );
    PodSerializer::serialize(Cursor::new(Vec::new()), &pod::Value::Object(object))
        .expect("writing a pod to memory cannot fail")
        .0
        .into_inner()
}

/// `width` x `height` pixels of `format` as tightly packed RGBA. Rows start
/// `stride` bytes apart (0: no padding). `None` if the buffer is too small or
/// the format isn't one we asked for.
fn to_rgba(
    bytes: &[u8],
    offset: usize,
    stride: i32,
    width: u32,
    height: u32,
    format: VideoFormat,
) -> Option<Vec<u8>> {
    // Where red, green and blue sit in each pixel.
    let [r, g, b] = match format {
        VideoFormat::RGBx | VideoFormat::RGBA => [0, 1, 2],
        VideoFormat::BGRx | VideoFormat::BGRA => [2, 1, 0],
        VideoFormat::xRGB => [1, 2, 3],
        VideoFormat::xBGR => [3, 2, 1],
        _ => return None,
    };
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return None;
    }
    let (row, height) = (width as usize * 4, height as usize);
    let stride = if stride == 0 { row } else { usize::try_from(stride).ok()? };
    if stride < row {
        return None;
    }
    // The last row may come without its padding.
    let pixels = bytes.get(offset..)?;
    if pixels.len() < stride * (height - 1) + row {
        return None;
    }
    let mut out = vec![0xFF; row * height];
    for (src, dst) in pixels.chunks(stride).zip(out.chunks_exact_mut(row)) {
        for (s, d) in src[..row].as_chunks::<4>().0.iter().zip(dst.as_chunks_mut::<4>().0) {
            *d = [s[r], s[g], s[b], 0xFF];
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_come_out_as_rgba() {
        let want = Some(vec![1, 2, 3, 255]);
        assert_eq!(to_rgba(&[1, 2, 3, 0], 0, 4, 1, 1, VideoFormat::RGBx), want);
        assert_eq!(to_rgba(&[3, 2, 1, 9], 0, 4, 1, 1, VideoFormat::BGRA), want);
        assert_eq!(to_rgba(&[0, 1, 2, 3], 0, 4, 1, 1, VideoFormat::xRGB), want);
        assert_eq!(to_rgba(&[0, 3, 2, 1], 0, 4, 1, 1, VideoFormat::xBGR), want);
        assert_eq!(to_rgba(&[0; 16], 0, 4, 1, 1, VideoFormat::I420), None);
    }

    #[test]
    fn row_padding_and_offset_are_skipped() {
        // 1 x 2 pixels, 8 bytes a row, after a 4-byte offset; no padding on the last row.
        let bytes = [9, 9, 9, 9, 1, 2, 3, 0, 7, 7, 7, 7, 4, 5, 6, 0];
        assert_eq!(to_rgba(&bytes, 4, 8, 1, 2, VideoFormat::RGBx), Some(vec![1, 2, 3, 255, 4, 5, 6, 255]));
    }

    #[test]
    fn a_long_pause_is_a_lost_picture() {
        let shared = Shared::new();
        assert!(!shared.is_lost());
        *lock(&shared.paused_since) = Some(Instant::now());
        assert!(!shared.is_lost(), "starting");
        *lock(&shared.paused_since) = Instant::now().checked_sub(PAUSED_IS_LOST * 2);
        assert!(shared.is_lost());
        *lock(&shared.paused_since) = None;
        shared.alive.store(false, Ordering::Relaxed);
        assert!(shared.is_lost(), "ended");
    }

    #[test]
    fn short_or_absurd_buffers_are_refused() {
        assert_eq!(to_rgba(&[0; 7], 0, 4, 1, 2, VideoFormat::RGBx), None);
        assert_eq!(to_rgba(&[0; 8], 0, 2, 1, 2, VideoFormat::RGBx), None);
        assert_eq!(to_rgba(&[0; 8], 0, -4, 1, 2, VideoFormat::RGBx), None);
        assert_eq!(to_rgba(&[0; 8], 99, 4, 1, 1, VideoFormat::RGBx), None);
        assert_eq!(to_rgba(&[0; 8], 0, 0, MAX_SIDE + 1, 1, VideoFormat::RGBx), None);
    }
}
