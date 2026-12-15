//! `kr-server` — KOOMPI Remote rendezvous + relay server.
//!
//! ```text
//! kr-server [--rendezvous 0.0.0.0:47800] [--relay 0.0.0.0:47801] [--public-relay-host HOST]
//!           [--ws 0.0.0.0:8080 [--trusted-proxy CIDR]... [--public-url wss://HOST[:PORT]]
//!                              [--admin-token TOKEN]]
//! ```
//! Every flag can also be set through the environment (`KR_RENDEZVOUS`, `KR_RELAY`,
//! `KR_PUBLIC_RELAY_HOST`, `KR_WS`, `KR_TRUSTED_PROXY` (comma-separated), `KR_PUBLIC_URL`,
//! `KR_ADMIN_TOKEN`, ...). Log filtering via `RUST_LOG` (default `info`).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, bail};
use clap::{Parser, ValueEnum};
use kr_net::ServerAddr;
use kr_server::{AdminToken, IpCidr, RateLimit, Server, ServerConfig};

#[derive(Debug, Clone, Copy, ValueEnum)]
enum LogFormat {
    Text,
    Json,
}

#[derive(Debug, Parser)]
#[command(
    name = "kr-server",
    version,
    about = "KOOMPI Remote rendezvous + relay server"
)]
struct Args {
    /// Rendezvous (signalling) listen address.
    #[arg(long, env = "KR_RENDEZVOUS", default_value = "0.0.0.0:47800")]
    rendezvous: SocketAddr,

    /// Relay listen address.
    #[arg(long, env = "KR_RELAY", default_value = "0.0.0.0:47801")]
    relay: SocketAddr,

    /// Relay host name/IP advertised to clients. If unset, clients dial the
    /// relay at the same IP they used for the rendezvous server.
    #[arg(long, env = "KR_PUBLIC_RELAY_HOST")]
    public_relay_host: Option<String>,

    /// Relay port advertised to clients (default: the bound relay port).
    #[arg(long, env = "KR_PUBLIC_RELAY_PORT")]
    public_relay_port: Option<u16>,

    /// Seconds the first relay socket waits for its partner.
    #[arg(long, env = "KR_PAIRING_TIMEOUT", default_value_t = 30)]
    pairing_timeout_secs: u64,

    /// Seconds without traffic before a relayed session is closed.
    #[arg(long, env = "KR_RELAY_IDLE_TIMEOUT", default_value_t = 300)]
    relay_idle_timeout_secs: u64,

    /// Max concurrent connections per client IP (IPv6: per /64).
    #[arg(long, env = "KR_MAX_CONNS_PER_IP", default_value_t = 256)]
    max_conns_per_ip: usize,

    /// New connections per IP: burst size.
    #[arg(long, env = "KR_CONN_RATE_BURST", default_value_t = 60)]
    conn_rate_burst: u32,

    /// New connections per IP: sustained rate per second.
    #[arg(long, env = "KR_CONN_RATE_PER_SEC", default_value_t = 5.0)]
    conn_rate_per_sec: f64,

    /// Connect requests per IP: burst size.
    #[arg(long, env = "KR_CONNECT_RATE_BURST", default_value_t = 20)]
    connect_rate_burst: u32,

    /// Connect requests per IP: sustained rate per second.
    #[arg(long, env = "KR_CONNECT_RATE_PER_SEC", default_value_t = 1.0)]
    connect_rate_per_sec: f64,

    /// Directory for persistent state (ID bindings). Empty = in-memory only.
    #[arg(long, env = "KR_DATA_DIR", default_value = "./kr-data")]
    data_dir: PathBuf,

    /// Days an ID stays bound to its first key after the owner was last seen.
    #[arg(long, env = "KR_BINDING_TTL_DAYS", default_value_t = 180)]
    binding_ttl_days: u64,

    /// Global cap on concurrent connections (rendezvous + relay).
    #[arg(long, env = "KR_MAX_CONNECTIONS", default_value_t = 10_000)]
    max_connections: usize,

    /// Max brokered-but-unpaired connects per target ID (0 = unlimited).
    #[arg(long, env = "KR_MAX_PENDING_PER_TARGET", default_value_t = 4)]
    max_pending_per_target: usize,

    /// Max brokered-but-unpaired connects per (requester, target) (0 = unlimited).
    #[arg(long, env = "KR_MAX_PENDING_PER_PAIR", default_value_t = 2)]
    max_pending_per_pair: usize,

    /// Byte quota per relayed session, both directions (0 = unlimited).
    #[arg(long, env = "KR_RELAY_MAX_BYTES", default_value_t = 0)]
    relay_max_bytes: u64,

    /// Rate limit per relayed session and direction, bytes/s (0 = unlimited).
    #[arg(long, env = "KR_RELAY_MAX_RATE", default_value_t = 0)]
    relay_max_rate: u64,

    /// Absolute maximum relayed session duration in seconds (0 = unlimited).
    #[arg(long, env = "KR_RELAY_MAX_SESSION", default_value_t = 0)]
    relay_max_session_secs: u64,

    /// WebSocket listen address (plain HTTP; terminate TLS in a proxy in front):
    /// GET /v1/rendezvous and /v1/relay upgrade, GET /health answers "ok",
    /// /v1/admin/* is the admin API (with --admin-token). Off unless set, e.g. 0.0.0.0:8080.
    #[arg(long = "ws", env = "KR_WS", value_name = "ADDR")]
    ws: Option<String>,

    /// Proxy address range whose X-Forwarded-For is trusted on the WebSocket
    /// listener (repeatable; env: comma-separated), e.g. 172.30.0.0/16.
    #[arg(
        long = "trusted-proxy",
        env = "KR_TRUSTED_PROXY",
        value_name = "CIDR",
        value_delimiter = ','
    )]
    trusted_proxy: Vec<String>,

    /// Public base URL of the WebSocket listener, wss://host[:port][/base].
    /// Clients connected over WebSocket are sent <base>/v1/relay as the relay.
    #[arg(long, env = "KR_PUBLIC_URL", value_name = "URL")]
    public_url: Option<String>,

    /// Bearer token that turns on the admin API on the WebSocket listener
    /// (GET /v1/admin/stats, GET and DELETE /v1/admin/ids/{id}). At least 32
    /// visible ASCII characters; keep it secret and prefer the env var. Off
    /// (404) unless set.
    #[arg(
        long,
        env = "KR_ADMIN_TOKEN",
        value_name = "TOKEN",
        hide_env_values = true
    )]
    admin_token: Option<String>,

    /// Log output format.
    #[arg(long, env = "KR_LOG_FORMAT", value_enum, default_value_t = LogFormat::Text)]
    log_format: LogFormat,
}

/// `None` for an unset or blank value (empty env vars count as unset).
fn non_blank(v: &Option<String>) -> Option<&str> {
    v.as_deref().map(str::trim).filter(|v| !v.is_empty())
}

impl Args {
    fn config(&self) -> anyhow::Result<ServerConfig> {
        let ws_addr = match non_blank(&self.ws) {
            Some(v) => Some(
                v.parse::<SocketAddr>()
                    .with_context(|| format!("--ws / KR_WS: invalid listen address {v:?}"))?,
            ),
            None => None,
        };
        let trusted_proxies = self
            .trusted_proxy
            .iter()
            .map(|v| v.trim())
            .filter(|v| !v.is_empty())
            .map(|v| v.parse::<IpCidr>().map_err(anyhow::Error::msg))
            .collect::<anyhow::Result<Vec<_>>>()
            .context("--trusted-proxy / KR_TRUSTED_PROXY")?;
        let public_url = match non_blank(&self.public_url) {
            Some(v) => {
                let url = ServerAddr::parse(v).with_context(|| {
                    format!(
                        "--public-url / KR_PUBLIC_URL: expected wss://host[:port][/base], got {v:?}"
                    )
                })?;
                if !url.is_websocket() {
                    bail!(
                        "--public-url / KR_PUBLIC_URL: expected wss://host[:port][/base], got {v:?}"
                    );
                }
                Some(url)
            }
            None => None,
        };
        let admin_token = match non_blank(&self.admin_token) {
            // Never echo the value.
            Some(v) => Some(
                AdminToken::new(v)
                    .map_err(|e| anyhow::anyhow!("--admin-token / KR_ADMIN_TOKEN: {e}"))?,
            ),
            None => None,
        };
        if ws_addr.is_none() && (public_url.is_some() || !trusted_proxies.is_empty()) {
            tracing::warn!("--public-url / --trusted-proxy have no effect without --ws");
        }
        if ws_addr.is_none() && admin_token.is_some() {
            tracing::warn!(
                "--admin-token has no effect without --ws (the admin API is served there)"
            );
        }
        if ws_addr.is_some() && trusted_proxies.is_empty() {
            tracing::info!(
                "no --trusted-proxy: X-Forwarded-For is ignored; behind a proxy every \
                 WebSocket client would share the proxy's per-IP limits"
            );
        }
        Ok(ServerConfig {
            rendezvous_addr: self.rendezvous,
            relay_addr: self.relay,
            public_relay_host: self
                .public_relay_host
                .clone()
                .filter(|h| !h.trim().is_empty()),
            public_relay_port: self.public_relay_port,
            pairing_timeout: Duration::from_secs(self.pairing_timeout_secs.max(1)),
            relay_idle_timeout: Duration::from_secs(self.relay_idle_timeout_secs.max(1)),
            max_conns_per_ip: self.max_conns_per_ip.max(1),
            conn_rate: RateLimit {
                burst: self.conn_rate_burst.max(1),
                per_sec: self.conn_rate_per_sec.max(0.0),
            },
            connect_rate: RateLimit {
                burst: self.connect_rate_burst.max(1),
                per_sec: self.connect_rate_per_sec.max(0.0),
            },
            data_dir: (!self.data_dir.as_os_str().is_empty()).then(|| self.data_dir.clone()),
            binding_ttl: Duration::from_secs(
                self.binding_ttl_days.max(1).saturating_mul(24 * 60 * 60),
            ),
            max_connections: self.max_connections.max(1),
            max_pending_per_target: self.max_pending_per_target,
            max_pending_per_pair: self.max_pending_per_pair,
            relay_max_bytes: self.relay_max_bytes,
            relay_max_rate: self.relay_max_rate,
            relay_max_session: (self.relay_max_session_secs > 0)
                .then(|| Duration::from_secs(self.relay_max_session_secs)),
            ws_addr,
            trusted_proxies,
            public_url,
            admin_token,
            ..ServerConfig::default()
        })
    }
}

fn init_tracing(format: LogFormat) {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let builder = tracing_subscriber::fmt().with_env_filter(filter);
    match format {
        LogFormat::Text => builder.init(),
        LogFormat::Json => builder
            .json()
            .flatten_event(true)
            .with_current_span(true)
            .init(),
    }
}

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

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    init_tracing(args.log_format);
    let cfg = args.config()?;
    let server = Server::bind(cfg.clone()).await.with_context(|| {
        format!(
            "failed to start (rendezvous {}, relay {}, websocket {:?}, data dir {:?})",
            cfg.rendezvous_addr, cfg.relay_addr, cfg.ws_addr, cfg.data_dir
        )
    })?;
    let trusted: Vec<String> = cfg
        .trusted_proxies
        .iter()
        .map(ToString::to_string)
        .collect();
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        protocol = kr_proto::PROTOCOL_VERSION,
        rendezvous = %server.rendezvous_addr(),
        relay = %server.relay_addr(),
        websocket = %server.ws_addr().map(|a| a.to_string()).unwrap_or_else(|| "<off>".into()),
        public_url = %cfg.public_url.as_ref().map(|u| u.to_string()).unwrap_or_else(|| "<same as client's>".into()),
        trusted_proxies = %trusted.join(","),
        admin_api = cfg.admin_token.is_some() && cfg.ws_addr.is_some(),
        public_relay_host = cfg.public_relay_host.as_deref().unwrap_or("<same as rendezvous>"),
        data_dir = %cfg.data_dir.as_deref().map(|d| d.display().to_string()).unwrap_or_else(|| "<memory>".into()),
        "kr-server listening"
    );
    tokio::select! {
        _ = server.run() => {}
        _ = shutdown_signal() => tracing::info!("shutdown signal received; exiting"),
    }
    Ok(())
}
