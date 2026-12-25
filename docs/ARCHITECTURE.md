# KOOMPI Remote — Architecture & Team Contract

Remote desktop software in Rust, inspired by AnyDesk's UX (address-based
connect, accept prompt, unattended password, tabbed sessions), with its own
brand and implementation. Desktop shell: **Tauri v2**. UI: **Vite + React 19 +
HeroUI v3** (Tailwind v4). Server: **Rust/Tokio** rendezvous + relay.

This document is the contract between team members. If you need to change a
contract (kr-proto types, a public crate API in §4, or the frontend bridge in
§5), change the code **and** this file together and report it to the lead.

---

## 1. Repository layout & ownership

| Path | What | Owner |
|---|---|---|
| `crates/kr-proto` | Wire types (rendezvous + session), PeerId, postcard helpers | Lead (changes by request) |
| `crates/kr-net` | Identity keys, rendezvous client, relay dialer, Noise E2E channel | Network engineer |
| `crates/kr-server` | Rendezvous + relay server binary | Network engineer |
| `crates/kr-media` | Display enumeration, capture, change detection, JPEG encode, OS permission checks | Media engineer |
| `crates/kr-input` | Input injection (mouse/keyboard), clipboard sync | Media engineer |
| `crates/kr-session` | Host & viewer session state machines on top of net/media/input | Integration engineer |
| `crates/kr-cli` | Headless `host` / `view` commands for testing and servers | Integration engineer |
| `crates/kr-profile` | What a device remembers: pinned keys, address book, recent sessions, address rules (desktop + mobile) | Integration engineer |
| `crates/kr-mobile` | Core of the iOS/Android app: state, commands, video tiles, gestures; C and JNI interfaces (§4.8) | Integration engineer |
| `apps/desktop/src-tauri` | Tauri commands/events, persistence, wiring kr-session | Integration engineer |
| `apps/desktop/src` | React UI (HeroUI v3) + bridge (`src/lib/bridge`) | UI engineer |
| `apps/mobile` | iOS/Android app in Exact: Contract screens, Swift/Kotlin module (§4.8) | UI engineer |
| `docs/` | This file, protocol notes, ADRs | Lead |

Rules:
- Only edit inside your own paths. Need something elsewhere? Write it down in your final report.
- Add third-party deps to **your crate's** `Cargo.toml`, not to the root `[workspace.dependencies]` (the root table is lead-owned; shared deps already there: serde, serde_json, postcard, tokio, tokio-util, bytes, futures, anyhow, thiserror, tracing, tracing-subscriber).
- Build with your own target dir to avoid lock contention between parallel engineers:
  `CARGO_TARGET_DIR=target/<your-area> cargo test -p <crate>`. Always use `-p`, never `--workspace`, while others are mid-change.
- No `unwrap()` on network input. Library crates use `thiserror`; binaries may use `anyhow`.
- Logging via `tracing`. Never log passwords, keys, or clipboard contents.

## 2. System overview

```
 Viewer app                     kr-server                        Host app
 ───────────                    ─────────                        ────────
 kr-net ──TCP:47800 Register──▶ rendezvous ◀──Register TCP:47800── kr-net
        ──Connect(target)─────▶            ──Incoming(token)────▶
        ◀─ConnectReady(token)──
        ──TCP:47801 RelayHello▶ relay ◀────RelayHello TCP:47801── 
        ◀════════ Noise XX (E2E, relay sees ciphertext only) ═══════▶
        ◀═══════ Identity / Hello / Auth / VideoFrame / Input ══════▶
```

- Every device has a long-term **ed25519 identity** (stored in the app data dir).
  `PeerId` = 9 digits derived from BLAKE3(public key) (`PeerId::from_key_digest`).
- Rendezvous registration proves key ownership by signing the server challenge.
- The relay pairs two sockets by a 16-byte random token, then copies bytes.
  Direct LAN/P2P connections are a later optimisation (§8).
- **E2E encryption**: `Noise_XX_25519_ChaChaPoly_BLAKE2s` (crate `snow`). After the
  handshake both sides send `SessionMsg::Identity` = ed25519 signature over the
  Noise handshake hash; each side verifies it against the public key the
  rendezvous server reported. Mismatch ⇒ abort. (Server-substituted keys are
  a known limitation until key pinning lands — see §8.)
- Framing: u32 big-endian length prefix + payload (max 16 MiB, `kr_proto::MAX_FRAME_LEN`).
  Noise transport messages max out at 65 535 bytes, so `kr-net` fragments a
  postcard-encoded `SessionMsg` into chunks of 1 flag byte (bit0 = final) +
  ≤ 65 518 data bytes and reassembles on receive (max reassembled message 64 MiB,
  separate from the 16 MiB wire-frame cap). Callers only ever see whole `SessionMsg`s.
- **Domain-separated signatures** (so a malicious server can't get a handshake
  hash signed as a "challenge"):
  - registration signs `"koompi-remote/v1/rendezvous-register\0" || challenge`
  - channel binding signs `"koompi-remote/v1/channel-binding\0" || role ('I' viewer / 'R' host) || handshake_hash`
  - Noise prologue = `"koompi-remote/v1/noise\0" || token`
- The relay only accepts server-minted tokens, each role once per token. An empty
  TCP relay host resolves to the rendezvous server's IP. A connection superseded
  by the same key re-registering gets `Error{IdConflict}` and backs off to 30 s,
  so two instances sharing one identity don't flap.

### 2.1 Transports: raw TCP and WebSocket (`wss://`)

One server can run behind a single HTTPS address (e.g. KOOMPI Cloud, which has no
public IP and terminates TLS in its proxy). Raw TCP stays the default for LAN and
self-hosting; both transports run side by side on one server.

```
 client ──wss:// (TLS, rustls) ──▶ HTTPS proxy ──ws:// (plain) ──▶ kr-server --ws 0.0.0.0:8080
                                                                   GET /v1/rendezvous  (upgrade)
                                                                   GET /v1/relay       (upgrade)
                                                                   GET /health → 200 "ok", else 404
                                                                   /v1/admin/* (only with --admin-token, §4.2)
```

- **Server address** (app setting, `kr-cli --server`, `spawn_rendezvous`): `host[:port]`
  (raw TCP, default 47800) or `wss://host[:port][/base]` (default port 443; `ws://` for a
  plain LAN proxy / tests, default 80). Parsed by `kr_net::ServerAddr`; canonical form
  drops default ports and trailing slashes. URLs with user info, query or fragment, and
  other schemes (`http(s)://`) are rejected.
- **Same bytes on every transport.** A WebSocket is used as a byte stream
  (`kr_net::WsStream`): bytes travel in binary messages (≤ 64 KiB each; message
  boundaries mean nothing), so the control channel keeps its u32-length frames and the
  relay keeps `RelayHello` + Noise. `channel.rs` and the server handlers are
  transport-agnostic. Text frames are a protocol error. WebSocket has no half-close:
  once either side sends a close frame the other can no longer write (the session
  protocol never relies on half-close).
- **TLS** is client ↔ proxy only: rustls with ring and the compiled-in Mozilla roots
  (`webpki-roots`), TLS 1.2/1.3, ALPN `http/1.1`, SNI = the URL host. No OpenSSL /
  native-tls. It protects rendezvous metadata; the session stays end-to-end Noise XX
  with identity binding, unchanged, whatever the transport.
- **Keep-alive.** The KOOMPI Cloud proxy drops connections after 150 s without traffic.
  Both ends send WebSocket pings every 25 s (`WS_PING_INTERVAL`, server:
  `ServerConfig::ws_ping_interval`); pongs are automatic. Pings are not payload:
  they never refresh the server's relay idle timer (≥ 512 payload bytes) or the 60 s
  rendezvous idle timer (app-level `Ping` every 15 s still does that).
- **Relay address per transport (protocol version 2).** `RelayAddr` is an enum:
  `Tcp { host, port }` (empty host = the IP the client used for the rendezvous) or
  `WebSocket { url }` (empty url = "my own rendezvous base URL + `/v1/relay`"). Each
  side of a session is told a relay on the transport it registered with: TCP clients
  get the TCP relay (`--public-relay-host/port`), WebSocket clients get
  `<--public-url>/v1/relay`, or the empty URL when `--public-url` is unset. The relay
  only splices bytes, so a host on TCP and a viewer on `wss://` (or the reverse) pair
  normally. `PROTOCOL_VERSION` is 2; v1 clients get `VersionMismatch` at registration.
- **Relay allowlist** applies to URL hosts too: a `wss://` relay is dialled only if its
  host is the rendezvous host/IP or in `relay_allowlist` (ports and paths free). **No
  TLS downgrade:** a client registered over `wss://` refuses `ws://` and raw-TCP relays
  (`RelayNotAllowed`).
- **Trusted proxies / real client IP.** Behind the proxy every connection comes from the
  proxy (`172.30.0.1` on KOOMPI Cloud). `X-Forwarded-For` is believed **only** when the
  TCP peer is inside a `--trusted-proxy` CIDR; it is then read right to left, skipping
  trusted proxies, and the first untrusted address is the client (entries a client
  wrote further left are never reached; unparsable entries stop the walk). That IP
  drives every per-IP limit: connection rate, per-IP concurrency, `Connect` rate.
  Untrusted peers are limited by their own IP at accept time, exactly like TCP; trusted
  proxy connections hold one of 1024 handshake slots until the head is read, then are
  admitted by the forwarded IP (over the limit ⇒ `503`).
- **Limits on the WebSocket listener:** request head ≤ 8 KiB (`431`) within
  `handshake_timeout` (10 s), WebSocket message/frame ≤ 256 KiB (both ends), no
  extensions (no compression; Noise ciphertext does not compress), then the usual
  `Register` / `RelayHello` timeouts.

## 3. Session lifecycle (inside the E2E channel)

1. both → `Identity`
2. viewer → `ViewerHello(PeerInfo)`
3. host → `HostHello { info, auth: AuthMode }`
4. viewer → `AuthRequest { password, requested }`
5. host: if password set and correct (argon2 hash compare, max 3 attempts) and not
   `alwaysAsk` ⇒ accept; else raise the Accept prompt in the UI (30 s timeout ⇒
   `Rejected{Timeout}`). → `AuthResult`
6. host → `DisplayList`, then `VideoFrame`s. Flow control: host keeps ≤ 2 frames
   unacknowledged (`FrameAck`), so a slow link lowers fps instead of adding latency.
7. viewer → `Input`, `Clipboard`, `Chat`, `SelectDisplay`, `SetQuality`, `RequestKeyframe`.
8. Either side → `Close`. Ping/Pong every 5 s for latency stats; 20 s silence ⇒ dead.

Input coordinates are normalised (0..1) to the active display; the host maps
them to logical points. Keys are W3C `KeyboardEvent.code` strings.

### 3.1 File transfer (both directions)

Allowed while the host has granted `file_transfer` on a connected session (the same
grant covers both directions; revoking it mid-session cancels every transfer of
that session with `not_allowed`). Viewers now request it (`DEFAULT_REQUESTED`
includes it); new installs grant it by default, and existing installs get it turned
on once in their default permissions. Older peers never grant it, so they never see
these messages.

Messages (`kr_proto::SessionMsg`; the `File*` variants were reserved, `FileAck` is new
and appended **after `Close`** so earlier variant numbers do not move):

| Message | From | Meaning |
|---|---|---|
| `FileOffer { transfer_id, name, size }` | sender | I want to send this file. `name` is a base name, `size` in bytes. |
| `FileAccept { transfer_id }` | receiver | Ready: the temporary file exists. |
| `FileChunk { transfer_id, offset, data }` | sender | Next bytes, `offset` contiguous from 0, `data` ≤ 256 KiB (we send 64 KiB). |
| `FileAck { transfer_id, received }` | receiver | Bytes written so far (flow control). |
| `FileDone { transfer_id }` | sender, then receiver | Sender: all bytes sent. Receiver's reply: saved under its final name. |
| `FileCancel { transfer_id, reason }` | either | Stop. `reason` is a `TransferReasonCode` string from the sender's point of view of *this* message: `cancelled`, `not_allowed`, `too_many`, `invalid`, `read_failed`, `write_failed`; the other side records `peer_cancelled` for `cancelled` and the code itself otherwise. Unknown codes ⇒ `invalid`. |

Rules:
- **Ids** are chosen by the sender and unique per session: the viewer uses odd ids
  (1, 3, 5…), the host even ids (2, 4, 6…), so a `FileCancel` or `FileDone` is never
  ambiguous.
- **One at a time**: each side sends one file at a time per session; further files
  wait (`waiting`). Flow control: at most **512 KiB** unacknowledged per transfer, so
  input and video (which share the ordered 256-message outbox) keep moving.
- **Receiver checks** (any failure ⇒ `FileCancel`, never a session error): permission
  granted; ≤ 4 incoming transfers active per session; ≤ 30 offers per minute;
  `size` ≤ 64 GiB (else `invalid`); a raw name that is not empty and at most 4096
  bytes (else `invalid`). A refused offer creates no transfer on the receiving
  side. An offer using the receiver's own id parity is ignored, a reused id is
  `invalid`. Chunks must belong to an accepted
  transfer, start at the bytes written so far and not pass `size`, else `invalid`.
  Chunks for unknown or finished ids are ignored (they may be in flight after a cancel).
- **Names are cleaned** before use: last path component only (split on `/` and `\`),
  control and bidi-override characters removed, `<>:"/\|?*` replaced by `_`,
  leading dots and spaces and trailing dots and spaces removed, Windows device names
  (`CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9`, `LPT1`–`LPT9`, with any extension)
  prefixed with `_`, at most 150 characters and 200 UTF-8 bytes (Khmer is 3 bytes
  a character; file systems allow 255) keeping the extension, empty ⇒ `file`. The
  sender cleans the names it offers too.
- **Saving**: the receiver writes to a temporary `*.part` file in its downloads
  folder (`ServiceConfig::downloads`; the app passes the user's Downloads folder),
  then on `FileDone` with every byte present renames it to a free name
  (`report.pdf`, `report (1).pdf`, …) and replies `FileDone`. On cancel, failure or
  session end the `.part` file is deleted. Received files are never opened or run.
- **Cancel** applies while bytes are still moving; once every byte is sent and the
  receiver is saving, the transfer ends `done`. Revoking the grant fails every
  transfer of the session with `not_allowed` on both sides (the host sends its
  `FileCancel`s before `PermissionsChanged`).
- **Session end** fails every unfinished transfer with `connection_lost`.
- **Progress** is reported as `ServiceEvent::Transfer` at most every 250 ms per
  transfer, plus every state change. `transferred` is what the receiver has
  written; the sender reports acknowledged bytes, and a send stays `waiting` until
  the receiver accepts. An older peer never answers an offer, so such a send stays
  `waiting` until cancelled (older peers never grant the permission, so this only
  happens with a peer that does not follow this section).

## 4. Crate public APIs (what kr-session will call)

Shapes below are the contract; exact signatures may differ slightly but must
offer equivalent functionality and be documented in each crate's `lib.rs`.

### 4.1 kr-net
```rust
pub struct Identity;                       // ed25519 keypair
impl Identity {
    pub fn load_or_create(path: &Path) -> Result<Self, NetError>;
    pub fn public_key(&self) -> [u8; 32];
    pub fn peer_id(&self) -> PeerId;
}

pub enum NetStatus { Offline, Connecting, Online(PeerId) }
pub struct IncomingOffer { pub from: PeerId, pub from_public_key: [u8;32], pub token: RelayToken, pub relay: RelayAddr }
pub struct ConnectOffer  { pub target: PeerId, pub target_public_key: [u8;32], pub token: RelayToken, pub relay: RelayAddr }
pub enum RendezvousEvent { Status(NetStatus), Incoming(IncomingOffer) }

/// Persistent control connection; reconnects with exponential backoff (1s..30s).
/// `server`: "host[:port]" (raw TCP) or "wss://host[:port][/base]" (§2.1).
pub fn spawn_rendezvous(server: String, identity: Arc<Identity>)
    -> (RendezvousHandle, tokio::sync::mpsc::Receiver<RendezvousEvent>);
impl RendezvousHandle {                     // Clone
    pub async fn connect(&self, target: PeerId) -> Result<ConnectOffer, NetError>;
    pub fn set_server(&self, server: String);   // reconnect to a new server
    pub fn status(&self) -> NetStatus;
}

/// Dial relay + Noise handshake + Identity binding. Returned channel is authenticated.
pub async fn open_viewer_channel(offer: &ConnectOffer, identity: &Identity) -> Result<SecureChannel, NetError>;
pub async fn open_host_channel(offer: &IncomingOffer, identity: &Identity) -> Result<SecureChannel, NetError>;

impl SecureChannel {
    pub fn split(self) -> (SessionSender, SessionReceiver);
    pub fn peer_public_key(&self) -> [u8; 32];
}
impl SessionSender   { pub async fn send(&self, msg: &SessionMsg) -> Result<(), NetError>; } // Clone
impl SessionReceiver { pub async fn recv(&mut self) -> Result<Option<SessionMsg>, NetError>; }
```

### 4.2 kr-server
Binary `kr-server [--rendezvous 0.0.0.0:47800] [--relay 0.0.0.0:47801] [--public-relay-host HOST]`
plus `--public-relay-port`, `--pairing-timeout-secs`, `--relay-idle-timeout-secs`,
`--max-conns-per-ip`, `--conn-rate-*`, `--connect-rate-*`, `--log-format text|json`
(all also settable as `KR_*` env vars). Docker: `docker build -f crates/kr-server/Dockerfile .`
(distroless, non-root, ~10 MB).

WebSocket transport (§2.1), all optional; the TCP listeners always run:

| Flag | Env | Meaning |
|---|---|---|
| `--ws ADDR` | `KR_WS` | Plain HTTP/WebSocket listener, e.g. `0.0.0.0:8080` (TLS in the proxy). Routes `/v1/rendezvous`, `/v1/relay`, `/health`. |
| `--trusted-proxy CIDR` (repeatable) | `KR_TRUSTED_PROXY` (comma-separated) | Peers whose `X-Forwarded-For` is believed, e.g. `172.30.0.1/32`. Unset ⇒ header ignored. |
| `--public-url wss://HOST[:PORT][/BASE]` | `KR_PUBLIC_URL` | Relay URL sent to WebSocket clients = `<url>/v1/relay`. Unset ⇒ empty URL = "same base as your rendezvous URL". |
| `--admin-token TOKEN` | `KR_ADMIN_TOKEN` | Turns on the admin API below. A secret: ≥ 32 visible ASCII characters (shorter ⇒ the server refuses to start), set it in the environment, never as a default. Unset ⇒ API off. |

Library: `ServerConfig::{ws_addr, trusted_proxies, public_url, ws_ping_interval, admin_token}`,
`Server::ws_addr()`, `kr_server::{IpCidr, AdminToken}`, `kr_server::proxy::client_ip`. KOOMPI Cloud:
`kr-server --ws 0.0.0.0:8080 --trusted-proxy 172.30.0.1/32 --public-url
wss://koompiremote-nid5.public.koompi.cloud`, clients use
`wss://koompiremote-nid5.public.koompi.cloud`.

**Admin API** (for KOOMPI's admin dashboard, the onelab repository). Served only on the
`--ws` listener and only when `--admin-token` is set; otherwise `/v1/admin/*` is a plain 404
like any unknown path. Every request needs `Authorization: Bearer <token>` (compared in
constant time) or gets `401 {"error":"unauthorized"}`. Responses are JSON with
`Cache-Control: no-store`. Admin requests pass the same per-IP connection limits as any
other request on the listener (behind a trusted proxy: by the forwarded IP; over the
limit ⇒ `503 {"error":"busy"}`), so bad-token floods are not free.

| Request | Answer |
|---|---|
| `GET /v1/admin/stats` | `200 {"version","started_at","online","sockets","relays_active","relays_total","relay_bytes_total","connects_total","refused":{"rate_limited","id_conflict","server_full","target_offline"},"bindings"}` |
| `GET /v1/admin/ids/{id}` | `200 {"id":"123456789","bound":true,"online":false,"seen":<ms>,"key":"3fa9c2d4"}`; unbound: `bound:false`, `seen` and `key` null |
| `DELETE /v1/admin/ids/{id}` | `204` released; `404 not_bound`; `409 online` (a device holds it: never kicked) |

- **Stats are counts only**: never IDs, keys or IP addresses. `started_at` is the process
  start (Unix ms); every `*_total` and `refused.*` counts since then and resets on restart.
  `online` = registered peers, `sockets` = open rendezvous + relay connections (TCP and
  WebSocket, HTTP requests not counted), `relays_active` = paired sessions piping now,
  `relay_bytes_total` = bytes piped, both directions, `connects_total` = `ConnectReady` sent,
  `bindings` = live ID bindings. Refusals: `rate_limited` = per-IP connection rate or
  concurrency, `Connect` rate, pending-connect caps; `server_full` = the global connection
  cap (and the proxy handshake slots); `id_conflict` = registrations refused with
  `IdConflict`; `target_offline` = `Connect` to an ID that is not online. Relaxed atomics,
  bytes counted per read chunk.
- `{id}` must be exactly 9 ASCII digits, else `400 {"error":"bad_id"}`. `seen` = when the
  owner was last seen as the binding records it (start or end of its latest registration).
  `key` = first 8 lowercase hex digits of BLAKE3(public key): the same digits that start the
  key fingerprint the app shows, never the key itself.
- **Release** frees an ID for a user who reinstalled (new key) without waiting out the TTL:
  the next key to register the ID owns it. Written to `id-bindings.jsonl` as a tombstone
  `{"id":…,"released":<ms>}` and fsync'ed before the `204`; load and compaction honour it.
  Logged at info with the ID, no IP. Other errors: `404 not_found` (unknown admin path),
  `405 method_not_allowed`, `500 storage` (the release could not be written; binding kept).

**Security hardening (after the 2026-12-10 review):**
- **First-come ID binding**: the first key to register an ID owns it, persisted in
  `<data_dir>/id-bindings.jsonl` (`--data-dir`/`KR_DATA_DIR`, Docker `/data` volume). Any
  other key gets `IdConflict` — even while the owner is offline — until the owner is unseen
  for `--binding-ttl-days` (180) or an admin releases it (admin API above). Disk errors fail closed. `IdConflict` therefore means
  either "same key online elsewhere" or "ID owned by another key" (the latter arrives
  before the client ever got Online ⇒ the app should offer a new identity).
- Pending-connect limits: ≤ 4 unpaired tokens per target, ≤ 2 per (requester, target)
  ⇒ `ConnectFailed{RateLimited}`; tokens expire after ~40 s.
- Global connection cap (`--max-connections` 10000); optional relay byte quota, rate and max
  session duration (off by default); idle timer only refreshes after ≥ 512 bytes.
- Client side: receive limit per channel (`ChannelOptions`, `set_max_message_len`; oversized
  ⇒ channel closed), 64 KiB cap on the pre-identity message, relay host must be the
  rendezvous host or in `RendezvousConfig::relay_allowlist` (else `RelayNotAllowed`).

As built, kr-net also exposes `RendezvousConfig` + `spawn_rendezvous_with`,
`RendezvousHandle::{status_watch, shutdown}`, `RendezvousEvent::ServerError`,
`Identity::{generate, fingerprint}`, `SecureChannel::{send, recv, peer_id}` and the
lower-level `dial_relay` (returns a `kr_net::Transport`: TCP, ws or wss byte stream) /
`establish_channel`. Transport layer (§2.1): `ServerAddr::{parse, host, port, is_tls,
rendezvous_url, relay_url}` (+ `Display` = canonical form), `parse_server_addr` (host +
port of either form), `WsStream` (WebSocket → `AsyncRead`/`AsyncWrite` with keep-alive
pings), `transport::{ws_config, tls_client_config, tls_connector_for}`,
`relay_host_allowed` (accepts a `ws(s)://` URL), `NetError::{Tls, WebSocket}`. Notes for callers: `connect()` fails
with `NotConnected` unless Online; the rendezvous event receiver **must be drained**;
`SessionReceiver::recv` is cancel-safe and skips undecodable (newer) messages;
`SessionSender::send` resolves once written (natural backpressure). Session-level
Ping/Pong is kr-session's job.
In-memory registry (PeerId → control connection), `IdConflict` if a different key
already holds an ID online, per-IP connect rate limit, relay pairing timeout 30 s,
idle relay timeout 5 min. Dockerfile included for deployment.

### 4.3 kr-media
```rust
pub fn list_displays() -> Result<Vec<DisplayInfo>, MediaError>;     // kr_proto::session::DisplayInfo
pub fn os_permissions() -> OsPermissions;                          // screen_recording, accessibility
pub fn request_screen_recording();                                 // triggers the macOS prompt
pub fn open_permission_settings(kind: PermissionKind);

pub struct StreamConfig { pub display: u32, pub quality: Quality, pub max_fps: u32 }
pub fn start_stream(cfg: StreamConfig) -> Result<VideoStream, MediaError>;
impl VideoStream {
    /// Pull model: waits until the next frame interval AND something changed,
    /// then returns a VideoFrame whose rects cover everything that changed since
    /// the *previously returned* frame (so backpressure never loses dirty regions).
    pub async fn next_frame(&mut self) -> Result<VideoFrame, MediaError>;
    pub fn request_keyframe(&self);
    pub fn set_quality(&self, q: Quality);
    pub fn select_display(&self, index: u32) -> Result<(), MediaError>;
}
```
Quality presets: `Speed` ≤ 1280 px wide, JPEG q≈50, 30 fps · `Balanced` ≤ 1920 px,
q≈70, 30 fps · `Best` native, q≈85, 20 fps. Change detection on 64×64 tiles,
merged into rects. Pure-Rust encoders only (no cmake/nasm on build machines).

### 4.4 kr-input
```rust
pub struct Injector;                         // owns a dedicated OS thread
impl Injector {
    pub fn spawn() -> Result<Self, InputError>;
    /// display = index into kr_media::list_displays() ordering
    pub fn inject(&self, display: u32, ev: InputEvent);
    pub fn release_all(&self);
}
pub struct ClipboardSync;                    // polls local clipboard (500 ms), suppresses echo
impl ClipboardSync {
    pub fn spawn() -> (Self, tokio::sync::mpsc::Receiver<ClipboardData>);
    pub fn set_remote(&self, data: ClipboardData);   // apply peer's clipboard locally
}
```

### 4.3.1 kr-media / kr-input as built
- Display order (shared by both crates): primary first, then x, y, id. `display_layout()`
  gives logical bounds (points on macOS) + pixel size + scale; kr-input depends on kr-media.
- `next_frame` errors are non-fatal (retry); only `StreamClosed` ends a stream.
  `start_stream` fails fast on `PermissionDenied` / `InvalidDisplay`.
- Keyframes: first frame, on request, after quality/display switch, or when ≥ 60 % of
  tiles are dirty. Deltas merged to ≤ 16 rects. Cursor-only movement ⇒ a frame with
  **zero rects**. Rect coords are in the downscaled surface. Best = 4:4:4 chroma.
- `VideoFrame.cursor_in_frame` = cursor already drawn into the pixels (macOS
  ScreenCaptureKit path); the viewer then hides its own remote-cursor marker.
- Capture: macOS ScreenCaptureKit push (CGWindowList polling fallback), Linux X11 poll /
  PipeWire push, Windows GDI poll. Injection: enigo on macOS/Linux, direct `SendInput` on
  Windows. `Injector::spawn` succeeds without permission and retries every 2 s.
  Windows that run as administrator need the app to run as administrator too (§5.8).
- Keys map by physical position (`code`); `Text` drops control chars except `\n`/`\t`,
  capped at 4096 chars. Clipboard: 4 MiB text / 8 MiB PNG, content present at start
  is not sent, contents never logged. Accessibility prompt via `kr_media::request_accessibility()`.
- Measured (M4 Pro, release): 1080p Balanced keyframe 1.6 ms, small change 0.26 ms;
  Retina Balanced keyframe 2.7 ms. Real SCK capture ~24 fps before the push-wake fix.

### 4.5 kr-session (lead-fixed public API — `crates/kr-session/src/lib.rs`)
One `Service` per device: `Service::start(ServiceConfig, Backends) -> (Service, UnboundedReceiver<ServiceEvent>)`.
It owns the rendezvous connection, runs viewer sessions (`connect`, `attach_video`,
`send_input`, `submit_password`, `select_display`, `set_quality`, `send_chat`,
`send_clipboard_text`, `set_clipboard_sync`, `disconnect`) and host sessions
(`respond_incoming`, `update_permissions`), and reports everything as `ServiceEvent`s
(`NetStatus, SessionUpdated, IncomingRequest, IncomingCancelled, Displays, Stats, Chat,
Clipboard, ServerError`). `Backends` (screen / input / clipboard traits) are injectable;
`Backends::system()` wraps kr-media + kr-input. Also: `hash_password` (argon2id),
`default_data_dir(profile)` (shared by app + CLI: `<OS data dir>/org.koompi.remote[/profiles/<p>]`),
`encode_video_packet` (§5.3). Behaviour rules: §3 + §5.2.1.

On iOS and Android the crate is built without kr-media and kr-input (`src/system.rs` is
left out), so `Backends::system()` doesn't exist there: use `Backends::none()`.

As built: `FrameStream::next_frame` returns `Result<Option<VideoFrame>>` (`Ok(None)` = ended,
`Err` = transient, session fails after 10 s of continuous errors). Additions: `Tuning` +
`Service::start_with` (timeouts, `max_frames_in_flight`), `Service::local_id`,
`verify_password`, `MAX_PASSWORD_ATTEMPTS = 3`, `SessionState::is_ended`, `Backends::none`,
the `System*`/`Null*` backend structs, packet constants. Semantics worth knowing:
- A host with a password (and not `always_ask`) advertises `PasswordOrInteractive`: a
  viewer **without** a password gets the accept prompt (AnyDesk behaviour); only a wrong
  password yields "Wrong password. N attempts left.". The viewer never sends its password
  to an `Interactive` host.
- `connect` fails fast with `Offline` when not registered. Request ids == host session ids.
- Ended sessions stay in `sessions()` until `disconnect(id)` (max 16 kept).
- A host prompt arrives as `SessionUpdated{Host, AwaitingAccept}` then `IncomingRequest`.
- All `Service` methods are sync + non-blocking from any thread (`hash_password` is
  CPU-heavy: call it off the UI thread). The video sink runs on the session task — keep it short.

**Security semantics (after the 2026-12-10 review):**
- **Key pinning**: `connect_with(target, ConnectOptions { password, expected_key, requested })`.
  A mismatching `expected_key` fails with `identity_changed` *before* the relay is dialled.
  `SessionSnapshot.peer_key` / `peer_fingerprint` are set once the channel is verified;
  the app pins on the first connected viewer session (`known_keys.json`).
- **Password throttle** (service-wide, per viewer key): 3 failures ⇒ lock 1 min → 5 → 15 →
  1 h; > 10 failures / 10 min from any keys ⇒ password logins paused 5 min (accept prompt
  still works). Locked ⇒ `TooManyAttempts` without running argon2 (≤ 2 concurrent checks).
  Every failure emits `ServiceEvent::AuthFailed`. Known gap: the viewer's `attemptsLeft` is
  per session, so a pre-locked key is refused on its first guess.
- **Kill switch**: revoking control, ending a controlling session and `shutdown()` call
  `Injector::cancel_pending()` (queued events discarded, keys released at once). Input
  queue bounded (512 events / 256 KiB text); a flooding viewer ⇒ `protocol_error`.
  The injector is device-wide, so cancel also drops another concurrent controller's queue.
- **Slots**: ≤ 2 unauthenticated sessions per viewer key, ≤ 8 unauthenticated total,
  ≤ 16 connected. Offers over a cap are dropped silently (viewer sees `handshake_timeout`).
- **Sizes/strings**: 64 KiB message cap until `Accepted`; peer name/os/version stripped of
  control + bidi chars and capped at 64 chars; ≤ 16 displays; chat ≤ 2000 chars (render as
  plain text); outbox ≤ 256 messages; pings answered ≤ 4/s; display/quality/keyframe
  requests rate-limited; `SelectDisplay` needs `view`.
- **Frames**: the viewer validates every `VideoFrame` (≤ 16384², ≤ 256 rects inside the
  frame, area ≤ 2× frame, JPEG only); bad ⇒ dropped + keyframe request; 10 in a row ⇒
  `protocol_error`.
- **Requested permissions**: viewers request `DEFAULT_REQUESTED` (everything, file transfer included since §3.1);
  grants are intersected with what was requested.
- `RejectReason::AuthTimeout` ⇒ viewer `auth_timeout`; `CloseReason::CaptureFailed` ⇒
  viewer `capture_failed`.

**File transfer API (§3.1)**: `ServiceConfig::downloads: PathBuf` (where received files
go); `Service::send_files(session_id, Vec<PathBuf>) -> Result<Vec<TransferInfo>>`
(needs connected + `file_transfer`; a folder or unreadable path yields a transfer that
is already `Failed{folder | read_failed}`); `Service::cancel_transfer(session_id,
transfer_id)`; `Service::received_file(session_id, transfer_id) -> Option<PathBuf>`
(receive + done only, for "show in folder"); `ServiceEvent::Transfer(TransferInfo)`
with `TransferInfo { session_id, transfer_id, direction: Send | Receive, name, size,
transferred, state: Waiting | Active | Done | Failed | Cancelled, reason:
Option<TransferReason>, saved_path: Option<PathBuf> }`. A session keeps its last 100
finished transfers. The desktop app also remembers where files received during this
run were saved, so "Show in folder" works after the session has ended.

### 4.7 Desktop app extras
- `koompi-remote 123456789` connects to that device on launch (AnyDesk-style command-line
  address); the UI focuses the new tab.
- Verified live on macOS (2026-12-10): app as host → kr-cli viewer (password, view-only,
  ~15 fps) and kr-cli host → app viewer (~22 fps, 2.3 Mbps, <1 ms local latency).
- Security round verified live (2026-12-10): first connect pins the host key
  (`known_keys.json`); a tampered pin ⇒ `identity_changed` before the relay is dialled and
  the Khmer warning panel is shown (also for a command-line launch that fails before the
  UI loads); 3 wrong passwords across 3 sessions lock the viewer key and the correct
  password is then refused (`too_many_attempts`), with `auth-failed` per guess; stream
  after the 64 KiB pre-auth cap is lifted ran at 30 fps.
- Viewer sessions Rust still lists at boot (live or ended) get a tab; closing a tab
  always calls `disconnect`, which dismisses an ended session in Rust.

### 4.6 kr-cli
`kr-cli id`, `kr-cli host [--password P] [--accept-all]`, `kr-cli view <ID> [--password P]
[--frames N] [--save-dir DIR]`, all with `--server` (`host[:port]` or
`wss://host[:port][/base]`) and `--profile`. Uses kr-session.

### 4.8 kr-mobile and apps/mobile
The phone and tablet app is a **viewer with one session at a time**. Its screens are written
in Exact's Contract language; see `apps/mobile/README.md`.

- **One document, commands in.** `App::next_state(seen, wait)` blocks until the state's
  `revision` passes `seen` and returns it as JSON (`state.rs`; mirrored by hand in
  `apps/mobile/modules/remote/module.contract`: change both together).
  `App::call(name, args)` answers `{"ok": …}` or `{"error": code}`. Codes only: the app has
  the Khmer and English text.
- **The native side only calls in** (`ffi.rs` + `include/kr_mobile.h` for Swift, `jni.rs` for
  Kotlin's `KrCore`): no callbacks into Swift or Kotlin.
- **Screen.** JPEG rects are decoded into a frame of 512-px RGBA tiles, each with a version.
  Once per display refresh the view asks `frame(size, now)` for the picture's place and
  fetches the tiles that changed.
- **Touch** (`touch.rs`). Direct: tap = click, hold = right-click, drag, two fingers scroll,
  pinch zooms. Trackpad mode moves a pointer instead. The view forwards raw touches.
  An upright phone or tablet has a trackpad of its own under the picture (`remote-pad`, `Viewport::pad`),
  which moves the pointer whatever the mode is. Scrolling and moving the picture glide on after a flick;
  the core sends that glide itself, once per display refresh (`Viewport::coast`).
- **Key pinning** is the desktop's (`kr-profile`): the key is saved before the state says
  `connected`, and `identity_changed` needs `trustNewKey`.
- **Clipboard** from the computer is copied on the phone when sync is on. The phone's
  clipboard is sent only on request.
- **Files** picked on the phone are copied to a cache folder and sent. Received files stay in
  the cache until the person saves them with the system's picker; the cache is cleared at start.
- **Coming back.** Phones cut the network of an app that is not on screen (Android 15 after
  about 5 s, even behind the system's file picker). The native side calls `resume` when the
  app returns. If a session that was connected got lost (`network_error`, `connection_lost`,
  `timed_out`) less than 5 min ago, or within 10 s of returning, the core registers again and
  connects with the password typed before (memory only). The new session takes over the chat,
  the received files and the files picked meanwhile. After 20 s without the server it gives
  up: `server_unreachable`. A session that either side ended is never restored.
- **Identity** is never backed up (`noBackupFilesDir` / `isExcludedFromBackup`): restored on a
  second phone, both would answer to one ID.

## 5. Frontend ⇄ Rust bridge (Tauri)

**Source of truth: `apps/desktop/src/lib/bridge/contract.ts`.** It defines every
command name, argument and result type, and every event payload. The Rust side
uses `#[serde(rename_all = "camelCase")]` on structs and `"snake_case"` on unit
enums to match it.

### 5.1 Commands
`get_local_info, get_settings, update_settings, set_unattended_password,
get_os_permissions, open_os_permission_settings, get_admin_mode, restart_as_admin, connect, disconnect,
list_sessions, submit_password, attach_video, send_input, select_display,
set_session_quality, send_chat, send_clipboard_text, respond_incoming,
update_session_permissions, list_recent, remove_recent, list_contacts,
save_contact, delete_contact, forget_peer_key, set_app_menu, send_files,
choose_files_to_send, cancel_transfer, reveal_transfer, set_notification_labels,
get_update_status, check_for_update, install_update, open_release_notes, get_usage_report,
preview_problem_report, send_problem_report`

`get_usage_report` returns `UsagePreview` for Settings: whether this build sends usage counts,
where, the next report as it would be sent and today's counts so far (§5.6).

`preview_problem_report { draft }` returns `ProblemPreview`: the problem report exactly as Send
would queue it now, whether this build sends reports, where, and how many wait already.
`send_problem_report { draft }` validates and queues it, tries to send, and returns `"sent"` or
`"queued"`; it rejects with English text when the report breaks a limit or the admin refused it
(§5.7).

File transfer (§3.1): `send_files` takes absolute paths (drag and drop);
`choose_files_to_send` opens the native multi-file picker from Rust
(tauri-plugin-dialog) and sends what was chosen; `reveal_transfer` selects a received,
saved file in Finder / File Explorer (tauri-plugin-opener), it never opens it. Paths
never travel to the UI except the ones the UI itself got from a drop.
`set_notification_labels` gives Rust the text for "file received" notifications in
the UI's language.

`set_app_menu` (src-tauri/src/menu.rs) builds the macOS menu bar from labels the UI
sends in its own language (Rust holds no user-facing text), plus what the selected
tab allows (items are disabled, never hidden). The UI sends it at start and when
the language or the selected tab changes. It does nothing on Windows and Linux. Labels
are shown as written: Rust doubles `&` because the menu library reads a single `&` as
a mnemonic marker.

Window size: the main window opens at 1180×760 points (minimum 900×600). At start
Rust fits it into the monitor's work area (above the Windows taskbar, below the
macOS menu bar), lowering the minimum only when the screen is smaller, so the
session dock at the bottom is always on screen.

Plus `set_clipboard_sync { sessionId, enabled }` (viewer toolbar toggle; default on
when the host granted clipboard). `LocalInfo.fingerprint` = formatted BLAKE3 key
fingerprint (`kr_net::Identity::fingerprint()`), shown in Settings › About.
Wheel deltas are CSS pixels with WheelEvent sign (positive dy = scroll down); the
UI converts line/page modes (1 line = 16 px) and coalesces per animation frame.

### 5.2 Events
`local-info, session-updated, session-displays, session-stats, session-chat,
session-clipboard, incoming-request, incoming-cancelled, auth-failed, menu-command,
open-chat, file-transfer, open-files, update-status`

`menu-command` (macOS): a menu bar item was chosen; the UI runs the same action as
the matching button (`app/appMenu.ts`). Help › Report a Problem… (`report-problem`)
opens the same dialog as Settings › About (§5.7). Close Window is handled in Rust and
never reaches the UI.

`open-chat`: the user clicked a chat notification (below); Rust has already brought
the window forward, and the UI opens that session's chat.

`file-transfer`: a transfer's full snapshot (`FileTransfer`) on creation, every state
change and progress (≤ ~4/s per transfer). `open-files`: the user clicked a "file
received" notification; the UI opens that session's Files panel.

### 5.2.1 Behaviour the Rust side must honour (UI conventions)
- **Reasons are codes, not text** (i18n): `SessionInfo.reasonCode` (`SessionReasonCode`,
  = `kr_session::ReasonCode` in snake_case) + `attemptsLeft`. The UI translates codes;
  `reason` stays as English diagnostic text for logs/tooltips only.
- **Password prompt**: the UI opens the password dialog when `state == "authenticating"`
  and `reasonCode` is `password_required` or `wrong_password` (with `attemptsLeft`).
  `authenticating` with `reasonCode: null` = check in progress.
- **Chat**: the UI does not echo its own messages — Rust emits `session-chat` with
  `from: "me"` for every message sent, and `from: "peer"` for received ones.
  Chat works in both roles. A viewer opens it from the session dock; host sessions
  have no tab, so the host opens it from the host banner's Chat button or the
  new-message toast (`hostChat` in the store). Host chat drawers mount outside
  `<Tabs>` (`HostChatDrawers`): React Aria renders Tabs' children twice to build its
  collection, and a portal inside that hidden copy shows up as a second drawer.
  A message from the other side while the window is minimized or not focused
  also gets a system notification from Rust (`events::notify_chat`, via
  tauri-plugin-notification), titled with the sender's device name and showing
  the message, plus a taskbar flash / Dock bounce. The window is not brought
  forward: on the controlled computer that would cover what the helper is doing.
  Windows shows the toast only for the installed app (the Start Menu shortcut
  carries the app ID `org.koompi.remote`), not for a `target/` build.
- **One instance**: tauri-plugin-single-instance; a second start (the desktop icon
  while the app is minimized, Windows relaunching it for a notification clicked
  in the Action Center) brings the running window forward, and a device ID on its
  command line connects in the running app. Off when `KR_PROFILE` is set (§5.4).
- **Clipboard**: Rust applies remote clipboard text to the OS clipboard itself;
  `session-clipboard` is informational.
- **Incoming requests**: the UI auto-answers `respond_incoming(false)` after 30 s;
  Rust's own timeout must be ≥ 30 s. Emit `incoming-cancelled` if the viewer goes away.
- **Video re-attach**: the UI re-calls `attach_video` (expects a keyframe) on decode
  backlog > 6, corrupt packet, size change without keyframe, and tab becoming visible.
- **One tab per peer**: connecting to a peer with a live session focuses that tab.
- **Key pinning**: `SessionInfo.peerFingerprint` (verified key) is shown in the toolbar's
  shield popover; on `identity_changed` the UI shows a danger panel and, after an
  AlertDialog confirmation, calls `forget_peer_key` and retries.
- **Accept prompt**: `IncomingRequest.expiresMs` drives the countdown; buttons are disabled
  for 600 ms whenever a queued request replaces the shown one.
- **`auth-failed`** (host): warning toast per wrong password, plus the lock time when set.
- **Fullscreen**: needs `core:window:allow-set-fullscreen` in `src-tauri/capabilities/default.json`.

### 5.3 Video packet format (`attach_video` channel, ArrayBuffer, little-endian)
```
offset size  field
0      1     magic = 0x4B ('K')
1      1     version = 1
2      1     codec: 1 = JPEG rects, 2 = H.264 Annex-B (reserved)
3      1     flags: bit0 = keyframe, bit1 = cursor drawn into the pixels (hide marker)
4      4     seq (u32, low bits of VideoFrame.seq)
8      4     width  (full frame surface)
12     4     height
16     4     display index
20     2     rectCount
22     2     reserved (0)
24     4     cursorX (i32, -1 = unknown)
28     4     cursorY (i32, -1 = unknown)
32     8     capturedMs (f64, ms since UNIX epoch)
40     ...   rectCount × { x u32, y u32, w u32, h u32, len u32, data[len] }
```
The viewer keeps a canvas of `width × height`, decodes each JPEG rect with
`createImageBitmap(new Blob([bytes], {type: "image/jpeg"}))` and draws it at
`(x, y)`. On `keyframe` or size change it resets the canvas. It must call no
command per frame — acks are sent by Rust when the frame is handed to the channel.

### 5.4 Running two instances on one machine
`KR_PROFILE=<name>` selects a separate data dir (identity, settings, contacts),
so two app instances get two different PeerIds against one local server.


### 5.5 Automatic updates

Installed apps update themselves with tauri-plugin-updater, used from Rust only (no
updater capability for the webview).

- **Manifest**: Tauri's static JSON (`version`, `notes`, `pub_date`, `platforms` with
  `darwin-aarch64` and `windows-x86_64`, each `{ signature, url }`, the URLs pointing
  at the GitHub release assets), from two endpoints tried in order
  (`plugins.updater.endpoints`):
  1. `https://dash.lab.koompi.com/api/public/remote/latest.json`, served by KOOMPI's admin
     (the onelab repository). A super admin imports each release on its KOOMPI Remote ›
     Releases page ("Import from GitHub" reads `updates/latest.json` from `main`) and can
     pause it there. Before any release is imported it answers `404`, so apps go on to
     GitHub; with every release paused it answers `204 No Content` (no update).
  2. `https://raw.githubusercontent.com/koompi/koompi-remote/main/updates/latest.json`, the
     file in the repo, written by `packaging/update-manifest.py` from the built `.sig`
     files. 0.1.5 reads only this one (earlier versions have no updater).

  The plugin moves on to GitHub only when the admin fails (unreachable, an error status,
  JSON that is not a manifest, the admin's 404 before its first import); a manifest or a 204
  ends the check. A `200` whose body is
  not JSON fails the check without trying GitHub, so the admin answers with the manifest,
  204 or an error status, never an HTML page. Either source only says where the update is:
  the download must still carry the KOOMPI Remote signature (below). `updates/latest.json`
  lives in the repo, not in a release, so pre-releases work and an update only reaches users
  when it changes: publish the release, test it, commit `updates/latest.json` (0.1.5, and
  every app while the admin is unreachable, now get it), then import it on the admin (newer
  apps get it). Pausing on the admin stops only apps that reach it; to stop a bad release
  fully, also restore the previous `updates/latest.json`. See `packaging/RELEASING.md`.
- **Signing**: every update is signed with the KOOMPI Remote updater key (minisign,
  `pnpm tauri signer generate`); the public key is in tauri.conf.json
  (`plugins.updater.pubkey`) and the app refuses anything else
  (`bad_signature`). The private key stays on the release machine
  (`~/.tauri/koompi-remote.key`, password in the macOS Keychain, service
  `koompi-remote-updater`); `packaging/signing-env.sh` exports
  `TAURI_SIGNING_PRIVATE_KEY` / `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` for a build and
  never prints them. `bundle.createUpdaterArtifacts` makes the Mac build produce
  `KOOMPI Remote.app.tar.gz` + `.sig` and the Windows build `…-setup.exe.sig`
  (the setup itself is the Windows update). CI builds without the key and turns
  updater artifacts off.
- **When**: 10 s after start, then every 6 hours, plus `check_for_update`. A newer
  version (semver, greater than the running one) is downloaded at once in the
  background and kept in memory, verified; then state `ready`. Nothing installs
  by itself.
- **Installing** (`install_update`): refused with `session_active` while any session
  (viewer or host) is connected, so a helper never drops a person they are helping.
  Windows runs the NSIS setup in passive mode (`plugins.updater.windows.installMode`),
  which closes the app, updates it in Program Files (after Windows' administrator
  prompt, unless the app runs as administrator) and starts it again; macOS replaces the .app and the app restarts itself.
- **Events**: `update-status` with the full `UpdateStatus` on every change
  (download progress at most ~4/s). Errors are codes (`offline`, `bad_signature`,
  `session_active`, `failed`); the UI words them. Offline is quiet: no error UI
  unless the user asked for the check.
- `open_release_notes` opens `https://github.com/koompi/koompi-remote/releases/tag/v<version>`
  from Rust (the webview's opener scope stays KOOMPI sites only).

### 5.6 Anonymous usage counts

So KOOMPI can see how many installs are active, which versions and systems they run, how much
they are used, and how often outgoing connections fail and why. Owner decision 2026-12-11: on by
default, with a Settings switch to turn them off. Counted and sent from Rust only
(`src-tauri/src/usage.rs`); the webview never sends them.

- **Where**: `POST https://dash.lab.koompi.com/api/public/remote/usage`, KOOMPI's admin (the onelab
  repository), which keeps each day for 400 days and stores no IP address. The address is fixed
  at compile time (`option_env!("KR_USAGE_URL")`): release builds use the one above. **Development
  builds** (`debug_assertions`: `pnpm tauri dev`, `cargo test`) count nothing, write no
  `usage.json` and send nothing, unless `KR_USAGE_URL` was set when they were built, e.g.
  `KR_USAGE_URL=http://127.0.0.1:3000/api/public/remote/usage pnpm tauri dev` to try a local admin
  (`http://` works there because the value is explicit). An empty `KR_USAGE_URL` turns counts off
  in any build (forks, self-hosted builds). Counting nothing (rather than counting without sending)
  keeps a development build, which shares the data dir, from adding its test sessions to the
  installed app's counts.
- **Request**: `Content-Type: application/json`, `User-Agent: KOOMPI-Remote/<version>`, no cookies,
  no other identifying headers, redirects not followed, 10 s timeout, body at most 16 KB:
  ```json
  {"schema":1,"install":"9f2c4e8a1b3d5f7092e4c6a8b0d2f416","version":"0.1.6","os":"windows",
   "language":"km","days":[{"day":"2026-12-10","app_minutes":95,"hosted":2,"hosted_minutes":30,
   "viewed":1,"viewed_minutes":12,"relayed":1,"failed":{"handshake_timeout":1,"peer_offline":2}}]}
  ```
  - `install`: 32 lowercase hex characters from the OS's CSPRNG, made at the first count, kept in
    `usage.json` and used for nothing else. Never the Remote ID, the device key or anything derived
    from them, the host name, user name, MAC or IP. Turning counts off deletes it; turning them on
    again makes a new one, so off really cuts the link.
  - `version` (the app's), `os` (`windows`, `macos` or `linux`; other systems never send),
    `language` (the UI language when the report is built, `km` or `en`).
  - `days`: 1 to 35 finished local days (the computer's own date, `YYYY-MM-DD`), oldest first, no
    repeats. Every count is an integer 0–1,000,000.
    - `app_minutes`: minutes the app was running that day (a 60 s ticker; a sleeping computer
      adds nothing), at most 1440.
    - `hosted` / `hosted_minutes`: sessions where someone viewed or controlled this computer that
      reached `connected` that day, and their connected minutes (counted in seconds, rounded, at
      most 14,400). A session's minutes all go to the day it connected, even past midnight.
    - `viewed` / `viewed_minutes`: the same for sessions where this computer viewed another.
    - `relayed`: how many of those sessions (both directions) went through the relay. Today every
      session does (no direct path until M2, §8), so it equals `hosted + viewed`; `usage::via_relay`
      is where a direct path must be told apart when it lands.
    - `failed`: failed outgoing attempts by `SessionReasonCode` (§5.2.1): a viewer session that
      ends `failed` without ever being `connected` counts its `reasonCode` (`other` when it has
      none), and a connect refused before a session exists counts `server_unreachable` (not
      registered with the server) or `self_connect` (this device's own ID). Cancelling
      (`ended_by_me`), a drop after connecting and host-side failures are not failed attempts. At
      most 16 codes (the most frequent), each 1–10,000, zero counts left out, `{}` when none.
  - **Never** in a report or in `usage.json`: a time finer than a day, peer IDs, peer names or
    systems, keys or fingerprints, addresses, file names, chat or anything typed, reason text.
- **Storage**: `usage.json` in the data dir (atomic write, mode 0600 on Unix). Session events and
  failures save at once, app minutes every 5 minutes, and the app saves at exit. It keeps today and
  the 34 days before it (34 local days are at most 35 days old in UTC); older days and days after
  today (a clock set back) are dropped. A damaged file is deleted and counting starts over.
  Problem reports (§5.7) read the last 7 days of `failed`, sessions and `relayed`; so that a weekly
  report doesn't empty them, a sent day's three counts stay in `usage.json` (`sent`) until it is 7
  days old. They are never sent again; turning counts off deletes them with the rest.
- **When**: no earlier than 5 minutes after start (never during setup; a new install has nothing
  to send for a week anyway), once 7 days have passed since the last report that settled every
  finished day (or since the first counted day), and only with a finished day waiting. A day is
  finished when it is before today both on this computer and in UTC (in Cambodia yesterday goes
  out after 07:00, so the admin never receives its own today) and no session that connected that
  day is still running (its minutes would still grow, and a re-sent day replaces the stored one).
  A report that would pass 16 KB sends the oldest days that fit, then the rest right after a `204`.
- **Answers**: `204` (any 2xx) = stored; the sent days are deleted. `400 {"error":"…"}` = the report
  is wrong; the error is logged and those days are deleted too, so a bad report never loops.
  `429` (with `Retry-After` in seconds, at most 7 days, kept across restarts), `5xx`, any other
  status, a redirect or no answer = the days stay for later: at most one attempt per launch, and
  after a failure no other attempt that local day. Re-sending a day replaces it on the admin, so a
  retry after a lost answer is safe. Nothing blocks the UI; failures are only a log line.
- **Off**: Settings › General › Privacy › *Send anonymous usage counts* (`Settings.usageCounts`, on
  by default, also for settings files written before it existed). Off stops counting and sending
  at once and deletes `usage.json` (pending days and install id); the answer to a report already on
  its way is ignored. *See what is sent* lists the fields in plain words and shows
  `get_usage_report`: the next report exactly as it would be sent and today's counts so far, both
  built by the code that sends them.

### 5.7 Problem reports (Report a Problem…)

So someone at a school can tell KOOMPI what went wrong, even from a lab with no internet during
class. Owner decision 2026-12-12. The admin's side and its contract are in the onelab repository
(`docs/problems.md`); this app follows it exactly. Built and sent from Rust only
(`src-tauri/src/problems.rs`); the UI only collects the person's words.

- **Opening it**: Settings › About › *Report a problem…* on every system, and Help › *Report a
  Problem…* in the macOS menu bar (a `menu-command`, §5.2). There is no KOOMPI phone, email or
  Telegram in the app: the owner hasn't chosen one.
- **The dialog**: *What happened?* (required, 1–2000 characters once trimmed, Khmer counted per
  character, at most 40 lines; a counter under it), *How can KOOMPI reach you?* (phone or Telegram,
  optional, at most 120 characters, one line), *Include my Remote ID* (off by default, shows the
  ID) and *See what's sent*, which shows `preview_problem_report`'s JSON: the report Send would
  queue, built by the code that sends it (only `written` changes, to the moment of Send). Under it:
  where reports go and that one written offline waits, or, in a build that never sends, that Send
  keeps it on this computer; and how many earlier reports wait. After Send a toast says *Report
  sent* or *Report saved* (sent once online).
- **Where**: `POST https://dash.lab.koompi.com/api/public/problems`, fixed at compile time like
  §5.6 (`option_env!("KR_PROBLEMS_URL")`; empty = never send). **Development builds** never send to
  that address, even when it is named: only to a `KR_PROBLEMS_URL` set when they were built, e.g.
  `KR_PROBLEMS_URL=http://127.0.0.1:3000/api/public/problems pnpm tauri dev`. Without one their
  reports stay queued and the dialog says so. They also use their own queue file, so the installed
  app never sends a developer's test reports.
- **Request**: as §5.6 (`Content-Type: application/json` exactly, `User-Agent:
  KOOMPI-Remote/<version>`, no cookies, no redirects, 10 s timeout), body at most 16 KiB:
  ```json
  {"schema":1,"id":"6f1c2b9e-4d3a-4b8e-9c1f-2a7e5d0b3c11","product":"remote",
   "written":"2026-12-12T09:30:00Z","language":"km",
   "what":"The other computer shows a black screen after I connect.",
   "contact":"Telegram @example_user",
   "app":{"version":"0.1.6","os":"Windows 11 (26100)","arch":"x86_64"},
   "details":[["Connection failures (7 days)","peer_offline × 3, handshake_timeout × 1"],
              ["Relay","used by 4 of 4 sessions in 7 days"],["Unattended access","on"],
              ["Last errors","09:28 Couldn't connect: The remote device is offline."]]}
  ```
  - `id`: a random UUID v4 (`uuid` crate), lowercase, made once per report and sent unchanged on
    every retry, so the admin keeps one copy (`200 duplicate`). The preview shows the same id
    Send uses; the next report gets a new one.
  - `written`: when Send was pressed, by this computer's clock, UTC. Any time is valid (school
    clocks are often wrong; the admin flags odd ones), so a report is never refused or dropped for
    it. `language`: the UI's. `what`: line breaks kept as `\n`, tabs as spaces, other control
    characters (category Cc only) removed, trimmed; Khmer's U+200B/C/D (Cf) stay. `contact`: one
    line. Lengths count Unicode code points.
  - `app`: the app's version, the system as Settings › About shows it (at most 80 characters) and
    the CPU architecture.
  - `details`, in plain English whatever the UI language, each value one line of at most 300
    characters (at most 13 rows):
    - *Connection failures (7 days)*: §5.6's `failed` codes over the last 7 days, most frequent
      first (`none`). They are counted only where usage counts count: with the switch off it reads
      `not counted (usage counts are off)`, in a development build `not counted by this build`.
    - *Relay*: how many of the last 7 days' sessions went through the relay (all of them today, §8);
      without counts, `used by every session (no direct connections yet)`.
    - *Unattended access*: `on` when an unattended password is set, else `off`.
    - *Last errors*: the last error messages the UI showed (kept in its memory only, never saved;
      English, without names of people, devices or files): one row each, as OneLab Control sends
      them, for the newest 8, oldest first, `HH:MM text` in UTC (`MM-DD HH:MM` for another day),
      the text cut at 120 characters so the largest report stays under 16 KiB. One row `none`
      without any. Anything shaped like a Remote ID in them becomes `[ID]`.
    - *Remote ID*: this computer's 9 digits, only when *Include my Remote ID* is ticked.
  - **Never**: other devices' IDs or names, addresses, keys, file names, chat or anything else the
    person didn't write in the dialog.
- **Queue**: every limit of the contract is checked before a report is queued (the command rejects
  with English text otherwise). `problems.json` in the data dir (`problems-dev.json` in development
  builds; atomic write, mode 0600 on Unix) keeps at most 20 waiting reports (a new one pushes out
  the oldest) and drops any queued more than 30 days ago. One queued "in the future" (the clock
  was ahead, then corrected) is kept, and its 30 days start again.
- **Sending**: Send queues the report and sends what waits at once; the app tries again 10 s after
  start and then about every hour while anything waits. Oldest first, one round at a time; a round
  stops at the first report that has to wait. The usage-counts switch never stops a problem report.
- **Answers**: `201 {"status":"received"}` or `200 {"status":"duplicate"}` remove the report (a
  `200`/`201` without that body, such as a captive portal's page, counts as no answer). `400
  {"error":"…"}` and `413` drop it (logged; Send then shows *Couldn't send the report*). Anything
  else keeps it for the next try, for up to 30 days, so a wrong address never loses reports: `429`
  and `503` with `Retry-After` in seconds (at most a day) wait that long, across restarts; other
  `5xx`, `401`, `403`, `404`, `415`, a redirect or no answer wait for the next round.

### 5.8 Windows that run as administrator
Windows drops input that a normal program sends to a window running as administrator (UIPI):
the helper sees Windows Terminal (Admin) but cannot click or type in it, and `SendInput`
reports success, so the injector cannot tell. `src-tauri/src/admin.rs` is the way in:

- `get_admin_status` → `mode`: `"not_applicable"` (not Windows, or a `KR_PROFILE` instance), `"on"`,
  `"available"`, or `"standard_account"` (another account's administrator password would start
  the app with that account's data and another ID, so it is not offered).
- `restart_as_admin` (from the host banner, or Settings › Permissions, after a confirmation)
  shows Windows' UAC prompt. No ⇒ `false`, nothing changes. Yes ⇒ this copy ends, sessions
  with it, and the new one (`--after=<pid>`) waits for it to end, then registers the same ID;
  the helper connects again. Without "always" it lasts until the app is closed or updated.
- **Always** (from 0.1.8). Setup asks once, on its own page (`windows/hooks.nsh`): Allow or Not
  now. Updates show no pages, so the app asks once on Home (`ask`), and `restart_as_admin` with
  `always` does the same. Allow registers a scheduled task for that Windows account (highest
  rights, no trigger) and keeps the choice in HKLM (`AdminApps-<SID>`). A normal start then runs
  the task, passes its arguments to the administrator copy and ends; if none appears in 10 s it
  opens normally. `set_admin_always` turns it off (Settings › Permissions); uninstall removes the
  tasks. Two things keep it from giving other programs administrator rights: it is only offered
  to a copy in Program Files, which they cannot replace (so setup installs there and needs an
  administrator), and an administrator copy drops `WEBVIEW2_*` from its environment.
  Setup skips the question when it runs with another account's administrator password.
- Setups before 0.1.8 installed in the user's own folder. The new one closes that copy, and the
  app removes it as that user (`--remove-old-copy`); data and ID stay.
- The administrator copy has its own WebView2 folder (`<app local data>/admin`). A normal
  second start cannot open its single-instance mutex, which the plugin mistakes for "nobody
  runs", so `hand_over_to_admin_copy` passes the arguments on and ends first.
- While a UAC prompt or the lock screen is up, capture fails. kr-media recognises it
  (`MediaError::ScreenBlocked`) and the host waits, however long it takes: the helper's picture
  stands still, then continues in the same session. Other capture errors end it after 10 s.
- **Still out of reach**: the UAC prompt itself (and the lock and sign-in screens), on Windows'
  secure desktop. The person at the computer answers it. Reaching it needs a Windows service
  running as SYSTEM, installed by an administrator.

## 6. UI specification (apps/desktop/src)

Stack: React 19, TypeScript, HeroUI v3 (`@heroui/react`, `@heroui/styles`),
Tailwind v4. **Always use a HeroUI component first**; Tailwind utility classes
only for layout/spacing or when no HeroUI component fits. Compound API
(`Card.Header`, `Modal.Dialog`…), `onPress` not `onClick`, semantic variants.
Theming via HeroUI CSS variables (oklch) in one theme file; light + dark.

Brand: "KOOMPI Remote". Inspired by AnyDesk's *workflow*, not its look — no red
AnyDesk palette, logo, or copied layouts.

Screens (visual direction "Lacquer & Gold Leaf", re-coloured to the KOOMPI brand guidelines: flat
Remote Navy under clear-coat glass, a single Saffron accent only on trust; design system in
`DESIGN.md`, binding brief in
`.impeccable/surfaces/apps-desktop-src.md`):
1. **App frame** — glass title strip: the KOOMPI Remote full logo, REMOTE wordmark in KOOMPI
   lettering after the app icon tile 32 px, in both themes (Settings › About shows KOOMPI logo | REMOTE), tabs (shown once a session exists: Home + one tab per viewer session,
   closable), network status with the verified (saffron) shield, settings. Host-side banner (saffron rim,
   top centre, never hidden or collapsed while anyone is connected): who, permission
   switches, End.
   Window chrome: macOS uses the overlay title bar (`titleBarStyle: "Overlay"`, hidden
   title, native traffic lights inside the strip, `trafficLightPosition {x:18, y:26}` (measured on a
   real build: the buttons' top lands at y − 8 px, so y 26 centres the 12 px buttons on the 48 px
   strip; y 17 sat them 9.5 px high), strip is the drag region via
   `core:window:allow-start-dragging`); Windows and Linux keep native decorations
   (reliable resize/snap on every desktop environment) and the strip acts as the toolbar.
2. **Home**
   - One Connect surface, two equal columns. *Get help* (ទទួលជំនួយ): own ID large in Saffron (navy in light), grouped
     (`123 456 789`), copy, unattended-access state with "Set password".
     *Help someone* (ជួយអ្នកផ្សេង): address input (accepts spaces/dashes,
     autocompletes from contacts/recent), Use password, Connect (primary, ivory pill).
   - *Your devices*: Recent grid (thumbnail, name, ID, menu: connect / add to address
     book / remove) and Address book tab (alias, tags, favourite, search). Online
     tiles are solid with a saffron inlay and a text label, offline tiles translucent.
     `RecentSession.online` is optional: absent/null = presence unknown, no label
     (M1 Rust doesn't send it; additive, no Rust change needed until presence lands).
   - Apple-informed rework (owner feedback on the real first run, 2026-12-10): one Connect surface
     with two columns split by an inset hairline; before an ID exists, muted `••• ••• •••` with
     "Your address appears when you're online" (offline) or "Getting your address…" (online), never an
     endless spinner; disabled Connect is a muted pill in the field's tone, not a grey slab.
   - Notices (at most two, offline first, compact inline): *Can't reach the KOOMPI server* (Settings,
     Try again) and *Allow screen sharing on this Mac* naming only the missing permissions (Later, Open
     System Settings). They replace the old first-run banner and the field-level offline hint.
     "Try again" re-reads `get_local_info` only; Rust already retries the server on its own. An
     immediate re-register would need a new Rust command (optional, not built).
   - No Home dock: Settings is the title-strip gear, Add device is the "+" in the devices header. The
     session dock stays. The tab list is hidden until a session tab exists.
   - Empty device list: line icon, "No recent connections", one sentence, quiet Add device; no inner box.
   - Light theme: Paper surfaces on Canvas with no border or shadow at rest.
3. **Session view** — remote screen on a `<canvas>` over plain near-black (no lattice),
   fit / 1:1, fitted ABOVE the dock's own band so the dock never covers the remote
   screen (a Windows taskbar must stay clickable; owner 2026-12-11, the old floating,
   tucking dock came back right over it). Slim glass dock (40px), bottom centre: peer
   name + verified shield (fingerprint popover) + stats (≥ 1440px), Screen (display,
   quality, fit, fullscreen), Keyboard (special keys, clipboard sync), Chat (unread
   badge), then End in red, set apart. Overlays for connecting / awaiting accept /
   password prompt / identity changed / failed (with retry). Pointer + keyboard capture
   with normalised coords; release all keys on blur. Keyboard exit (no trap): a tap of Esc goes
   to the remote; **holding Esc for 1 s** releases all keys and moves focus to the dock's first
   control (like the browser's own keyboard-lock exit); Ctrl/Shift+Esc pass through unchanged.
   - Glass falls back to opaque KOOMPI Navy with no `backdrop-filter` on
     `html[data-platform="linux"]` (WebKitGTK) and `prefers-reduced-transparency`.
4. **Incoming request** dialog (host) — who, OS, requested permissions as
   switches, Accept (primary) / Dismiss, 30 s countdown.
5. **Settings** — General (name, theme, language-ready strings; Privacy: the usage-counts
   switch with *See what is sent*, §5.6), Security
   (unattended password, always ask, accept incoming, default permissions),
   Network (server), Display (default quality), Permissions (OS status + open
   settings buttons), About (version, ID, key fingerprint, *Report a problem…*, §5.7).

### 6.1 Languages (i18n)
- **Khmer (`km`) is the default**, English (`en`) selectable in Settings › General;
  stored in `Settings.language` (Rust default `"km"`, also for settings files without it).
  Switching applies instantly, no restart. `<html lang>` follows the language.
- All UI strings live in `src/i18n/{km,en}.ts` with an identical typed shape (the TS
  compiler enforces that every key exists in both). No hard-coded user-facing strings.
- Typography (KOOMPI brand): bundled **Lexend** for Latin and **Kantumruy Pro** for Khmer (both OFL,
  via `@fontsource`; work offline); Khmer needs taller line-height (≥ 1.8),
  no letter-spacing/uppercase tricks, and must not be clipped by fixed-height controls.
- Dates/times via `Intl` with `km-KH` / `en-US`. **Peer IDs, fps/kbps and other technical
  numbers stay in Latin digits** in both languages (IDs are typed and read aloud).
- Rust never sends user-facing prose: session reasons are codes (§5.2.1); command errors
  are shown under a translated title with the English detail as secondary text.
- Translations are machine-drafted — a native Khmer speaker must review `km.ts` before release
  (uncertain terms are marked `// REVIEW:`).
- Runtime: `useT()` / `getT()` in `src/i18n/index.ts`; `en.ts` defines the `Strings` shape,
  `km.ts` must satisfy it. Chromium ships no Khmer `Intl` data, so relative times/dates fall
  back to the catalog's own `time.*` strings.

The bridge (`src/lib/bridge/`) exposes typed `invoke`/`listen` wrappers. When
not running inside Tauri (`!("__TAURI_INTERNALS__" in window)`), a **mock
backend** supplies fake data, simulated sessions, an incoming request trigger
and a synthetic video stream, so the UI runs in a normal browser for design work.

### 6.2 More from KOOMPI (software family strip)

Owner decision 2026-12-10: Home shows a quiet "More from KOOMPI" strip promoting the other KOOMPI
software (Lab, Cloud, OS), driven by JSON so the list can change without code.

- **Data:** one file format for every KOOMPI app; schema `docs/koompi-apps.schema.json`. Built-in copy
  `apps/desktop/src/data/koompi-apps.json` ships in the app. Each app hides its own entry by `id`
  (Remote hides `remote`). Icons are not files: the app draws the official star in `star` on a tile in
  `accent` (brand guide › Product family), so a new product needs no image. Card art is separate from
  the list: `koompiArt(id)` in `lib/koompiArt.ts` maps known ids to illustrations bundled in
  `apps/desktop/src/assets/koompi-apps/` (16:9, 960×540 WebP); an id without art shows its tile.
  Home's art is never downloaded, so the Home list cannot add pictures (the products page's can,
  §6.3).
- **Online copy:** `VITE_KOOMPI_APPS_URL`, read at build time, must be an https address on koompi.com or
  a subdomain (CSP `connect-src` allows only those). Unset = no request, built-in list only. Release
  builds take it from `apps/desktop/.env.production`: `https://dash.lab.koompi.com/api/public/koompi-apps.json`,
  served by KOOMPI's admin (the onelab repository, owner decision 2026-12-11), where super admins edit
  the list on KOOMPI Remote › More from KOOMPI. `pnpm dev` doesn't read that file, so development makes no request. The server
  must send `Access-Control-Allow-Origin: *` (or the Tauri origins) for that file. The app fetches at most
  once per 24 h, plain GET with no identifiers, 5 s timeout, 64 KB cap; it validates every entry (schema
  rules plus star-on-accent contrast ≥ 4.5:1 and https koompi.com links only), drops bad entries, keeps
  the last good copy in localStorage, and falls back to the built-in list.
- **App tolerance beyond the schema:** a tagline in one language is shown for both; taglines with control or bidi characters, duplicate ids and redirects are rejected. Author files to the schema (both languages).
- **Always shown:** the strip can't be hidden (owner, 2026-12-12: KOOMPI promotes its products there). Until 0.1.6 a Hide button stored `kr.koompiApps.hidden` in localStorage; the app now clears that key. The cache is `kr.koompiApps.v1`.
- **Links** open in the default browser through `tauri-plugin-opener`, whose capability allows only
  `https://koompi.com` and `https://*.koompi.com`.
- **Layout:** the section shows from the first launch, offline and during setup included (owner, 2026-12-10:
  the built-in list needs no server); only its daily online refresh waits until Home is ready (online, ID shown,
  no permission notice), so setup sends no request. It is a storefront row of editorial cards (owner,
  2026-12-11: HeroUI Card per product, art over name and tagline, on a scroll-snap track; floating arrows
  only while cards overflow; no autoplay) under the devices panel, and Home scrolls to it: `plateFit.ts`
  sizes the devices panel to the first screen as if the strip were not there (`--devices-room`), so the
  strip never costs the tiles. Where the fold lands inside the strip it is nudged to fall above it, under
  its whole header, or 32px or more into the art (plates trimmed by at most 24px, or the panel grown via
  `--devices-fill`). It can't be hidden. See all opens the KOOMPI
  products page.
- **To add a product:** add it on the admin's KOOMPI Products page and turn on **A card on KOOMPI
  Remote's Home** (one list with the products page since 2026-12-18; the admin builds this file from
  it). A card needs KOOMPI or OneLab + one plain word, a reserved accent from the brand guide, Khmer
  and English taglines ≤ 90 characters and a koompi.com link; the admin refuses what the app would
  drop. At each release, refresh the built-in copy from the online file.

### 6.3 KOOMPI products page (products list)

The KOOMPI products page (`features/products/ProductsView.tsx`: See all on Home, View › KOOMPI
Products, Settings › About) lists what KOOMPI makes in three groups: software, schools, computers.
Owner decision 2026-12-11: like More from KOOMPI, it is driven by JSON that can change online.

- **Data:** one document with both languages; schema `docs/koompi-products.schema.json`, built-in
  copy `apps/desktop/src/data/koompi-products.json`, read by `lib/koompiProducts.ts`. Each product has
  `id`, `group`, `name` (KOOMPI + a plain word), `url` (https on koompi.com or a subdomain, or
  koompi.cloud itself), an optional `tile` (star on accent, ≥ 4.5:1; used for software only; schools
  keep the neutral icon tile, computers none), an optional `fromUsd` (whole dollars: "From $X", for
  schools "per Ministation") and `text.en` / `text.km` (`description` ≤ 300 characters, up to 4
  `facts` ≤ 40). 1 to 24 products. Within a group the page keeps the file's order; a group with no
  products has no section; the prices note (no date) sits under the last section when a product has
  a price. Version 2 (owner decision 2026-12-18) adds an optional `photo` per product: `url`, a path
  on the list's own server (`/api/public/koompi-products/photos/{id}-{16 hex}.jpg` or `.png`), and its
  `width` and `height`. Version 1 has no `photo`; the admin serves both.
- **Online copy:** `VITE_KOOMPI_PRODUCTS_URL`, with the same rules as `VITE_KOOMPI_APPS_URL` (§6.2:
  https on koompi.com or a subdomain, read at build time, unset = no request). Release builds use
  `https://dash.lab.koompi.com/api/public/koompi-products-v2.json` (`.env.production`; before
  2026-12-18 `koompi-products.json`, version 1), served by KOOMPI's
  admin (the onelab repository, `docs/products-list.md`), where super admins edit both lists. The page
  asks when it opens, only once Home is ready (setup sends no request), at most once per 24 h, with the
  strip's download code (`lib/koompiLists.ts`: plain GET, no cookies or referrer, no redirects, 5 s,
  64 KB cap). The server sends `Access-Control-Allow-Origin: *` and keeps the file compact; a file over
  64 KB is ignored.
- **Validation:** field by field. A bad entry is dropped and a repeated id keeps the first; the whole
  document is ignored for a `schemaVersion` other than 1 or 2, an unknown top-level key, a malformed
  `updated`, no `products`, 0 or more than 24 entries, or no entry left. Text is trimmed and rendered
  as text (no control characters, bidi overrides or isolates, U+FEFF); a product with one language
  shows it for both. Links are checked again before they open (`isProductUrl`,
  `lib/productLinks.ts`), and the opener's scope allows only koompi.com, its subdomains and koompi.cloud.
- **Cards:** built like More from KOOMPI's (2026-12-18): a 16:9 picture on top that leans in on hover,
  the name with an arrow out, then price, description, facts and the site it opens. With no picture,
  the product's tile (software) or an outline icon sits in the middle of the same space, so cards in a
  row line up; OneLab, alone in its group, puts its picture beside the words.
- **Pictures:** a `photo` that breaks a rule is left out and the product keeps its tile (a `photo` in
  a version 1 document is an unknown key: the product is dropped). The admin writes each picture 16:9,
  at most 960×540. The card shows it (`lib/productPhotos.ts`): fetched from the list's own server only (the path resolved
  against `VITE_KOOMPI_PRODUCTS_URL`, same origin, `isKoompiUrl`), with the list's download rules
  (plain GET, no cookies or referrer, no redirects, 5 s) and a 256 KB cap, only a JPEG or PNG whose
  bytes match its path, shown from memory as a `blob:` URL (CSP `img-src 'self' blob: data:`;
  `connect-src` already allows koompi.com). A path holds the picture's hash, so the admin serves it
  immutable and the web view's cache keeps it between launches. Offline or a bad answer: the tile,
  and the page tries again on the next visit. Lab, Cloud and OS show Home's bundled art
  (`koompiArt`, the `art` the parser adds) while their picture loads, when it can't load, and when the
  list is version 1 (the built-in copy can't name pictures); a version 2 list without a picture for
  them means none, so their tile shows. Card art on Home (§6.2) is still never downloaded.
- **Offline or a bad file:** the built-in copy shows at once; the last download that validated is
  kept in localStorage (`kr.koompiProducts.v2`; an app updated from before 2026-12-18 shows its
  `kr.koompiProducts.v1` copy until the first version 2 list comes, which it asks for at once) and
  shown from then on; a failed or invalid download changes nothing on screen.
- **Self-check:** `pnpm check:lists` runs the validator's cases (`lib/koompiProducts.check.ts`,
  pictures and their addresses included), and the built-in copy must pass them all.
- **To change a product:** edit it on the admin (the admin refuses what the app would drop). At each
  release, refresh the built-in copy from the online file.

## 7. Dev workflow

```sh
# server (add `-- --ws 127.0.0.1:8080` for the WebSocket listener; clients then use ws://127.0.0.1:8080)
cargo run -p kr-server
# app (two instances, two IDs)
cd apps/desktop && pnpm tauri dev
KR_PROFILE=b pnpm tauri dev      # second instance (use a different dev port via tauri.conf override if needed)
# headless
cargo run -p kr-cli -- host --server 127.0.0.1:47800
cargo run -p kr-cli -- view 123456789 --password secret --save-frames /tmp/kr
# UI only, in browser with mock backend
cd apps/desktop && pnpm dev   # http://localhost:1420
# a pretend computer for the mobile app (no real screen or input), server on :47810
cargo run -p kr-mobile --example demo_host
```
macOS: the app (and the terminal running `kr-cli host`) needs Screen Recording
and Accessibility permission.

## 8. Roadmap

- **M1 (now)**: relay-based sessions, JPEG tiles, mouse/keyboard, text clipboard,
  chat, accept prompt + unattended password, address book, recent sessions.
- **M2**: H.264 (openh264) + WebCodecs decode, adaptive bitrate; file transfer;
  direct LAN connection (mDNS discovery) and UDP hole punching; fingerprint
  verification UI in the address book; TLS on the raw-TCP rendezvous channel (done for
  `wss://` behind an HTTPS proxy, §2.1); **longer IDs**
  (9-digit key-derived IDs are ~30 bits: grindable in minutes, and with first-come
  binding a legitimate newcomer can be refused once ~30k devices exist — the app must
  offer a fresh identity on a pre-Online `IdConflict`); **PAKE** (e.g. SPAKE2/OPAQUE)
  bound to the Noise handshake hash so an impostor never learns the password; priority
  lane so Input/Pong aren't queued behind large video frames; per-IP pre-auth limits.
- **M3**: audio, multi-monitor grid view, session recording, Windows/Linux
  installers & signing, self-hosted server docs for KOOMPI Cloud, native-speaker review of `km.ts`.
