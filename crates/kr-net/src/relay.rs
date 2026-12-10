//! Relay dialer and the high-level "open a secure channel from an offer" helpers.

use std::time::Duration;

use kr_proto::PROTOCOL_VERSION;
use kr_proto::rendezvous::{RelayAddr, RelayHello, RelayRole, RelayToken};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;

use crate::NetError;
use crate::channel::{ChannelOptions, ChannelRole, SecureChannel, establish_channel_with};
use crate::framing::write_frame;
use crate::identity::Identity;
use crate::rendezvous::{ConnectOffer, IncomingOffer};

/// Timeout for the TCP connect to the relay.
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

/// Connect to the relay and send the `RelayHello`. The returned stream is
/// paired with the peer by the relay once the peer arrives (there is no
/// explicit acknowledgement; if pairing times out the relay closes it).
///
/// `relay.host` must be non-empty; offers from [`crate::RendezvousHandle`]
/// always have it filled in.
pub async fn dial_relay(
    relay: &RelayAddr,
    token: &RelayToken,
    role: RelayRole,
) -> Result<TcpStream, NetError> {
    let host = relay.host.trim_start_matches('[').trim_end_matches(']');
    if host.is_empty() || relay.port == 0 {
        return Err(NetError::InvalidAddress(format!(
            "{}:{}",
            relay.host, relay.port
        )));
    }
    let mut stream =
        tokio::time::timeout(RELAY_DIAL_TIMEOUT, TcpStream::connect((host, relay.port)))
            .await
            .map_err(|_| NetError::Timeout("connecting to the relay"))??;
    stream.set_nodelay(true)?;
    let hello = RelayHello {
        version: PROTOCOL_VERSION,
        token: *token,
        role,
    };
    write_frame(&mut stream, &kr_proto::encode(&hello)?).await?;
    stream.flush().await?;
    Ok(stream)
}
