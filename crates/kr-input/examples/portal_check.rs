//! Linux on Wayland: share the screen and control it through the desktop portal,
//! the way a host session does. `packaging/linux/portal-check.sh` runs it on a
//! headless KDE desktop; on a real one the desktop asks first:
//!
//! ```sh
//! cargo run -p kr-input --example portal_check -- <state-dir> <picture-dir>
//! ```

#[cfg(target_os = "linux")]
#[tokio::main]
async fn main() {
    use std::time::{Duration, Instant};

    use kr_input::Injector;
    use kr_media::{StreamConfig, VideoStream, portal, start_stream};
    use kr_proto::session::{InputEvent, MouseButton, Quality, VideoFrame};

    async fn frame(stream: &mut VideoStream, what: &str) -> VideoFrame {
        let from = Instant::now();
        loop {
            let left = Duration::from_secs(15).saturating_sub(from.elapsed());
            match tokio::time::timeout(left, stream.next_frame()).await {
                Ok(Ok(f)) => {
                    let ms = from.elapsed().as_millis();
                    println!("{what}: frame {}x{}, {} parts, after {ms} ms", f.width, f.height, f.rects.len());
                    return f;
                }
                Ok(Err(e)) => println!("{what}: {e}"),
                Err(_) => panic!("{what}: no picture in 15 s"),
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
    async fn send(injector: &Injector, events: Vec<InputEvent>) {
        for ev in events {
            injector.inject(0, ev);
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
    }
    let key = |code: &str, down| InputEvent::Key { code: code.into(), down };
    let click = |down| InputEvent::MouseButton { button: MouseButton::Left, down, x: 0.5, y: 0.5 };

    tracing_subscriber::fmt().with_env_filter("info,kr_media=debug,kr_input=debug").with_ansi(false).init();
    let mut args = std::env::args().skip(1);
    let (Some(state), Some(pictures)) = (args.next(), args.next()) else {
        panic!("usage: portal_check <state-dir> <picture-dir>");
    };
    portal::init(state.into(), std::env::var("KR_CHECK_APP_ID").ok());
    println!("portal: {}, allowed before: {}", portal::supported(), portal::remembered().is_some());

    let injector = Injector::spawn().unwrap();
    send(&injector, vec![key("KeyZ", true), key("KeyZ", false)]).await; // not shared yet: must go nowhere

    let start = || start_stream(StreamConfig { display: 0, quality: Quality::Balanced, max_fps: 0 }).unwrap();
    let mut stream = start();
    let first = frame(&mut stream, "first").await;
    for r in &first.rects {
        std::fs::write(format!("{pictures}/{}-{}.jpg", r.x, r.y), &r.data).unwrap();
    }
    println!("displays: {:?}", kr_media::list_displays().unwrap());
    println!("permissions now: {:?}", kr_media::os_permissions());
    if kr_media::os_permissions().accessibility == kr_media::PermissionState::Denied {
        send(&injector, vec![click(true), click(false), key("KeyA", true), key("KeyA", false)]).await;
        return println!("shared without control: nothing more to check");
    }

    let mv = |x, y| InputEvent::MouseMove { x, y };
    send(&injector, vec![mv(0.25, 0.25), mv(0.5, 0.5), click(true), click(false)]).await;
    send(&injector, vec![key("KeyA", true), key("KeyA", false)]).await;
    send(&injector, vec![key("ShiftLeft", true), key("KeyB", true), key("KeyB", false), key("ShiftLeft", false)]).await;
    send(&injector, vec![InputEvent::Wheel { dx: 0.0, dy: 100.0 }, InputEvent::Wheel { dx: 0.0, dy: -200.0 }]).await;
    send(&injector, vec![InputEvent::Text { text: "hi".into() }]).await;
    stream.request_keyframe(); // on X11 nothing on the screen may have changed
    frame(&mut stream, "after input").await;

    stream.set_quality(Quality::Best); // reopens the picture; must not ask again
    frame(&mut stream, "after a quality change").await;

    // The viewer leaves with a key still down: the desktop must get it released.
    send(&injector, vec![key("ControlLeft", true)]).await;
    drop(stream);
    tokio::time::sleep(Duration::from_millis(1200)).await;
    println!("still shared after the session: {}", portal::current().is_some());
    send(&injector, vec![key("KeyX", true), key("KeyX", false)]).await; // must go nowhere

    let mut again = start();
    frame(&mut again, "second session").await;
    drop(again);
    tokio::time::sleep(Duration::from_millis(800)).await;
    println!("done");
}

#[cfg(not(target_os = "linux"))]
fn main() {
    println!("Linux only");
}
