//! A pretend computer to try the mobile app on: a server and a host whose
//! screen is drawn here, so no real screen, mouse or keyboard is involved.
//!
//!   cargo run -p kr-mobile --example demo_host -- [--password X] [--view-only] [--size 2560x1440]
//!
//! In the app, set the server to this machine's address and port 47810. From
//! an Android emulator that is 10.0.2.2:47810. Taps leave a mark on the
//! screen, and every input event is printed. Chat is answered; the message
//! "file" sends one.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::future::BoxFuture;
use kr_server::{RateLimit, Server, ServerConfig};
use kr_session::*;
use tokio::sync::broadcast;

const PORT: u16 = 47810;

#[derive(Default)]
struct Desk {
    pointer: (f32, f32),
    marks: Vec<(f32, f32, [u8; 3])>,
    scroll: f32,
    typed: usize,
    changed: bool,
}

struct Screen {
    size: (usize, usize),
    desk: Arc<Mutex<Desk>>,
}

impl ScreenBackend for Screen {
    fn displays(&self) -> Result<Vec<DisplayInfo>> {
        let display = |index| DisplayInfo {
            index,
            name: format!("Display {}", index + 1),
            width: self.size.0 as u32,
            height: self.size.1 as u32,
            scale_milli: 1000,
            primary: index == 0,
        };
        Ok(vec![display(0), display(1)])
    }
    fn start(&self, display: u32, _: Quality) -> Result<Box<dyn FrameStream>> {
        Ok(Box::new(Stream { size: self.size, desk: self.desk.clone(), display: Mutex::new(display), seq: 0 }))
    }
}

struct Stream {
    size: (usize, usize),
    desk: Arc<Mutex<Desk>>,
    display: Mutex<u32>,
    seq: u64,
}

impl FrameStream for Stream {
    fn next_frame(&mut self) -> BoxFuture<'_, Result<Option<VideoFrame>>> {
        Box::pin(async move {
            // Still pictures arrive now and then; a change arrives at once.
            for _ in 0..15 {
                tokio::time::sleep(Duration::from_millis(33)).await;
                if self.seq == 0 || std::mem::take(&mut self.desk.lock().unwrap().changed) {
                    break;
                }
            }
            self.seq += 1;
            let display = *self.display.lock().unwrap();
            let (width, height) = self.size;
            let (pixels, pointer) = {
                let desk = self.desk.lock().unwrap();
                (draw(&desk, display, width, height), desk.pointer)
            };
            let mut data = Vec::new();
            jpeg_encoder::Encoder::new(&mut data, 85)
                .encode(&pixels, width as u16, height as u16, jpeg_encoder::ColorType::Rgb)
                .unwrap();
            Ok(Some(VideoFrame {
                seq: self.seq,
                display,
                width: width as u32,
                height: height as u32,
                codec: VideoCodec::Jpeg,
                keyframe: true,
                captured_ms: 0,
                rects: vec![FrameRect { x: 0, y: 0, w: width as u32, h: height as u32, data }],
                cursor: Some(((pointer.0 * width as f32) as u32, (pointer.1 * height as f32) as u32)),
                cursor_in_frame: false,
            }))
        })
    }
    fn request_keyframe(&self) {
        self.desk.lock().unwrap().changed = true;
    }
    fn set_quality(&self, quality: Quality) {
        println!("quality: {quality:?}");
    }
    fn select_display(&self, index: u32) -> Result<()> {
        println!("display: {index}");
        *self.display.lock().unwrap() = index;
        self.desk.lock().unwrap().changed = true;
        Ok(())
    }
}

/// A desktop: menu bar, two windows with lines of text, a dock, the marks.
fn draw(desk: &Desk, display: u32, width: usize, height: usize) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(width * height * 3);
    let base = if display == 0 { [38.0, 84.0, 124.0] } else { [92.0, 58.0, 120.0] };
    for y in 0..height {
        let light = 1.0 - 0.45 * y as f32 / height as f32;
        let rgb = base.map(|c: f32| (c * light) as u8);
        pixels.extend(rgb.iter().copied().cycle().take(width * 3));
    }
    let mut fill = |x: f32, y: f32, w: f32, h: f32, rgb: [u8; 3]| {
        let (left, top) = (x.max(0.0) as usize, y.max(0.0) as usize);
        for row in top..((y + h).max(0.0) as usize).min(height) {
            for column in left..((x + w).max(0.0) as usize).min(width) {
                pixels[(row * width + column) * 3..][..3].copy_from_slice(&rgb);
            }
        }
    };
    let (w, h) = (width as f32, height as f32);
    let unit = h / 100.0;
    fill(0.0, 0.0, w, 3.0 * unit, [24, 24, 28]);
    for (x, y, wide, tall) in [(0.06, 0.10, 0.50, 0.62), (0.46, 0.26, 0.48, 0.58)] {
        let (x, y, wide, tall) = (x * w, y * h, wide * w, tall * h);
        fill(x, y, wide, tall, [250, 250, 250]);
        fill(x, y, wide, 4.0 * unit, [222, 222, 226]);
        for (i, rgb) in [[255, 95, 87], [254, 188, 46], [40, 200, 64]].into_iter().enumerate() {
            fill(x + (1.5 + 3.0 * i as f32) * unit, y + 1.2 * unit, 1.6 * unit, 1.6 * unit, rgb);
        }
        let first = (desk.scroll / (3.0 * unit)) as i64;
        for line in 0..((tall / unit - 8.0) / 3.0) as i64 {
            let long = 0.35 + ((line + first).rem_euclid(7)) as f32 * 0.08;
            fill(x + 3.0 * unit, y + (6.0 + 3.0 * line as f32) * unit, wide * long, 1.1 * unit, [150, 152, 160]);
        }
    }
    fill(0.3 * w, 93.0 * unit, 0.4 * w, 6.0 * unit, [235, 235, 240]);
    for key in 0..desk.typed.min(40) {
        fill(0.31 * w + key as f32 * 2.2 * unit, 95.0 * unit, 1.6 * unit, 2.0 * unit, [209, 69, 14]);
    }
    for (x, y, rgb) in &desk.marks {
        fill(x * w - unit, y * h - 0.15 * unit, 2.0 * unit, 0.3 * unit, *rgb);
        fill(x * w - 0.15 * unit, y * h - unit, 0.3 * unit, 2.0 * unit, *rgb);
    }
    pixels
}

struct Input(Arc<Mutex<Desk>>);

impl InputBackend for Input {
    fn inject(&self, _: u32, event: InputEvent) {
        println!("input: {event:?}");
        let mut desk = self.0.lock().unwrap();
        desk.changed = true;
        match event {
            InputEvent::MouseMove { x, y } => desk.pointer = (x, y),
            InputEvent::MouseButton { button, down: true, x, y } => {
                let rgb = if button == MouseButton::Left { [220, 20, 20] } else { [20, 120, 20] };
                desk.pointer = (x, y);
                desk.marks.push((x, y, rgb));
            }
            InputEvent::Wheel { dy, .. } => desk.scroll += dy,
            InputEvent::Text { text } => desk.typed += text.chars().count(),
            InputEvent::Key { code, down: true } if code == "Backspace" => desk.typed = desk.typed.saturating_sub(1),
            _ => {}
        }
    }
    fn release_all(&self) {
        println!("input: everything released");
    }
}

struct Clipboard(broadcast::Sender<ClipboardData>);

impl ClipboardBackend for Clipboard {
    fn subscribe(&self) -> broadcast::Receiver<ClipboardData> {
        self.0.subscribe()
    }
    fn set(&self, data: ClipboardData) -> Result<()> {
        println!("clipboard: {data:?}");
        Ok(())
    }
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let (w, h) = value("--size")
        .and_then(|s| s.split_once('x').map(|(w, h)| (w.to_owned(), h.to_owned())))
        .unwrap_or(("1920".into(), "1080".into()));
    let size = (w.parse().expect("--size WxH"), h.parse().expect("--size WxH"));

    let server = Server::bind(ServerConfig {
        rendezvous_addr: ([0, 0, 0, 0], PORT).into(),
        relay_addr: ([0, 0, 0, 0], PORT + 1).into(),
        conn_rate: RateLimit::UNLIMITED,
        connect_rate: RateLimit::UNLIMITED,
        ..ServerConfig::default()
    })
    .await
    .expect("port 47810 is taken");
    tokio::spawn(server.run());

    let dir = std::env::temp_dir().join("koompi-remote-demo-host");
    std::fs::create_dir_all(&dir).unwrap();
    let mut permissions = Permissions::FULL;
    permissions.control_input = !args.iter().any(|a| a == "--view-only");
    let desk = Arc::new(Mutex::new(Desk::default()));
    let clipboard = broadcast::channel(8).0;
    let (service, mut events) = Service::start(
        ServiceConfig {
            server: format!("127.0.0.1:{PORT}"),
            identity: Arc::new(Identity::load_or_create(&dir.join("host.key")).unwrap()),
            local: PeerInfo { display_name: "Office PC".into(), os: "Windows 11".into(), app_version: "demo".into() },
            host: HostPolicy {
                password_hash: value("--password").map(|p| hash_password(&p).unwrap()),
                default_permissions: permissions,
                ..HostPolicy::default()
            },
            downloads: dir.join("downloads"),
        },
        Backends {
            screen: Arc::new(Screen { size, desk: desk.clone() }),
            input: Arc::new(Input(desk)),
            clipboard: Arc::new(Clipboard(clipboard.clone())),
        },
    );
    println!("files arrive in {}", dir.join("downloads").display());
    while let Some(event) = events.recv().await {
        match event {
            ServiceEvent::NetStatus(NetStatus::Online(id)) => println!("ready: {id}"),
            ServiceEvent::IncomingRequest { request_id, peer, .. } => {
                println!("request from {} ({}): accepting in 2 s", peer.display_name, peer.os);
                tokio::time::sleep(Duration::from_secs(2)).await;
                let _ = service.respond_incoming(&request_id, true, Some(permissions));
            }
            ServiceEvent::Chat { session_id, from_me: false, text, .. } => {
                println!("chat: {text}");
                match text.as_str() {
                    "file" => {
                        let path = dir.join("report.txt");
                        std::fs::write(&path, "A file from the demo host.\n".repeat(4000)).unwrap();
                        let _ = service.send_files(&session_id, vec![path]);
                    }
                    "copy" => drop(clipboard.send(ClipboardData::Text("Copied on the computer".into()))),
                    _ => drop(service.send_chat(&session_id, format!("You wrote: {text}"))),
                }
            }
            ServiceEvent::SessionUpdated(s) => println!("session: {:?}", s.state),
            _ => {}
        }
    }
}
