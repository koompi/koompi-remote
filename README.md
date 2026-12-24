# KOOMPI Remote

Remote desktop for KOOMPI, written in Rust. Connect to any device by its 9-digit
address, with end-to-end encryption, an accept prompt, and optional unattended access.

- **Desktop app**: Tauri v2 + Vite + React + HeroUI v3 (`apps/desktop`)
- **Core**: Rust crates in `crates/` (protocol, networking, capture, input, sessions)
- **Server**: `kr-server` rendezvous + relay (self-hostable)

Read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) for the design, team contract and dev workflow.

## Quick start

```sh
cargo run -p kr-server                 # local rendezvous + relay on :47800/:47801
cd apps/desktop && pnpm install
pnpm tauri dev                         # desktop app
pnpm dev                               # UI only, in a browser, with a mock backend
```

## Installers

- **macOS**: `cd apps/desktop && pnpm tauri build --config '{"bundle":{"createUpdaterArtifacts":false}}'`
  on a Mac (`.app` and `.dmg` in `target/release/bundle/`). A plain `pnpm tauri build`
  also signs the update archive and needs the updater key: release builds follow
  [packaging/RELEASING.md](packaging/RELEASING.md).
- **Windows (x64)**: `packaging/windows/build-in-docker.sh` on macOS or Linux with Docker
  gives `packaging/windows/out/KOOMPI_Remote_x.y.z_x64-setup.exe`: MinGW cross-build packed
  by Tauri's NSIS bundler, the same approach as OneLab Control (formerly KOOMPI Lab). The first run takes about
  10 minutes, later ones a few. `packaging/windows/build-in-docker.sh check` runs Windows
  clippy only. `.github/workflows/build-windows.yml` builds the same on GitHub's Windows
  runners (adds an `.msi`).
- **Linux (x86_64)**: `packaging/linux/build-in-docker.sh` on macOS or Linux with Docker gives
  `packaging/linux/out/KOOMPI_Remote_x.y.z_amd64.AppImage`, one file for every distribution
  (`--packages` adds a `.deb` and an `.rpm`, which don't update themselves). Built on Debian 12,
  so it runs on Debian 12, Ubuntu 24.04, Linux Mint 22, Fedora 37, Arch and newer, not on
  Ubuntu 22.04 (its PipeWire is too old for the screen capture). On Apple silicon it runs
  emulated: 30–60 minutes the first time, minutes after that. How it shares and controls a
  Wayland desktop: [ARCHITECTURE §4.3.2](docs/ARCHITECTURE.md);
  `packaging/linux/portal-check/check.sh` tests that on a headless GNOME.
- Neither Mac nor Windows is signed by Apple or Microsoft yet. The Mac app is signed ad-hoc as a whole
  (`bundle.macOS.signingIdentity: "-"`, from 0.1.6), so the first time macOS says it can't
  verify the app and System Settings › Privacy & Security › Open Anyway opens it. Before
  0.1.6 only the program inside was signed, and macOS called a downloaded copy "damaged"
  with no way to open it. Windows SmartScreen needs More info › Run anyway.

## Running the server behind an HTTPS proxy

`kr-server` can also serve both services over WebSocket on one plain-HTTP port, so it
works behind a single HTTPS address (a reverse proxy or a PaaS such as KOOMPI Cloud).
The proxy terminates TLS and forwards plain HTTP/WebSocket to the server:

```sh
kr-server --ws 0.0.0.0:8080 \
          --trusted-proxy 172.30.0.1/32 \
          --public-url wss://remote.example.org
# same with env vars: KR_WS=0.0.0.0:8080 KR_TRUSTED_PROXY=172.30.0.1/32 KR_PUBLIC_URL=wss://remote.example.org
```

- Routes on the WebSocket port: `GET /v1/rendezvous` and `GET /v1/relay` (WebSocket
  upgrade), `GET /health` (`200 ok`, for the proxy's health check); everything else is 404.
- Clients use the HTTPS address as their server: `wss://remote.example.org` (app
  Settings › Network, or `kr-cli --server wss://remote.example.org ...`). TLS is
  checked against the built-in Mozilla root store. Sessions stay end-to-end encrypted.
- `--trusted-proxy` (repeatable, or comma-separated in `KR_TRUSTED_PROXY`): the
  address range of your proxy. Only connections from it may set the client IP via
  `X-Forwarded-For`, which the per-IP rate limits then use. Without it every client
  would share the proxy's limits; never list ranges that untrusted clients can
  connect from.
- `--public-url`: the public `wss://` base URL; WebSocket clients are sent
  `<url>/v1/relay` as the relay. If unset they reuse the URL they connected with.
- Both sides send WebSocket pings every 25 s, so proxies with idle timeouts (KOOMPI
  Cloud: 150 s) keep connections open.
- The raw TCP ports (47800/47801) keep working for LAN clients; a TCP client and a
  `wss://` client can still connect to each other.
- Proxy requirements: WebSocket upgrade support and binary frames up to 256 KiB
  (the server sends at most 64 KiB per frame).
- Admin API (for KOOMPI's admin dashboard): set `KR_ADMIN_TOKEN` to a secret of at least
  32 visible ASCII characters (e.g. `openssl rand -hex 32`) and the WebSocket port also
  answers `GET /v1/admin/stats` (counts only) and `GET` / `DELETE /v1/admin/ids/{id}`
  (look up or free a stuck ID), each with `Authorization: Bearer <token>`. Keep the token
  in the environment (a file only the server user can read), never on the command line
  or in a default. Unset, those paths are 404. Details in
  [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) §4.2.

### KOOMPI's public server

The app's default server is `wss://koompiremote-nid5.public.koompi.cloud`: the VPS
`koompi-remote-server` in the koompi-x organization on KOOMPI Cloud (Micro, Ubuntu).
`kr-server` runs there under pm2 as the unprivileged user `kr`
(`/opt/koompi-remote/ecosystem.config.js`, data in `/var/lib/koompi-remote`), with the
flags above and the raw TCP ports bound to 127.0.0.1 (they are not reachable from
outside on KOOMPI Cloud).

To check a deployed server end to end (two in-process devices with a fake screen; nothing
real is captured, injected or put on the clipboard):

```sh
KR_REMOTE_SERVER=wss://koompiremote-nid5.public.koompi.cloud \
    cargo test -p kr-session --test remote_smoke -- --ignored --nocapture
```

## Licence

KOOMPI Remote's code is dual-licensed under [MIT](LICENSE-MIT) or
[Apache-2.0](LICENSE-APACHE), at your option. Three exceptions:

- The KOOMPI and KOOMPI Remote names, logos and icons (`apps/desktop/src/assets/brand/`,
  `apps/desktop/src-tauri/icons/`) are KOOMPI's trademarks and are not licensed for
  reuse; a fork must use its own name and logo.
- The Kbach Khmer ornaments (`apps/desktop/src/assets/kbach/`) are © Suon May Sophanith,
  used in KOOMPI Remote with the author's permission
  ([ATTRIBUTION.md](apps/desktop/src/assets/kbach/ATTRIBUTION.md)).
- The KOOMPI product illustrations on Home (`apps/desktop/src/assets/koompi-apps/`) are KOOMPI
  brand imagery and, like the logos, are not licensed for reuse
  ([ATTRIBUTION.md](apps/desktop/src/assets/koompi-apps/ATTRIBUTION.md)).
