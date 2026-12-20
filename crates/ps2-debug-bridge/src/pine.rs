//! PCSX2 PINE (Protocol for Instrumentation of Emulators) IPC binary client.
//! Supports Unix domain sockets on Linux/macOS (`$XDG_RUNTIME_DIR/pcsx2.sock`, `/tmp/pcsx2.sock`)
//! and TCP (`127.0.0.1:28011`) on Windows and fallback configurations.
//! Wire format & opcodes verified against PCSX2 PINE specification.

use std::fmt;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Default PCSX2 PINE TCP port on Windows.
pub const PINE_DEFAULT_PORT: u16 = 28011;
/// Reply status byte indicating success (`IPC_OK`).
pub const PINE_STATUS_OK: u8 = 0x00;

/// Verified PCSX2 PINE command opcodes.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PineOpcode {
    Read8 = 0x00,
    Read16 = 0x01,
    Read32 = 0x02,
    Read64 = 0x03,
    Write8 = 0x04,
    Write16 = 0x05,
    Write32 = 0x06,
    Write64 = 0x07,
    Version = 0x08,
    SaveState = 0x09,
    LoadState = 0x0A,
    Title = 0x0B,
    GameId = 0x0C,
    Uuid = 0x0D,
    GameVersion = 0x0E,
    Status = 0x0F,
}

/// Core emulator runtime state reported by `PineOpcode::Status` (`0x0F`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmuStatus {
    Running,
    Paused,
    Shutdown,
    Unknown(u32),
}

impl EmuStatus {
    pub const fn from_u32(raw: u32) -> Self {
        match raw {
            0 => Self::Running,
            1 => Self::Paused,
            2 => Self::Shutdown,
            other => Self::Unknown(other),
        }
    }
}

#[derive(Debug)]
pub enum PineError {
    Io(std::io::Error),
    RemoteFailure(u8),
    MalformedReply(&'static str),
}

impl fmt::Display for PineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "PINE I/O error: {e}"),
            Self::RemoteFailure(code) => write!(f, "PCSX2 PINE rejected request (status=0x{code:02X})"),
            Self::MalformedReply(msg) => write!(f, "malformed PINE reply: {msg}"),
        }
    }
}

impl std::error::Error for PineError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::RemoteFailure(_) | Self::MalformedReply(_) => None,
        }
    }
}

impl From<std::io::Error> for PineError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

/// Encodes a length-prefixed PINE binary packet: `[total_len_u32_le, opcode_u8, payload...]`.
pub fn encode_pine_packet(opcode: PineOpcode, payload: &[u8]) -> Vec<u8> {
    let total_len = (4 + 1 + payload.len()) as u32;
    let mut buf = Vec::with_capacity(total_len as usize);
    buf.extend_from_slice(&total_len.to_le_bytes());
    buf.push(opcode as u8);
    buf.extend_from_slice(payload);
    buf
}

/// Decodes a length-prefixed PINE reply body (excluding the 4-byte length prefix),
/// validating `status == 0x00` and returning the payload slice.
pub fn decode_pine_reply(body: &[u8]) -> Result<&[u8], PineError> {
    let Some((&status, payload)) = body.split_first() else {
        return Err(PineError::MalformedReply("empty reply body"));
    };
    if status != PINE_STATUS_OK {
        return Err(PineError::RemoteFailure(status));
    }
    Ok(payload)
}

fn decode_pine_string(payload: &[u8]) -> Result<String, PineError> {
    if payload.len() < 4 {
        return Err(PineError::MalformedReply("missing string length"));
    }
    let str_len = u32::from_le_bytes(payload[0..4].try_into().unwrap()) as usize;
    let end = 4usize
        .checked_add(str_len)
        .ok_or(PineError::MalformedReply("string length overflow"))?;
    let data = payload
        .get(4..end)
        .ok_or(PineError::MalformedReply("string length exceeds packet"))?;
    let trimmed = match data.iter().position(|&b| b == 0) {
        Some(nul) => &data[..nul],
        None => data,
    };
    Ok(String::from_utf8_lossy(trimmed).into_owned())
}

/// Returns candidate PCSX2 PINE Unix domain socket paths on Linux/macOS in priority order.
pub fn default_unix_socket_paths() -> Vec<PathBuf> {
    let mut paths = Vec::with_capacity(3);
    if let Ok(xdg) = std::env::var("XDG_RUNTIME_DIR") {
        if !xdg.is_empty() {
            paths.push(PathBuf::from(xdg).join("pcsx2.sock"));
        }
    }
    if let Ok(tmp) = std::env::var("TMPDIR") {
        if !tmp.is_empty() {
            let p = PathBuf::from(tmp).join("pcsx2.sock");
            if !paths.contains(&p) {
                paths.push(p);
            }
        }
    }
    let fallback = PathBuf::from("/tmp/pcsx2.sock");
    if !paths.contains(&fallback) {
        paths.push(fallback);
    }
    paths
}

enum PineTransport {
    Tcp(TcpStream),
    #[cfg(unix)]
    Unix(UnixStream),
}

impl Read for PineTransport {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Self::Tcp(s) => s.read(buf),
            #[cfg(unix)]
            Self::Unix(s) => s.read(buf),
        }
    }
}

impl Write for PineTransport {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        match self {
            Self::Tcp(s) => s.write(buf),
            #[cfg(unix)]
            Self::Unix(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Self::Tcp(s) => s.flush(),
            #[cfg(unix)]
            Self::Unix(s) => s.flush(),
        }
    }
}

/// Synchronous IPC client talking directly to PCSX2's built-in PINE server (TCP or Unix socket).
pub struct PineClient {
    stream: PineTransport,
}

impl PineClient {
    pub fn connect(port: u16, timeout: Duration) -> Result<Self, PineError> {
        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let stream = TcpStream::connect_timeout(&addr, timeout)?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        stream.set_nodelay(true)?;
        Ok(Self {
            stream: PineTransport::Tcp(stream),
        })
    }

    #[cfg(unix)]
    pub fn connect_unix(path: &Path, timeout: Duration) -> Result<Self, PineError> {
        let stream = UnixStream::connect(path)?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        Ok(Self {
            stream: PineTransport::Unix(stream),
        })
    }

    #[cfg(not(unix))]
    pub fn connect_unix(_path: &Path, _timeout: Duration) -> Result<Self, PineError> {
        Err(PineError::Io(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "Unix domain sockets are only supported on Unix targets",
        )))
    }

    /// Connects to PCSX2 PINE using platform defaults: tries Unix sockets on Linux/macOS
    /// (`$XDG_RUNTIME_DIR/pcsx2.sock`, `/tmp/pcsx2.sock`) before falling back to TCP `127.0.0.1:28011`.
    pub fn connect_default() -> Result<Self, PineError> {
        let timeout = Duration::from_millis(500);
        #[cfg(unix)]
        {
            for sock in default_unix_socket_paths() {
                if sock.exists() {
                    if let Ok(client) = Self::connect_unix(&sock, timeout) {
                        return Ok(client);
                    }
                }
            }
        }
        Self::connect(PINE_DEFAULT_PORT, timeout)
    }

    fn transact(&mut self, opcode: PineOpcode, payload: &[u8]) -> Result<Vec<u8>, PineError> {
        let pkt = encode_pine_packet(opcode, payload);
        self.stream.write_all(&pkt)?;

        let mut len_buf = [0u8; 4];
        self.stream.read_exact(&mut len_buf)?;
        let total_len = u32::from_le_bytes(len_buf) as usize;
        if !(5..=1_048_576).contains(&total_len) {
            return Err(PineError::MalformedReply("invalid reply packet length"));
        }

        let mut body = vec![0u8; total_len - 4];
        self.stream.read_exact(&mut body)?;
        let data = decode_pine_reply(&body)?;
        Ok(data.to_vec())
    }

    pub fn read_u32(&mut self, ee_addr: u32) -> Result<u32, PineError> {
        let data = self.transact(PineOpcode::Read32, &ee_addr.to_le_bytes())?;
        if data.len() < 4 {
            return Err(PineError::MalformedReply("expected 4 bytes for Read32"));
        }
        Ok(u32::from_le_bytes(data[0..4].try_into().unwrap()))
    }

    pub fn write_u32(&mut self, ee_addr: u32, value: u32) -> Result<(), PineError> {
        let mut payload = [0u8; 8];
        payload[0..4].copy_from_slice(&ee_addr.to_le_bytes());
        payload[4..8].copy_from_slice(&value.to_le_bytes());
        let _ = self.transact(PineOpcode::Write32, &payload)?;
        Ok(())
    }

    pub fn status(&mut self) -> Result<EmuStatus, PineError> {
        let data = self.transact(PineOpcode::Status, &[])?;
        if data.len() < 4 {
            return Err(PineError::MalformedReply("expected 4 bytes for Status"));
        }
        Ok(EmuStatus::from_u32(u32::from_le_bytes(
            data[0..4].try_into().unwrap(),
        )))
    }

    pub fn version(&mut self) -> Result<String, PineError> {
        let data = self.transact(PineOpcode::Version, &[])?;
        decode_pine_string(&data)
    }

    pub fn game_title(&mut self) -> Result<String, PineError> {
        let data = self.transact(PineOpcode::Title, &[])?;
        decode_pine_string(&data)
    }

    pub fn game_uuid(&mut self) -> Result<String, PineError> {
        let data = self.transact(PineOpcode::Uuid, &[])?;
        decode_pine_string(&data)
    }
}
