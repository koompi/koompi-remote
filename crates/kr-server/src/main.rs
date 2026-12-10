//! `kr-server` — KOOMPI Remote rendezvous + relay server.
//!
//! ```text
//! kr-server [--rendezvous 0.0.0.0:47800] [--relay 0.0.0.0:47801] [--public-relay-host HOST]
//! ```
//! Every flag can also be set through the environment (`KR_RENDEZVOUS`, `KR_RELAY`,
//! `KR_PUBLIC_RELAY_HOST`, ...). Log filtering via `RUST_LOG` (default `info`).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::Context;
use clap::{Parser, ValueEnum};
use kr_server::{RateLimit, Server, ServerConfig};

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

    /// Log output format.
    #[arg(long, env = "KR_LOG_FORMAT", value_enum, default_value_t = LogFormat::Text)]
    log_format: LogFormat,
}

impl Args {
    fn config(&self) -> ServerConfig {
        ServerConfig {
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
            ..ServerConfig::default()
        }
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
    let cfg = args.config();
    let server = Server::bind(cfg.clone()).await.with_context(|| {
        format!(
            "failed to start (rendezvous {}, relay {}, data dir {:?})",
            cfg.rendezvous_addr, cfg.relay_addr, cfg.data_dir
        )
    })?;
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        protocol = kr_proto::PROTOCOL_VERSION,
        rendezvous = %server.rendezvous_addr(),
        relay = %server.relay_addr(),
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
