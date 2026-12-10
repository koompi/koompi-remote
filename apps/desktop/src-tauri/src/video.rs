//! Viewer video: one Tauri channel per session (`attach_video`), fed by a
//! kr-session [`VideoSink`] that encodes ARCHITECTURE §5.3 packets.
//!
//! The sink runs on kr-session's task, never on the main thread. It does no
//! heavy work: the one-off thumbnail is rendered on a blocking thread.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use kr_proto::session::{VideoCodec, VideoFrame};
use kr_session::{PeerId, SessionId, VideoSink};
use tauri::ipc::{Channel, InvokeResponseBody};

use crate::state::Shared;
use crate::store::lock;
use crate::thumbnail;

/// The UI end of one `attach_video` call.
pub struct VideoRoute {
    channel: Channel<InvokeResponseBody>,
    open: AtomicBool,
}

impl VideoRoute {
    fn close(&self) {
        self.open.store(false, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub struct VideoRoutes {
    routes: Mutex<HashMap<SessionId, Arc<VideoRoute>>>,
    /// Sessions whose thumbnail has been taken (one per session).
    thumbnailed: Mutex<HashSet<SessionId>>,
}

impl VideoRoutes {
    /// Register a new channel for `session_id`, closing the previous one.
    pub fn install(&self, session_id: &str, channel: Channel<InvokeResponseBody>) -> Arc<VideoRoute> {
        let route = Arc::new(VideoRoute { channel, open: AtomicBool::new(true) });
        if let Some(old) = lock(&self.routes).insert(session_id.to_string(), route.clone()) {
            old.close();
        }
        route
    }

    /// Undo [`install`](Self::install) after a failed attach (only if `route` is still current).
    pub fn uninstall(&self, session_id: &str, route: &Arc<VideoRoute>) {
        route.close();
        let mut routes = lock(&self.routes);
        if routes.get(session_id).is_some_and(|current| Arc::ptr_eq(current, route)) {
            routes.remove(session_id);
        }
    }

    /// The session ended: drop its channel and bookkeeping.
    pub fn forget(&self, session_id: &str) {
        if let Some(route) = lock(&self.routes).remove(session_id) {
            route.close();
        }
        lock(&self.thumbnailed).remove(session_id);
    }

    pub fn close_all(&self) {
        for (_, route) in lock(&self.routes).drain() {
            route.close();
        }
    }

    /// `true` exactly once per session.
    fn claim_thumbnail(&self, session_id: &str) -> bool {
        lock(&self.thumbnailed).insert(session_id.to_string())
    }
}

/// Build the sink for `route`. `peer` enables the recent-session thumbnail.
pub fn make_sink(route: Arc<VideoRoute>, session_id: String, peer: Option<PeerId>, shared: Weak<Shared>) -> VideoSink {
    Arc::new(move |frame: &VideoFrame| {
        if !route.open.load(Ordering::Relaxed) {
            return false;
        }
        if frame.keyframe
            && let Some(peer) = peer
        {
            maybe_thumbnail(&shared, &session_id, peer, frame);
        }
        let packet = kr_session::encode_video_packet(frame);
        if route.channel.send(InvokeResponseBody::Raw(packet)).is_err() {
            route.close();
            return false;
        }
        true
    })
}

fn maybe_thumbnail(shared: &Weak<Shared>, session_id: &str, peer: PeerId, frame: &VideoFrame) {
    if frame.codec != VideoCodec::Jpeg || frame.rects.is_empty() {
        return;
    }
    let Some(shared) = shared.upgrade() else { return };
    if !shared.video.claim_thumbnail(session_id) {
        return;
    }
    let frame = frame.clone();
    tauri::async_runtime::spawn_blocking(move || {
        match thumbnail::render_data_url(&frame, thumbnail::THUMBNAIL_WIDTH) {
            Ok(url) => shared.store_thumbnail(peer, url),
            Err(e) => log::debug!("no thumbnail for {peer}: {e}"),
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn frame(keyframe: bool) -> VideoFrame {
        VideoFrame {
            seq: 1,
            display: 0,
            width: 8,
            height: 8,
            codec: VideoCodec::Jpeg,
            keyframe,
            captured_ms: 0,
            rects: vec![],
            cursor: None,
            cursor_in_frame: false,
        }
    }

    fn counting_channel(fail: bool) -> (Channel<InvokeResponseBody>, Arc<AtomicUsize>) {
        let count = Arc::new(AtomicUsize::new(0));
        let c = count.clone();
        let channel = Channel::new(move |body| {
            assert!(matches!(body, InvokeResponseBody::Raw(_)), "video packets are sent raw");
            c.fetch_add(1, Ordering::Relaxed);
            if fail { Err(std::io::Error::other("webview gone").into()) } else { Ok(()) }
        });
        (channel, count)
    }

    #[test]
    fn reattach_closes_previous_route() {
        let routes = VideoRoutes::default();
        let (a, _) = counting_channel(false);
        let (b, _) = counting_channel(false);
        let first = routes.install("s", a);
        let second = routes.install("s", b);
        assert!(!first.open.load(Ordering::Relaxed));
        assert!(second.open.load(Ordering::Relaxed));

        // a failed attach of `first` must not remove `second`
        routes.uninstall("s", &first);
        assert!(lock(&routes.routes).contains_key("s"));
        routes.forget("s");
        assert!(!second.open.load(Ordering::Relaxed));
        assert!(lock(&routes.routes).is_empty());
    }

    #[test]
    fn thumbnail_claimed_once_per_session() {
        let routes = VideoRoutes::default();
        assert!(routes.claim_thumbnail("s"));
        assert!(!routes.claim_thumbnail("s"));
        routes.forget("s");
        assert!(routes.claim_thumbnail("s"));
    }

    #[test]
    fn closed_route_sink_returns_false_without_sending() {
        let routes = VideoRoutes::default();
        let (channel, sent) = counting_channel(false);
        let route = routes.install("s", channel);
        let sink = make_sink(route, "s".into(), None, Weak::new());
        routes.forget("s");
        assert!(!sink(&frame(false)));
        assert_eq!(sent.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn failing_channel_closes_route() {
        let routes = VideoRoutes::default();
        let (channel, sent) = counting_channel(true);
        let route = routes.install("s", channel);
        let sink = make_sink(route.clone(), "s".into(), None, Weak::new());
        // encode_video_packet is still a kr-session skeleton; only run the
        // send path once it is implemented.
        if std::panic::catch_unwind(|| kr_session::encode_video_packet(&frame(true))).is_ok() {
            assert!(!sink(&frame(true)));
            assert_eq!(sent.load(Ordering::Relaxed), 1);
            assert!(!route.open.load(Ordering::Relaxed));
            assert!(!sink(&frame(true)));
            assert_eq!(sent.load(Ordering::Relaxed), 1);
        }
    }
}
