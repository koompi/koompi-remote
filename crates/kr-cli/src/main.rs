//! `kr-cli` — headless KOOMPI Remote host / viewer (ARCHITECTURE §4.6).
//!
//! ```text
//! kr-cli [--server HOST[:PORT] | --server wss://HOST[:PORT][/BASE]] [--profile NAME] id
//! kr-cli ... host [--password P] [--accept-all] [--allow-input] [--clipboard] [--quality q]
//! kr-cli ... view <ID> [--password P] [--frames N] [--save-dir DIR] [--quality q]
//!                      [--send-test-input] [--clipboard]
//! ```
//!
//! Safe by default: a host never injects input unless `--allow-input` and
//! never touches the clipboard unless `--clipboard`; a viewer never sends
//! input unless `--send-test-input` (one mouse move to the screen centre) and
//! refuses incoming sessions. Neither side allows file transfer (a host never
//! grants it, a viewer never asks for it), so nothing is ever written to the
//! downloads folder (the current directory). The identity lives in
//! `default_data_dir(profile)/identity.key`, shared with the desktop app.
//! Logs go to stderr (`RUST_LOG`, default `warn,kr_session=info`); results to stdout.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use kr_session::{
    Backends, ConnectOptions, DEFAULT_REQUESTED, HostPolicy, Identity, NetStatus, NullClipboard, NullInput, NullScreen,
    PeerId, PeerInfo, Permissions, Quality, ReasonCode, Role, Service, ServiceConfig, ServiceEvent, SessionSnapshot,
    SessionState, SystemClipboard, SystemInput, SystemScreen, VideoFrame, VideoSink, default_data_dir, hash_password,
};
use tokio::sync::mpsc;

#[derive(Debug, Parser)]
#[command(name = "kr-cli", version, about = "KOOMPI Remote headless host / viewer")]
struct Cli {
    /// Rendezvous server: "host[:port]" (raw TCP) or "wss://host[:port][/base]" (WebSocket, TLS).
    #[arg(long, global = true, env = "KR_SERVER", default_value = "127.0.0.1:47800")]
    server: String,
    /// Profile name: separate identity and data dir (like the app's KR_PROFILE).
    #[arg(long, global = true, env = "KR_PROFILE")]
    profile: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Print this device's ID and key fingerprint.
    Id,
    /// Share this screen and wait for viewers.
    Host(HostArgs),
    /// Connect to a host, print state changes and stats.
    View(ViewArgs),
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum QualityArg {
    Speed,
    Balanced,
    Best,
}

impl From<QualityArg> for Quality {
    fn from(q: QualityArg) -> Self {
        match q {
            QualityArg::Speed => Quality::Speed,
            QualityArg::Balanced => Quality::Balanced,
            QualityArg::Best => Quality::Best,
        }
    }
}

#[derive(Debug, Args)]
struct HostArgs {
    /// Unattended-access password (at least 8 characters): viewers that know it
    /// connect without a prompt.
    #[arg(long)]
    password: Option<String>,
    /// Accept every incoming session without asking (otherwise: y/N on stdin).
    #[arg(long)]
    accept_all: bool,
    /// Let viewers control mouse and keyboard. Off: input is dropped.
    #[arg(long)]
    allow_input: bool,
    /// Sync clipboard text with viewers. Off: the clipboard is never touched.
    #[arg(long)]
    clipboard: bool,
    /// Initial stream quality.
    #[arg(long, value_enum, default_value_t = QualityArg::Balanced)]
    quality: QualityArg,
    /// Name shown to viewers.
    #[arg(long)]
    name: Option<String>,
}

#[derive(Debug, Args)]
struct ViewArgs {
    /// Host ID (spaces and dashes are fine).
    id: String,
    /// Password for unattended access.
    #[arg(long)]
    password: Option<String>,
    /// Disconnect and exit after this many frames.
    #[arg(long)]
    frames: Option<u64>,
    /// Save the JPEG rects of the first keyframe here as <seq>-<x>-<y>.jpg.
    #[arg(long)]
    save_dir: Option<PathBuf>,
    /// Ask the host for this quality once connected.
    #[arg(long, value_enum)]
    quality: Option<QualityArg>,
    /// Once connected (and if control is granted), move the remote mouse to
    /// the centre of the screen once. Never sends input without this flag.
    #[arg(long)]
    send_test_input: bool,
    /// Sync clipboard text with the host. Off: the clipboard is never touched.
    #[arg(long)]
    clipboard: bool,
    /// Name shown to the host.
    #[arg(long)]
    name: Option<String>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn,kr_session=info")),
        )
        .with_writer(std::io::stderr)
        .with_ansi(std::io::IsTerminal::is_terminal(&std::io::stderr()))
        .init();
    let cli = Cli::parse();
    let data_dir = default_data_dir(cli.profile.as_deref());
    let identity = Arc::new(load_identity(&data_dir)?);
    #[cfg(target_os = "linux")]
    kr_media::portal::init(data_dir.clone(), None);
    match cli.command {
        Command::Id => {
            println!("ID:          {}", identity.peer_id().display_grouped());
            println!("Fingerprint: {}", identity.fingerprint());
            println!("OS:          {}", kr_session::os_description());
            println!("Data dir:    {}", data_dir.display());
            Ok(())
        }
        Command::Host(args) => host(cli.server, identity, args).await,
        Command::View(args) => {
            let code = view(cli.server, identity, args).await?;
            std::process::exit(code);
        }
    }
}

fn load_identity(data_dir: &Path) -> anyhow::Result<Identity> {
    std::fs::create_dir_all(data_dir).with_context(|| format!("creating {}", data_dir.display()))?;
    let path = data_dir.join("identity.key");
    Identity::load_or_create(&path).with_context(|| format!("loading identity {}", path.display()))
}

fn local_info(name: Option<String>) -> PeerInfo {
    PeerInfo {
        display_name: name.unwrap_or_else(|| "kr-cli".into()),
        os: kr_session::os_description(),
        app_version: env!("CARGO_PKG_VERSION").into(),
    }
}

fn perms_text(p: &Permissions) -> String {
    let mut parts = Vec::new();
    if p.view {
        parts.push("view");
    }
    if p.control_input {
        parts.push("control");
    }
    if p.clipboard {
        parts.push("clipboard");
    }
    if p.file_transfer {
        parts.push("files");
    }
    if parts.is_empty() { "nothing".into() } else { parts.join("+") }
}

/// Shortest unattended-access password `host --password` accepts.
const MIN_PASSWORD_CHARS: usize = 8;

fn check_password(password: &str) -> anyhow::Result<()> {
    let n = password.chars().count();
    if n < MIN_PASSWORD_CHARS {
        bail!("--password must have at least {MIN_PASSWORD_CHARS} characters (got {n})");
    }
    Ok(())
}

/// `ServiceConfig::downloads`: the current directory (unused while file
/// transfer stays off, see the module docs).
fn downloads_dir() -> PathBuf {
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn short(id: &str) -> &str {
    &id[..id.len().min(6)]
}

/// Lines typed on stdin (a reader thread; ends at EOF).
fn stdin_lines() -> mpsc::UnboundedReceiver<String> {
    let (tx, rx) = mpsc::unbounded_channel();
    let spawned = std::thread::Builder::new().name("stdin".into()).spawn(move || {
        let mut line = String::new();
        while std::io::stdin().read_line(&mut line).is_ok_and(|n| n > 0) {
            if tx.send(line.trim().to_string()).is_err() {
                break;
            }
            line.clear();
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "cannot read stdin");
    }
    rx
}

async fn next_line(lines: &mut Option<mpsc::UnboundedReceiver<String>>) -> Option<String> {
    match lines {
        Some(rx) => match rx.recv().await {
            Some(l) => Some(l),
            None => {
                *lines = None;
                None
            }
        },
        None => std::future::pending().await,
    }
}

/// Ctrl-C or (Unix) SIGTERM.
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = term.recv() => {}
                }
            }
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

/// Prints state changes once per (session, state).
#[derive(Default)]
struct Transitions(HashMap<String, (SessionState, Option<String>)>);

impl Transitions {
    fn changed(&mut self, s: &SessionSnapshot) -> bool {
        let key = (s.state, s.reason.clone());
        self.0.insert(s.id.clone(), key.clone()) != Some(key)
    }
}

fn print_session(s: &SessionSnapshot) {
    let role = match s.role {
        Role::Viewer => "view",
        Role::Host => "host",
    };
    let peer = match &s.peer_name {
        Some(n) => format!("{} ({})", s.peer_id.display_grouped(), n),
        None => s.peer_id.display_grouped(),
    };
    let mut line = format!("[{} {role}] {peer}: {:?}", short(&s.id), s.state);
    if let Some(r) = &s.reason {
        line.push_str(&format!(" — {r}"));
    }
    if let Some(code) = s.reason_code {
        line.push_str(&format!(" [{code}]"));
    }
    if let (SessionState::Connected, Some(g)) = (s.state, s.granted) {
        line.push_str(&format!(" (granted: {})", perms_text(&g)));
    }
    println!("{line}");
}

fn print_net(status: NetStatus) {
    match status {
        NetStatus::Online(id) => println!("online as {}", id.display_grouped()),
        NetStatus::Connecting => println!("connecting to the server..."),
        NetStatus::Offline => println!("offline (retrying)"),
    }
}

// ------------------------------------------------------------------ host

async fn host(server: String, identity: Arc<Identity>, args: HostArgs) -> anyhow::Result<()> {
    if let Some(p) = &args.password {
        check_password(p)?;
    }
    if args.allow_input && cfg!(target_os = "macos") {
        eprintln!("note: --allow-input lets viewers control this Mac (needs Accessibility permission)");
    }
    let screen = kr_media::os_permissions().screen_recording;
    if screen == kr_media::PermissionState::Denied {
        eprintln!(
            "warning: Screen Recording permission is not granted to this terminal; viewers will be disconnected \
             with an error. Grant it in System Settings › Privacy & Security › Screen Recording."
        );
    }
    let password_hash = match &args.password {
        Some(p) => Some(hash_password(p).context("hashing the password")?),
        None => None,
    };
    let policy = HostPolicy {
        accept_incoming: true,
        password_hash,
        always_ask: false,
        default_permissions: Permissions {
            view: true,
            control_input: args.allow_input,
            clipboard: args.clipboard,
            file_transfer: false,
        },
        default_quality: args.quality.into(),
    };
    // Defence in depth: without the flags the backends can't touch input / clipboard at all.
    let backends = Backends {
        screen: Arc::new(SystemScreen::new()),
        input: if args.allow_input { Arc::new(SystemInput::new()) } else { Arc::new(NullInput) },
        clipboard: if args.clipboard { Arc::new(SystemClipboard::new()) } else { Arc::new(NullClipboard::new()) },
    };
    let cfg = ServiceConfig {
        server: server.clone(),
        identity: identity.clone(),
        local: local_info(args.name),
        host: policy,
        downloads: downloads_dir(),
    };
    let (service, mut events) = Service::start(cfg, backends);

    println!("ID:          {}", identity.peer_id().display_grouped());
    println!("Fingerprint: {}", identity.fingerprint());
    println!(
        "Server {server}; unattended access {}; input {}; clipboard {}",
        if args.password.is_some() { "on" } else { "off" },
        if args.allow_input { "ALLOWED" } else { "off" },
        if args.clipboard { "on" } else { "off" },
    );
    println!("waiting for viewers (Ctrl-C to quit)");

    let mut lines = if args.accept_all { None } else { Some(stdin_lines()) };
    let mut prompts: VecDeque<(String, String)> = VecDeque::new();
    let mut transitions = Transitions::default();
    let mut stats_seen: HashMap<String, u64> = HashMap::new();
    let shutdown = shutdown_signal();
    tokio::pin!(shutdown);
    loop {
        tokio::select! {
            _ = &mut shutdown => break,
            line = next_line(&mut lines) => {
                let Some(line) = line else { continue };
                let Some((request_id, who)) = prompts.pop_front() else { continue };
                let accept = matches!(line.to_ascii_lowercase().as_str(), "y" | "yes");
                match service.respond_incoming(&request_id, accept, None) {
                    Ok(()) => println!("{} {who}", if accept { "accepted" } else { "declined" }),
                    Err(e) => println!("could not answer: {e}"),
                }
                if let Some((_, next)) = prompts.front() {
                    println!("Accept {next}? [y/N]");
                }
            }
            ev = events.recv() => {
                let Some(ev) = ev else { break };
                match ev {
                    ServiceEvent::NetStatus(s) => print_net(s),
                    ServiceEvent::SessionUpdated(s) => {
                        if transitions.changed(&s) {
                            print_session(&s);
                        }
                    }
                    ServiceEvent::IncomingRequest { request_id, peer_id, peer, requested, .. } => {
                        let who = format!(
                            "{} ({}, {}) asking for {}",
                            peer_id.display_grouped(), peer.display_name, peer.os, perms_text(&requested)
                        );
                        if args.accept_all {
                            println!("auto-accepting {who}");
                            if let Err(e) = service.respond_incoming(&request_id, true, None) {
                                println!("could not accept: {e}");
                            }
                        } else if lines.is_none() {
                            println!("{who}: no stdin to ask on; declining");
                            let _ = service.respond_incoming(&request_id, false, None);
                        } else {
                            if prompts.is_empty() {
                                println!("Accept {who}? [y/N]");
                            }
                            prompts.push_back((request_id, who));
                        }
                    }
                    ServiceEvent::IncomingCancelled { request_id } => {
                        if let Some(pos) = prompts.iter().position(|(id, _)| *id == request_id) {
                            let (_, who) = prompts.remove(pos).unwrap_or_default();
                            println!("request withdrawn: {who}");
                        }
                    }
                    ServiceEvent::Stats { session_id, fps, kbps, latency_ms } => {
                        let n = stats_seen.entry(session_id.clone()).or_default();
                        *n += 1;
                        if *n % 5 == 1 {
                            println!(
                                "[{} host] sending {fps:.1} fps, {kbps:.0} kbps, latency {}",
                                short(&session_id),
                                latency_ms.map_or("-".into(), |l| format!("{l} ms"))
                            );
                        }
                    }
                    ServiceEvent::Chat { session_id, from_me, text, .. } => {
                        println!("[{} chat] {}: {text}", short(&session_id), if from_me { "me" } else { "peer" });
                    }
                    ServiceEvent::Clipboard { session_id, text } => {
                        println!("[{} clipboard] received {} chars", short(&session_id), text.chars().count());
                    }
                    ServiceEvent::AuthFailed { peer_id, peer_name, failures, locked_until_ms } => {
                        let who = match peer_name {
                            Some(n) => format!("{} ({n})", peer_id.display_grouped()),
                            None => peer_id.display_grouped(),
                        };
                        let lock = match locked_until_ms {
                            Some(until) => format!("; password logins refused for {}s", until.saturating_sub(now_ms()) / 1000),
                            None => String::new(),
                        };
                        println!("wrong password from {who} ({failures} so far){lock}");
                    }
                    ServiceEvent::ServerError { message } => eprintln!("server: {message}"),
                    _ => {}
                }
            }
        }
    }
    println!("shutting down");
    service.shutdown();
    // Give the Close messages a moment to leave.
    tokio::time::sleep(Duration::from_millis(300)).await;
    Ok(())
}

// ------------------------------------------------------------------ view

#[derive(Default)]
struct FrameStats {
    count: u64,
    keyframes: u64,
    bytes: u64,
    first_key_bytes: Option<u64>,
    max_bytes: u64,
    first_at: Option<Instant>,
    size: Option<(u32, u32)>,
    latencies: Vec<u32>,
    fps_samples: Vec<f32>,
}

fn frame_payload(f: &VideoFrame) -> u64 {
    f.rects.iter().map(|r| r.data.len() as u64).sum()
}

fn save_rects(dir: &Path, frame: &VideoFrame) -> anyhow::Result<usize> {
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    for r in &frame.rects {
        let path = dir.join(format!("{}-{}-{}.jpg", frame.seq, r.x, r.y));
        std::fs::write(&path, &r.data).with_context(|| format!("writing {}", path.display()))?;
    }
    Ok(frame.rects.len())
}

/// Returns the process exit code.
async fn view(server: String, identity: Arc<Identity>, args: ViewArgs) -> anyhow::Result<i32> {
    let target: PeerId = args.id.parse().map_err(|_| anyhow::anyhow!("invalid ID {:?} (expected 9 digits)", args.id))?;
    // A viewer process never lets anyone in.
    let policy = HostPolicy { accept_incoming: false, ..HostPolicy::default() };
    let backends = Backends {
        screen: Arc::new(NullScreen),
        input: Arc::new(NullInput),
        clipboard: if args.clipboard { Arc::new(SystemClipboard::new()) } else { Arc::new(NullClipboard::new()) },
    };
    let downloads = downloads_dir();
    let cfg = ServiceConfig { server, identity, local: local_info(args.name), host: policy, downloads };
    let (service, mut events) = Service::start(cfg, backends);

    // Wait until registered with the server.
    let online = tokio::time::timeout(Duration::from_secs(15), async {
        while let Some(ev) = events.recv().await {
            if let ServiceEvent::NetStatus(s) = ev {
                print_net(s);
                if matches!(s, NetStatus::Online(_)) {
                    return true;
                }
            }
        }
        false
    })
    .await;
    if !matches!(online, Ok(true)) {
        bail!("could not reach the server");
    }

    // Everything but file transfer (safe by default, see the module docs).
    let requested = Permissions { file_transfer: false, ..DEFAULT_REQUESTED };
    let options =
        ConnectOptions { password: args.password.clone(), requested: Some(requested), ..ConnectOptions::default() };
    let snap = service.connect_with(target, options)?;
    let sid = snap.id.clone();
    println!("connecting to {}", target.display_grouped());

    let (frames_tx, mut frames) = mpsc::unbounded_channel::<VideoFrame>();
    let sink: VideoSink = Arc::new(move |f: &VideoFrame| frames_tx.send(f.clone()).is_ok());
    service.attach_video(&sid, sink)?;

    let mut lines: Option<mpsc::UnboundedReceiver<String>> = None;
    let mut transitions = Transitions::default();
    let mut st = FrameStats::default();
    let mut saved = args.save_dir.is_none();
    let mut test_input_sent = false;
    let mut done_frames = false;
    let shutdown = shutdown_signal();
    tokio::pin!(shutdown);
    let code = loop {
        tokio::select! {
            _ = &mut shutdown => {
                let _ = service.disconnect(&sid);
                break 130;
            }
            line = next_line(&mut lines) => {
                if let Some(pw) = line {
                    let _ = service.submit_password(&sid, pw);
                } else {
                    println!("no password on stdin; giving up");
                    let _ = service.disconnect(&sid);
                    break 1;
                }
            }
            frame = frames.recv(), if !done_frames => {
                let Some(f) = frame else { continue };
                let bytes = frame_payload(&f);
                st.count += 1;
                st.bytes += bytes;
                st.max_bytes = st.max_bytes.max(bytes);
                st.first_at.get_or_insert_with(Instant::now);
                st.size = Some((f.width, f.height));
                if f.keyframe {
                    st.keyframes += 1;
                    st.first_key_bytes.get_or_insert(bytes);
                    if !saved && let Some(dir) = &args.save_dir {
                        saved = true;
                        match save_rects(dir, &f) {
                            Ok(n) => println!("saved {n} JPEG rect(s) of keyframe {} ({}x{}) to {}", f.seq, f.width, f.height, dir.display()),
                            Err(e) => eprintln!("could not save the keyframe: {e:#}"),
                        }
                    }
                }
                if args.frames.is_some_and(|n| st.count >= n) {
                    done_frames = true;
                    println!("received {} frames; disconnecting", st.count);
                    let _ = service.disconnect(&sid);
                }
            }
            ev = events.recv() => {
                let Some(ev) = ev else { break 1 };
                match ev {
                    ServiceEvent::NetStatus(s) => print_net(s),
                    ServiceEvent::SessionUpdated(s) if s.id == sid => {
                        if transitions.changed(&s) {
                            print_session(&s);
                        }
                        match s.state {
                            SessionState::Authenticating
                                if matches!(s.reason_code, Some(ReasonCode::PasswordRequired | ReasonCode::WrongPassword)) =>
                            {
                                println!("Password:");
                                if lines.is_none() {
                                    lines = Some(stdin_lines());
                                }
                            }
                            SessionState::Connected => {
                                if let Some(q) = args.quality {
                                    let _ = service.set_quality(&sid, q.into());
                                }
                                if args.send_test_input && !test_input_sent {
                                    test_input_sent = true;
                                    if s.granted.is_some_and(|g| g.control_input) {
                                        println!("sending one test mouse move to the screen centre");
                                        let _ = service.send_input(&sid, vec![kr_session::InputEvent::MouseMove { x: 0.5, y: 0.5 }]);
                                    } else {
                                        println!("--send-test-input: control not granted, nothing sent");
                                    }
                                }
                            }
                            SessionState::Closed => break if done_frames || st.count > 0 { 0 } else { 1 },
                            SessionState::Failed => break 1,
                            _ => {}
                        }
                    }
                    ServiceEvent::Displays { displays, active, .. } => {
                        for d in &displays {
                            println!(
                                "  display {}{}: {} {}x{} @{:.1}x{}",
                                d.index,
                                if d.index == active { " (active)" } else { "" },
                                d.name, d.width, d.height,
                                d.scale_milli as f32 / 1000.0,
                                if d.primary { " primary" } else { "" }
                            );
                        }
                    }
                    ServiceEvent::Stats { fps, kbps, latency_ms, .. } => {
                        if let Some(l) = latency_ms {
                            st.latencies.push(l);
                        }
                        if fps > 0.0 {
                            st.fps_samples.push(fps);
                        }
                        println!(
                            "stats: {fps:.1} fps, {kbps:.0} kbps, latency {}",
                            latency_ms.map_or("-".into(), |l| format!("{l} ms"))
                        );
                    }
                    ServiceEvent::Chat { from_me, text, .. } => {
                        println!("[chat] {}: {text}", if from_me { "me" } else { "peer" });
                    }
                    ServiceEvent::Clipboard { text, .. } => {
                        println!("[clipboard] received {} chars", text.chars().count());
                    }
                    ServiceEvent::ServerError { message } => eprintln!("server: {message}"),
                    _ => {}
                }
            }
        }
    };

    print_summary(&st);
    service.shutdown();
    tokio::time::sleep(Duration::from_millis(200)).await;
    Ok(code)
}

fn print_summary(st: &FrameStats) {
    if st.count == 0 {
        println!("summary: no frames received");
        return;
    }
    let secs = st.first_at.map_or(0.0, |t| t.elapsed().as_secs_f64());
    let avg = st.bytes / st.count;
    println!("summary:");
    if let Some((w, h)) = st.size {
        println!("  frames      {} ({} keyframes), {}x{}", st.count, st.keyframes, w, h);
    }
    if secs > 0.0 {
        println!("  rate        {:.1} fps average over {:.1} s", (st.count.saturating_sub(1)) as f64 / secs, secs);
    }
    if let Some(k) = st.first_key_bytes {
        println!("  keyframe    {:.1} KiB", k as f64 / 1024.0);
    }
    println!("  frame size  avg {:.1} KiB, max {:.1} KiB", avg as f64 / 1024.0, st.max_bytes as f64 / 1024.0);
    if !st.latencies.is_empty() {
        let min = st.latencies.iter().min().copied().unwrap_or(0);
        let max = st.latencies.iter().max().copied().unwrap_or(0);
        let mean = st.latencies.iter().map(|&l| u64::from(l)).sum::<u64>() / st.latencies.len() as u64;
        println!("  latency     min {min} ms, avg {mean} ms, max {max} ms");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_password_needs_eight_chars() {
        assert!(check_password("1234567").is_err());
        assert!(check_password("").is_err());
        assert!(check_password("12345678").is_ok());
        assert!(check_password("ពាក្យសម្ងាត់").is_ok()); // counted in chars, not bytes
        assert!(check_password("ពាក្យ").is_err());
    }
}
