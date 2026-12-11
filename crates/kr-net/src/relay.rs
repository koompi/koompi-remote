//! Relay dialer and the high-level "open a secure channel from an offer" helpers.

use std::time::Duration;

use kr_proto::PROTOCOL_VERSION;
use kr_proto::rendezvous::{RelayAddr, RelayHello, RelayRole, RelayToken};
use tokio::io::AsyncWriteExt;

use crate::NetError;
use crate::channel::{ChannelOptions, ChannelRole, SecureChannel, establish_channel_with};
use crate::framing::write_frame;
use crate::identity::Identity;
use crate::rendezvous::{ConnectOffer, IncomingOffer};
use crate::transport::{self, ServerAddr, Transport};

/// Timeout for connecting to the relay (TCP connect, plus TLS and the
/// WebSocket upgrade for `wss://` relays).
pub const RELAY_DIAL_TIMEOUT: Duration = Duration::from_secs(10);
/// Overall budget for dial + relay pairing + Noise handshake + identity
/// binding. Larger than the server's 30 s pairing timeout so a slow peer is
/// reported by the relay (connection closed) rather than by us.
pub const CHANNEL_OPEN_TIMEOUT: Duration = Duration::from_secs(40);

/// Viewer side: dial the relay as `Initiator`, run the Noise handshake and
/// verify the host proves `offer.target_public_key`.
pub async fn open_viewer_channel(
    offer: &ConnectOffer,
    identity: &Identity,
) -> Result<SecureChannel, NetError> {
    open_viewer_channel_with(offer, identity, ChannelOptions::default()).await
}

/// [`open_viewer_channel`] with [`ChannelOptions`] (e.g. a 64 KiB initial
/// receive limit until the session is authorised).
pub async fn open_viewer_channel_with(
    offer: &ConnectOffer,
    identity: &Identity,
    options: ChannelOptions,
) -> Result<SecureChannel, NetError> {
    tokio::time::timeout(CHANNEL_OPEN_TIMEOUT, async {
        let stream = dial_relay(&offer.relay, &offer.token, RelayRole::Initiator).await?;
        establish_channel_with(
            stream,
            ChannelRole::Initiator,
            identity,
            &offer.target_public_key,
            &offer.token,
            options,
        )
        .await
    })
    .await
    .map_err(|_| NetError::Timeout("opening the secure channel"))?
}

/// Host side: dial the relay as `Responder`, run the Noise handshake and
/// verify the viewer proves `offer.from_public_key`.
pub async fn open_host_channel(
    offer: &IncomingOffer,
    identity: &Identity,
) -> Result<SecureChannel, NetError> {
    open_host_channel_with(offer, identity, ChannelOptions::default()).await
}

/// [`open_host_channel`] with [`ChannelOptions`] (e.g. a 64 KiB initial
/// receive limit until the viewer is authorised).
pub async fn open_host_channel_with(
    offer: &IncomingOffer,
    identity: &Identity,
    options: ChannelOptions,
) -> Result<SecureChannel, NetError> {
    tokio::time::timeout(CHANNEL_OPEN_TIMEOUT, async {
        let stream = dial_relay(&offer.relay, &offer.token, RelayRole::Responder).await?;
        establish_channel_with(
            stream,
            ChannelRole::Responder,
            identity,
            &offer.from_public_key,
            &offer.token,
            options,
        )
        .await
    })
    .await
    .map_err(|_| NetError::Timeout("opening the secure channel"))?
}

/// Connect to the relay (raw TCP or a `ws://` / `wss://` URL) and send the
/// `RelayHello`. The returned stream is paired with the peer by the relay
/// once the peer arrives (there is no explicit acknowledgement; if pairing
/// times out the relay closes it).
///
/// The address must be resolved (non-empty TCP host, non-empty URL); offers
/// from [`crate::RendezvousHandle`] always are.
pub async fn dial_relay(
    relay: &RelayAddr,
    token: &RelayToken,
    role: RelayRole,
) -> Result<Transport, NetError> {
    let addr = match relay {
        RelayAddr::Tcp { host, port } => {
            let host = host.trim().trim_start_matches('[').trim_end_matches(']');
            if host.is_empty() || *port == 0 {
                return Err(NetError::InvalidAddress(relay.to_string()));
            }
            ServerAddr::Tcp {
                host: host.to_string(),
                port: *port,
            }
        }
        RelayAddr::WebSocket { url } => match ServerAddr::parse(url) {
            Ok(addr @ ServerAddr::WebSocket { .. }) => addr,
            _ => return Err(NetError::InvalidAddress(relay.to_string())),
        },
    };
    let (mut stream, _peer_ip) =
        tokio::time::timeout(RELAY_DIAL_TIMEOUT, transport::dial(&addr, ""))
            .await
            .map_err(|_| NetError::Timeout("connecting to the relay"))??;
    let hello = RelayHello {
        version: PROTOCOL_VERSION,
        token: *token,
        role,
    };
    write_frame(&mut stream, &kr_proto::encode(&hello)?).await?;
    stream.flush().await?;
    Ok(stream)
}
