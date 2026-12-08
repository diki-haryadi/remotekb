//! Wire protocol shared by the RemoteKB Mac client and Windows server.
//!
//! A session runs over one TCP connection:
//!
//! 1. Server sends `MAGIC || server_nonce`.
//! 2. Client sends `MAGIC || client_nonce || HMAC(psk, "auth" || nonces)`.
//! 3. Server checks the tag and answers `HMAC(psk, "ok" || nonces)`, so the
//!    client also knows it reached a server holding the same key.
//! 4. Both derive `session_key = HMAC(psk, "key" || nonces)`. Every input event
//!    then travels client→server as a length-prefixed ChaCha20-Poly1305 frame
//!    whose nonce is a strictly increasing counter, so frames cannot be read,
//!    forged, replayed or reordered.
//!
//! The server answers each [`Msg::Ping`] with the single plain byte [`ACK`],
//! which lets the client notice a dead link within seconds.

use std::io::{self, Read, Write};

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

/// TCP port used when none is given.
pub const DEFAULT_PORT: u16 = 24850;
/// Byte the server sends back for every ping.
pub const ACK: u8 = 0x06;

const MAGIC: &[u8; 4] = b"RKB1";
const NONCE_LEN: usize = 32;
const TAG_LEN: usize = 32;
const AEAD_TAG_LEN: usize = 16;
const MAX_FRAME: usize = 256;

/// A mouse button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Button {
    Left = 0,
    Right = 1,
    Middle = 2,
    Back = 3,
    Forward = 4,
}

impl Button {
    fn from_u8(v: u8) -> Option<Self> {
        Some(match v {
            0 => Self::Left,
            1 => Self::Right,
            2 => Self::Middle,
            3 => Self::Back,
            4 => Self::Forward,
            _ => return None,
        })
    }
}

/// One input event, already translated to Windows terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Msg {
    /// A key identified by its Windows set-1 scan code.
    Key {
        scan: u16,
        extended: bool,
        down: bool,
    },
    /// A key identified by its Windows virtual-key code (media keys).
    VirtualKey {
        vk: u16,
        down: bool,
    },
    /// Relative pointer motion in pixels.
    MouseMove {
        dx: i32,
        dy: i32,
    },
    MouseButton {
        button: Button,
        down: bool,
    },
    /// Wheel motion in Windows units (120 = one notch). Positive `vertical`
    /// scrolls up, positive `horizontal` scrolls right.
    Wheel {
        vertical: i32,
        horizontal: i32,
    },
    /// Release every key and button the server is holding down.
    ReleaseAll,
    /// Keep-alive; the server answers with [`ACK`].
    Ping,
}

impl Msg {
    /// Appends the binary form of this message to `out`.
    pub fn encode(&self, out: &mut Vec<u8>) {
        match *self {
            Msg::Key {
                scan,
                extended,
                down,
            } => {
                out.push(1);
                out.extend_from_slice(&scan.to_le_bytes());
                out.push(u8::from(extended) | u8::from(down) << 1);
            }
            Msg::VirtualKey { vk, down } => {
                out.push(2);
                out.extend_from_slice(&vk.to_le_bytes());
                out.push(u8::from(down));
            }
            Msg::MouseMove { dx, dy } => {
                out.push(3);
                out.extend_from_slice(&dx.to_le_bytes());
                out.extend_from_slice(&dy.to_le_bytes());
            }
            Msg::MouseButton { button, down } => {
                out.push(4);
                out.push(button as u8);
                out.push(u8::from(down));
            }
            Msg::Wheel {
                vertical,
                horizontal,
            } => {
                out.push(5);
                out.extend_from_slice(&vertical.to_le_bytes());
                out.extend_from_slice(&horizontal.to_le_bytes());
            }
            Msg::ReleaseAll => out.push(6),
            Msg::Ping => out.push(7),
        }
    }

    /// Parses one message; the whole buffer must be consumed.
    pub fn decode(buf: &[u8]) -> io::Result<Msg> {
        let mut c = Cursor(buf);
        let msg = match c.u8()? {
            1 => {
                let scan = c.u16()?;
                let bits = c.u8()?;
                Msg::Key {
                    scan,
                    extended: bits & 1 != 0,
                    down: bits & 2 != 0,
                }
            }
            2 => Msg::VirtualKey {
                vk: c.u16()?,
                down: c.u8()? != 0,
            },
            3 => Msg::MouseMove {
                dx: c.i32()?,
                dy: c.i32()?,
            },
            4 => {
                let button = Button::from_u8(c.u8()?).ok_or_else(|| invalid("unknown button"))?;
                Msg::MouseButton {
                    button,
                    down: c.u8()? != 0,
                }
            }
            5 => Msg::Wheel {
                vertical: c.i32()?,
                horizontal: c.i32()?,
            },
            6 => Msg::ReleaseAll,
            7 => Msg::Ping,
            _ => return Err(invalid("unknown message type")),
        };
        if !c.0.is_empty() {
            return Err(invalid("trailing bytes in message"));
        }
        Ok(msg)
    }
}

struct Cursor<'a>(&'a [u8]);

impl Cursor<'_> {
    fn take<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        if self.0.len() < N {
            return Err(invalid("truncated message"));
        }
        let (head, rest) = self.0.split_at(N);
        self.0 = rest;
        Ok(head.try_into().expect("length checked"))
    }
    fn u8(&mut self) -> io::Result<u8> {
        Ok(self.take::<1>()?[0])
    }
    fn u16(&mut self) -> io::Result<u16> {
        Ok(u16::from_le_bytes(self.take()?))
    }
    fn i32(&mut self) -> io::Result<i32> {
        Ok(i32::from_le_bytes(self.take()?))
    }
}

fn invalid(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_owned())
}

/// The pre-shared key, derived from the passphrase both sides are given.
#[derive(Clone)]
pub struct Psk([u8; 32]);

impl Psk {
    pub fn from_passphrase(passphrase: &str) -> Self {
        Psk(Sha256::digest(passphrase.as_bytes()).into())
    }

    fn mac(&self, label: &[u8], server_nonce: &[u8], client_nonce: &[u8]) -> HmacSha256 {
        let mut mac =
            <HmacSha256 as Mac>::new_from_slice(&self.0).expect("HMAC takes any key length");
        mac.update(label);
        mac.update(server_nonce);
        mac.update(client_nonce);
        mac
    }

    fn session_cipher(&self, server_nonce: &[u8], client_nonce: &[u8]) -> ChaCha20Poly1305 {
        let key = self
            .mac(b"rkb-key", server_nonce, client_nonce)
            .finalize()
            .into_bytes();
        ChaCha20Poly1305::new(Key::from_slice(&key))
    }
}

fn random_nonce() -> io::Result<[u8; NONCE_LEN]> {
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::getrandom(&mut nonce).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(nonce)
}

fn read_magic(stream: &mut impl Read) -> io::Result<()> {
    let mut magic = [0u8; 4];
    stream.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err(invalid("peer is not a RemoteKB endpoint (bad magic)"));
    }
    Ok(())
}

fn auth_failed() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "authentication failed: keys do not match",
    )
}

/// Runs the client side of the handshake and returns the frame writer.
pub fn client_handshake<S: Read + Write>(stream: &mut S, psk: &Psk) -> io::Result<FrameWriter> {
    read_magic(stream)?;
    let mut server_nonce = [0u8; NONCE_LEN];
    stream.read_exact(&mut server_nonce)?;
    let client_nonce = random_nonce()?;

    let tag = psk
        .mac(b"rkb-auth", &server_nonce, &client_nonce)
        .finalize()
        .into_bytes();
    let mut hello = Vec::with_capacity(4 + NONCE_LEN + TAG_LEN);
    hello.extend_from_slice(MAGIC);
    hello.extend_from_slice(&client_nonce);
    hello.extend_from_slice(&tag);
    stream.write_all(&hello)?;
    stream.flush()?;

    let mut proof = [0u8; TAG_LEN];
    stream.read_exact(&mut proof).map_err(|e| match e.kind() {
        io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset => auth_failed(),
        _ => e,
    })?;
    psk.mac(b"rkb-ok", &server_nonce, &client_nonce)
        .verify_slice(&proof)
        .map_err(|_| auth_failed())?;

    Ok(FrameWriter {
        cipher: psk.session_cipher(&server_nonce, &client_nonce),
        counter: 0,
    })
}

/// Runs the server side of the handshake and returns the frame reader.
pub fn server_handshake<S: Read + Write>(stream: &mut S, psk: &Psk) -> io::Result<FrameReader> {
    let server_nonce = random_nonce()?;
    let mut greeting = Vec::with_capacity(4 + NONCE_LEN);
    greeting.extend_from_slice(MAGIC);
    greeting.extend_from_slice(&server_nonce);
    stream.write_all(&greeting)?;
    stream.flush()?;

    read_magic(stream)?;
    let mut client_nonce = [0u8; NONCE_LEN];
    stream.read_exact(&mut client_nonce)?;
    let mut tag = [0u8; TAG_LEN];
    stream.read_exact(&mut tag)?;
    psk.mac(b"rkb-auth", &server_nonce, &client_nonce)
        .verify_slice(&tag)
        .map_err(|_| auth_failed())?;

    let proof = psk
        .mac(b"rkb-ok", &server_nonce, &client_nonce)
        .finalize()
        .into_bytes();
    stream.write_all(&proof)?;
    stream.flush()?;

    Ok(FrameReader {
        cipher: psk.session_cipher(&server_nonce, &client_nonce),
        counter: 0,
    })
}

fn frame_nonce(counter: u64) -> Nonce {
    let mut nonce = [0u8; 12];
    nonce[4..].copy_from_slice(&counter.to_le_bytes());
    *Nonce::from_slice(&nonce)
}

/// Encrypts and writes messages (client side).
pub struct FrameWriter {
    cipher: ChaCha20Poly1305,
    counter: u64,
}

impl FrameWriter {
    pub fn send(&mut self, stream: &mut impl Write, msg: &Msg) -> io::Result<()> {
        let mut plain = Vec::with_capacity(16);
        msg.encode(&mut plain);
        let sealed = self
            .cipher
            .encrypt(&frame_nonce(self.counter), plain.as_slice())
            .map_err(|_| io::Error::other("encryption failed"))?;
        self.counter += 1;

        let len = u16::try_from(sealed.len()).expect("messages are tiny");
        let mut frame = Vec::with_capacity(2 + sealed.len());
        frame.extend_from_slice(&len.to_be_bytes());
        frame.extend_from_slice(&sealed);
        stream.write_all(&frame)
    }
}

/// Reads and decrypts messages (server side).
pub struct FrameReader {
    cipher: ChaCha20Poly1305,
    counter: u64,
}

impl FrameReader {
    pub fn recv(&mut self, stream: &mut impl Read) -> io::Result<Msg> {
        let mut len = [0u8; 2];
        stream.read_exact(&mut len)?;
        let len = usize::from(u16::from_be_bytes(len));
        if !(AEAD_TAG_LEN + 1..=MAX_FRAME).contains(&len) {
            return Err(invalid("bad frame length"));
        }
        let mut sealed = vec![0u8; len];
        stream.read_exact(&mut sealed)?;
        let plain = self
            .cipher
            .decrypt(&frame_nonce(self.counter), sealed.as_slice())
            .map_err(|_| invalid("frame failed authentication"))?;
        self.counter += 1;
        Msg::decode(&plain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};
    use std::thread;

    const ALL: [Msg; 9] = [
        Msg::Key {
            scan: 0x1E,
            extended: false,
            down: true,
        },
        Msg::Key {
            scan: 0x5B,
            extended: true,
            down: false,
        },
        Msg::VirtualKey {
            vk: 0xAF,
            down: true,
        },
        Msg::MouseMove { dx: -12, dy: 7 },
        Msg::MouseButton {
            button: Button::Forward,
            down: true,
        },
        Msg::MouseButton {
            button: Button::Left,
            down: false,
        },
        Msg::Wheel {
            vertical: -240,
            horizontal: 33,
        },
        Msg::ReleaseAll,
        Msg::Ping,
    ];

    #[test]
    fn messages_round_trip() {
        for msg in ALL {
            let mut buf = Vec::new();
            msg.encode(&mut buf);
            assert_eq!(Msg::decode(&buf).unwrap(), msg);
        }
    }

    #[test]
    fn decode_rejects_garbage() {
        assert!(Msg::decode(&[]).is_err());
        assert!(Msg::decode(&[99]).is_err());
        assert!(Msg::decode(&[3, 1, 2]).is_err());
        assert!(Msg::decode(&[6, 0]).is_err());
    }

    fn run_pair(server_key: &str, client_key: &str) -> (io::Result<Vec<Msg>>, io::Result<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server_psk = Psk::from_passphrase(server_key);
        let server = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            let mut reader = server_handshake(&mut s, &server_psk)?;
            (0..ALL.len()).map(|_| reader.recv(&mut s)).collect()
        });
        let mut c = TcpStream::connect(addr).unwrap();
        let client = client_handshake(&mut c, &Psk::from_passphrase(client_key))
            .and_then(|mut w| ALL.iter().try_for_each(|m| w.send(&mut c, m)));
        drop(c);
        (server.join().unwrap(), client)
    }

    #[test]
    fn matching_keys_carry_messages() {
        let (server, client) = run_pair("rahasia", "rahasia");
        client.unwrap();
        assert_eq!(server.unwrap(), ALL);
    }

    #[test]
    fn wrong_key_is_rejected_on_both_sides() {
        let (server, client) = run_pair("rahasia", "salah");
        assert_eq!(server.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(client.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn tampered_frame_is_rejected() {
        let psk = Psk::from_passphrase("k");
        let (sn, cn) = ([1u8; 32], [2u8; 32]);
        let mut writer = FrameWriter {
            cipher: psk.session_cipher(&sn, &cn),
            counter: 0,
        };
        let mut reader = FrameReader {
            cipher: psk.session_cipher(&sn, &cn),
            counter: 0,
        };
        let mut wire = Vec::new();
        writer.send(&mut wire, &Msg::Ping).unwrap();
        *wire.last_mut().unwrap() ^= 1;
        assert!(reader.recv(&mut wire.as_slice()).is_err());
    }
}
