//! Check the cleartext Java Edition handshake and initial profile before
//! opening a connection to the local game. Subsequent mod traffic is opaque.
//! The client is always pointed at the guest launcher's loopback address.
use chelauncher_domain::profile::offline_player_uuid;
use std::{
    io::{self, ErrorKind},
    net::{Ipv4Addr, SocketAddrV4},
    time::Duration,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};

fn invalid() -> io::Error {
    io::Error::new(ErrorKind::InvalidData, "Invalid Together login")
}

/// Frame lengths and strings in the initial packets fit in three bytes.
async fn packet<R: AsyncRead + Unpin>(
    src: &mut R,
    prefix: &mut Vec<u8>,
) -> io::Result<std::ops::Range<usize>> {
    let mut size = 0usize;
    for shift in [0, 7, 14] {
        let byte = src.read_u8().await?;
        prefix.push(byte);
        size |= usize::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            if !(1..=1024).contains(&size) {
                return Err(invalid());
            }
            let start = prefix.len();
            prefix.resize(start + size, 0);
            src.read_exact(&mut prefix[start..]).await?;
            return Ok(start..start + size);
        }
    }
    Err(invalid())
}

fn number(bytes: &mut &[u8]) -> io::Result<usize> {
    let mut value = 0;
    for shift in [0, 7, 14] {
        let (&first, rest) = bytes.split_first().ok_or_else(invalid)?;
        *bytes = rest;
        value |= usize::from(first & 127) << shift;
        if first & 128 == 0 {
            return Ok(value);
        }
    }
    Err(invalid())
}

fn string<'a>(bytes: &mut &'a [u8]) -> io::Result<&'a str> {
    let n = number(bytes)?;
    let (value, rest) = bytes.split_at_checked(n).ok_or_else(invalid)?;
    *bytes = rest;
    std::str::from_utf8(value).map_err(|_| invalid())
}

fn host_field(host: &str) -> bool {
    let (address, suffix) = host.split_once('\0').unwrap_or((host, ""));
    matches!(address, "localhost" | "127.0.0.1")
        && (suffix.is_empty()
            || suffix
                .strip_prefix("FML")
                .and_then(|v| v.strip_suffix('\0'))
                .is_some_and(|v| v.len() <= 3 && v.bytes().all(|c| c.is_ascii_digit())))
}

fn profile_tail(protocol: usize, name: &str, tail: &[u8]) -> bool {
    let uuid = offline_player_uuid(name);
    let optional = |b: &[u8]| b == [0] || b.strip_prefix(&[1]) == Some(uuid.as_bytes().as_slice());
    match protocol {
        758 => tail.is_empty(),
        759 => tail == [0],
        760 => tail.strip_prefix(&[0]).is_some_and(optional),
        761..=763 => optional(tail),
        764.. => tail == uuid.as_bytes(),
        _ => false,
    }
}

async fn preamble<R: AsyncRead + Unpin>(src: &mut R, name: &str) -> io::Result<(Vec<u8>, bool)> {
    let mut prefix = Vec::with_capacity(128);
    let first = packet(src, &mut prefix).await?;
    let mut fields = &prefix[first];
    if number(&mut fields)? != 0 {
        return Err(invalid());
    }
    let protocol = number(&mut fields)?;
    if !host_field(string(&mut fields)?) {
        return Err(invalid());
    }
    fields = fields.get(2..).ok_or_else(invalid)?; // destination port
    let intent = number(&mut fields)?;
    if !fields.is_empty() {
        return Err(invalid());
    }
    if intent == 1 {
        // A server-list ping has no identity. Only accept the empty status request.
        let request = packet(src, &mut prefix).await?;
        if prefix[request] != [0] {
            return Err(invalid());
        }
    } else if intent == 2 {
        let login = packet(src, &mut prefix).await?;
        let mut data = &prefix[login];
        if number(&mut data)? != 0
            || string(&mut data)? != name
            || !profile_tail(protocol, name, data)
        {
            return Err(invalid());
        }
    } else {
        return Err(invalid());
    }
    Ok((prefix, intent == 2))
}

pub(super) async fn forward<S: AsyncRead + AsyncWrite + Unpin>(
    mut incoming: S,
    room: &crate::Room,
    name: &str,
) -> io::Result<()> {
    let (prefix, login) = timeout(Duration::from_secs(10), preamble(&mut incoming, name)).await??;
    let mut game = timeout(
        Duration::from_secs(4),
        TcpStream::connect(SocketAddrV4::new(Ipv4Addr::LOCALHOST, room.backend)),
    )
    .await??;
    game.set_nodelay(true)?;
    game.write_all(&prefix).await?;
    let _playing = login.then(|| room.presence.enter(&room.owner, name));
    tokio::io::copy_bidirectional(&mut incoming, &mut game).await?;
    Ok(())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    pub fn login(name: &str) -> Vec<u8> {
        let mut buf = vec![16, 0, 0xff, 5, 9];
        buf.extend(b"127.0.0.1");
        buf.extend([99, 221, 2]);
        buf.push(u8::try_from(name.len() + 18).unwrap());
        buf.push(0);
        buf.push(u8::try_from(name.len()).unwrap());
        buf.extend(name.as_bytes());
        buf.extend(offline_player_uuid(name).as_bytes());
        buf
    }

    #[tokio::test]
    async fn only_invited_identity_and_normal_status_requests() {
        let bytes = login("Friend");
        assert_eq!(
            preamble(&mut bytes.as_slice(), "Friend").await.unwrap(),
            (bytes.clone(), true)
        );
        for name in ["friend", "Friend2", "Host"] {
            assert!(preamble(&mut bytes.as_slice(), name).await.is_err());
        }
        let mut mismatch = bytes.clone();
        *mismatch.last_mut().unwrap() ^= 1;
        assert!(preamble(&mut mismatch.as_slice(), "Friend").await.is_err());
        let mut ping = bytes[..17].to_vec();
        ping[16] = 1;
        ping.extend([1, 0]);
        assert_eq!(
            preamble(&mut ping.as_slice(), "Friend").await.unwrap(),
            (ping, false)
        );
        for bad in [vec![0], vec![0xff; 4], vec![0x81, 8], bytes[..24].to_vec()] {
            assert!(preamble(&mut bad.as_slice(), "Friend").await.is_err());
        }
        assert!(host_field("127.0.0.1\0FML3\0"));
        assert!(!host_field("localhost\0unexpected\0extension"));
    }

    #[test]
    fn supported_offline_client_profiles() {
        let uuid = offline_player_uuid("Friend");
        let u = uuid.as_bytes().as_slice();
        assert!(profile_tail(758, "Friend", &[]));
        assert!(profile_tail(759, "Friend", &[0]));
        assert!(profile_tail(760, "Friend", &[&[0, 1], u].concat()));
        for proto in 761..=763 {
            assert!(profile_tail(proto, "Friend", &[&[1], u].concat()));
            assert!(profile_tail(proto, "Friend", &[0]));
            assert!(!profile_tail(proto, "Other", &[&[1], u].concat()));
        }
        for proto in [764, 767, 774, 777] {
            assert!(profile_tail(proto, "Friend", u));
            assert!(!profile_tail(proto, "Other", u));
            assert!(!profile_tail(proto, "Friend", &[]));
        }
    }
}
