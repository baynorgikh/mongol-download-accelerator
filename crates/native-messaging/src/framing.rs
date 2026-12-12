//! Chrome Native Messaging framing: 4 byte урт (native byte order = little-endian x86) + UTF-8 JSON.

use mda_common::protocol::{MAX_INBOUND_MESSAGE, MAX_OUTBOUND_MESSAGE};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

#[derive(Debug)]
pub enum FrameError {
    Eof,
    TooLarge(usize),
    Io(std::io::Error),
}

pub async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> Result<Vec<u8>, FrameError> {
    let mut len = [0u8; 4];
    match r.read_exact(&mut len).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Err(FrameError::Eof),
        Err(e) => return Err(FrameError::Io(e)),
    }
    let n = u32::from_le_bytes(len) as usize;
    if n > MAX_INBOUND_MESSAGE {
        return Err(FrameError::TooLarge(n));
    }
    let mut buf = vec![0u8; n];
    r.read_exact(&mut buf).await.map_err(FrameError::Io)?;
    Ok(buf)
}

pub async fn write_frame<W: AsyncWrite + Unpin>(w: &mut W, json: &[u8]) -> std::io::Result<()> {
    if json.len() > MAX_OUTBOUND_MESSAGE {
        return Err(std::io::Error::other("message too large for Chrome (1 MB)"));
    }
    w.write_all(&(json.len() as u32).to_le_bytes()).await?;
    w.write_all(json).await?;
    w.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn roundtrip() {
        let (mut a, mut b) = tokio::io::duplex(1024);
        write_frame(&mut a, br#"{"x":1}"#).await.unwrap();
        assert_eq!(read_frame(&mut b).await.unwrap(), br#"{"x":1}"#);
        drop(a);
        assert!(matches!(read_frame(&mut b).await, Err(FrameError::Eof)));
    }
    #[tokio::test]
    async fn too_large() {
        let (mut a, mut b) = tokio::io::duplex(64);
        a.write_all(&(10_000_000u32).to_le_bytes()).await.unwrap();
        assert!(matches!(read_frame(&mut b).await, Err(FrameError::TooLarge(_))));
    }
}
