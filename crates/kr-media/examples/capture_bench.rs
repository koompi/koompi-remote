//! Real screen-capture benchmark: captures N frames of display 0 and prints
//! per-stage timings (capture / diff / resize / encode) and bytes. Nothing is
//! written to disk and no permission prompt is triggered (it exits if Screen
//! Recording is not already granted).
//!
//! ```sh
//! CARGO_TARGET_DIR=target/media cargo run --release -p kr-media --example capture_bench -- [frames] [speed|balanced|best]
//! ```

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kr_media::{
    CapturedFrame, FrameEncoder, FrameMeta, MediaError, PermissionState, StreamConfig, capture_once,
    display_layout, list_displays, os_permissions, start_stream,
};
use kr_proto::session::Quality;

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let mut args = std::env::args().skip(1);
    let frames: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(30).max(1);
    let quality = match args.next().as_deref() {
        Some("speed") => Quality::Speed,
        Some("best") => Quality::Best,
        _ => Quality::Balanced,
    };

    let perms = os_permissions();
    println!("permissions: {perms:?}");
    match list_displays() {
        Ok(d) => d.iter().for_each(|d| println!("display: {d:?}")),
        Err(e) => println!("list_displays failed: {e}"),
    }
    if let Ok(l) = display_layout() {
        l.iter().for_each(|l| println!("layout:  {l:?}"));
    }
    if perms.screen_recording == PermissionState::Denied {
        println!("\nScreen Recording is not granted to this terminal; not capturing (no prompt is triggered).");
        println!("Grant it in System Settings › Privacy & Security › Screen & System Audio Recording and rerun.");
        return;
    }

    // ---- A: synchronous one-shot capture (CGWindowList / GDI / X11 GetImage) ----
    println!("\n== A: capture_once x{frames} + FrameEncoder({quality:?}) ==");
    let mut enc = FrameEncoder::new(quality);
    let (mut cap, mut diff, mut rsz, mut encd, mut tot) = (vec![], vec![], vec![], vec![], vec![]);
    let mut bytes = 0usize;
    let mut sent = 0usize;
    for i in 0..frames {
        let t = Instant::now();
        let frame: CapturedFrame = match capture_once(0) {
            Ok(f) => f,
            Err(e) => {
                println!("capture_once failed: {e}");
                break;
            }
        };
        let c = t.elapsed();
        let (w, h) = (frame.width, frame.height);
        let t2 = Instant::now();
        match enc.encode(frame, FrameMeta { display: 0, captured_ms: now_ms(), cursor: None, cursor_in_frame: false }) {
            Ok(Some(vf)) => {
                let s = enc.last_stats();
                let b: usize = vf.rects.iter().map(|r| r.data.len()).sum();
                println!(
                    "#{i:<3} {w}x{h} -> {}x{} key={} capture {:6.2} | diff {:5.2} resize {:5.2} encode {:6.2} | {:>8} B {:>2} rects",
                    vf.width, vf.height, vf.keyframe, ms(c), ms(s.diff), ms(s.resize), ms(s.encode), b, vf.rects.len()
                );
                diff.push(ms(s.diff));
                rsz.push(ms(s.resize));
                encd.push(ms(s.encode));
                bytes += b;
                sent += 1;
            }
            Ok(None) => println!("#{i:<3} {w}x{h} capture {:6.2} | unchanged (encode path {:5.2} ms)", ms(c), ms(t2.elapsed())),
            Err(e) => println!("#{i:<3} encode error: {e}"),
        }
        cap.push(ms(c));
        tot.push(ms(t.elapsed()));
    }
    println!(
        "A medians: capture {:.2} ms, diff {:.2}, resize {:.2}, encode {:.2}, total/frame {:.2} ms; {sent} frames sent, {bytes} B",
        median(cap),
        median(diff),
        median(rsz),
        median(encd),
        median(tot)
    );

    // ---- B: the real VideoStream (ScreenCaptureKit on macOS) ----
    println!("\n== B: start_stream({quality:?}) x{frames} (move a window / scroll to generate changes) ==");
    let mut stream = match start_stream(StreamConfig { display: 0, quality, max_fps: 0 }) {
        Ok(s) => s,
        Err(e) => {
            println!("start_stream failed: {e}");
            return;
        }
    };
    let started = Instant::now();
    let (mut age, mut diff, mut rsz, mut encd) = (vec![], vec![], vec![], vec![]);
    let mut bytes = 0usize;
    let mut got = 0usize;
    let mut timeouts = 0usize;
    while got < frames && timeouts < 5 {
        match tokio::time::timeout(Duration::from_secs(2), stream.next_frame()).await {
            Ok(Ok(vf)) => {
                let s = stream.last_stats();
                let b: usize = vf.rects.iter().map(|r| r.data.len()).sum();
                let a = now_ms().saturating_sub(vf.captured_ms) as f64;
                println!(
                    "#{got:<3} t={:6.0}ms {}x{} key={:<5} age {:5.1} | capture {:5.2} diff {:5.2} resize {:5.2} encode {:6.2} | {:>8} B {:>2} rects cursor={:?}",
                    ms(started.elapsed()), vf.width, vf.height, vf.keyframe, a, ms(s.capture), ms(s.diff), ms(s.resize), ms(s.encode), b, vf.rects.len(), vf.cursor
                );
                age.push(a);
                diff.push(ms(s.diff));
                rsz.push(ms(s.resize));
                encd.push(ms(s.encode));
                bytes += b;
                got += 1;
            }
            Ok(Err(MediaError::StreamClosed)) => {
                println!("stream closed");
                break;
            }
            Ok(Err(e)) => println!("next_frame error: {e}"),
            Err(_) => {
                timeouts += 1;
                println!("(no change for 2 s — requesting a keyframe)");
                stream.request_keyframe();
            }
        }
    }
    let secs = started.elapsed().as_secs_f64();
    println!(
        "B medians: frame age {:.1} ms, diff {:.2}, resize {:.2}, encode {:.2}; {got} frames in {secs:.1} s ({:.1} fps), {bytes} B ({:.0} kbit/s)",
        median(age),
        median(diff),
        median(rsz),
        median(encd),
        got as f64 / secs,
        bytes as f64 * 8.0 / 1000.0 / secs
    );
}
