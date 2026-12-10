//! Length-delimited framing: `u32` big-endian length prefix + payload.
//!
//! Shared by the client and `kr-server` so both ends agree on limits.

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio_util::codec::LengthDelimitedCodec;

use crate::NetError;

/// Max frame on the rendezvous control connection. Control messages are tiny;
/// a small cap keeps a misbehaving peer from making either side buffer megabytes.
pub const CONTROL_MAX_FRAME_LEN: usize = 64 * 1024;

/// Max size of the single `RelayHello` frame on a relay socket.
pub const RELAY_HELLO_MAX_LEN: usize = 1024;

/// Codec for the rendezvous control connection (`ClientMsg` / `ServerMsg`).
pub fn control_codec() -> LengthDelimitedCodec {
    LengthDelimitedCodec::builder()
        .length_field_type::<u32>()
        .big_endian()
        .max_frame_length(CONTROL_MAX_FRAME_LEN)
        .new_codec()
}

/// Read exactly one frame into `buf` (replacing its contents) without reading
/// any byte beyond the frame (no internal buffering), so the stream can be
/// handed to something else afterwards — the relay relies on this.
///
/// Returns `Ok(false)` on a clean EOF before the first length byte.
pub async fn read_frame<R: AsyncRead + Unpin>(
    r: &mut R,
    max_len: usize,
    buf: &mut Vec<u8>,
) -> Result<bool, NetError> {
    let mut len = [0u8; 4];
    let mut got = 0;
    while got < len.len() {
        let n = r.read(&mut len[got..]).await?;
        if n == 0 {
            if got == 0 {
                return Ok(false);
            }
            return Err(NetError::Protocol(
                "connection closed inside a frame header".into(),
            ));
        }
        got += n;
    }
    let n = u32::from_be_bytes(len) as usize;
    if n > max_len {
        return Err(NetError::FrameTooLarge(n));
    }
    buf.clear();
    buf.resize(n, 0);
    r.read_exact(buf).await.map_err(|e| {
        if e.kind() == std::io::ErrorKind::UnexpectedEof {
            NetError::Protocol("connection closed inside a frame".into())
        } else {
            NetError::Io(e)
        }
    })?;
    Ok(true)
}

/// Write one frame (does not flush).
pub async fn write_frame<W: AsyncWrite + Unpin>(w: &mut W, payload: &[u8]) -> Result<(), NetError> {
    let len = u32::try_from(payload.len()).map_err(|_| NetError::FrameTooLarge(payload.len()))?;
    w.write_all(&len.to_be_bytes()).await?;
    w.write_all(payload).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn roundtrip_and_limits() {
        let (mut a, mut b) = tokio::io::duplex(1024);
        write_frame(&mut a, b"hello").await.unwrap();
        write_frame(&mut a, b"").await.unwrap();
        write_frame(&mut a, &[0u8; 100]).await.unwrap();
        drop(a);
        let mut buf = Vec::new();
        assert!(read_frame(&mut b, 64, &mut buf).await.unwrap());
        assert_eq!(buf, b"hello");
        assert!(read_frame(&mut b, 64, &mut buf).await.unwrap());
        assert!(buf.is_empty());
        assert!(matches!(
            read_frame(&mut b, 64, &mut buf).await,
            Err(NetError::FrameTooLarge(100))
        ));
    }

    #[tokio::test]
    async fn clean_and_unclean_eof() {
        let (a, mut b) = tokio::io::duplex(64);
        drop(a);
        let mut buf = Vec::new();
        assert!(!read_frame(&mut b, 64, &mut buf).await.unwrap());

        let (mut a, mut b) = tokio::io::duplex(64);
        a.write_all(&[0, 0, 0, 10, 1, 2]).await.unwrap();
        drop(a);
        assert!(matches!(
            read_frame(&mut b, 64, &mut buf).await,
            Err(NetError::Protocol(_))
        ));
    }
}
