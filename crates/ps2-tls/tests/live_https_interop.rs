//! Manual live HTTPS/TLS 1.3 interoperability probe against real production servers
//! (`cargo test -p ps2-tls --test live_https_interop -- --ignored --nocapture`).

use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use ps2_tls::{NetStream, TlsBuffers, TlsConfig, TlsError, TlsRng, TlsStream, TlsVerifyMode};

struct StdTcp(TcpStream);

impl NetStream for StdTcp {
    fn read_chunk(&mut self, dst: &mut [u8], timeout_ms: u32) -> Result<usize, TlsError> {
        let _ = self.0.set_read_timeout(Some(Duration::from_millis(u64::from(timeout_ms))));
        match self.0.read(dst) {
            Ok(n) => Ok(n),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                Err(TlsError::Timeout)
            }
            Err(_) => Err(TlsError::Io),
        }
    }

    fn write_chunk(&mut self, src: &[u8]) -> Result<usize, TlsError> {
        self.0.write(src).map_err(|_| TlsError::Io)
    }
}

fn fetch_https_head(host: &str, path: &str) -> (ps2_tls::CipherSuite, String) {
    let addr = (host, 443)
        .to_socket_addrs()
        .expect("dns")
        .next()
        .expect("addr");
    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(6)).expect("tcp connect");
    let mut bufs = Box::new(TlsBuffers::new());
    let mut rng = TlsRng::from_hardware_entropy();
    let cfg = TlsConfig {
        server_name: host,
        alpn: &[b"http/1.1"],
        verify: TlsVerifyMode::RequireHostname,
    };
    let mut tls = TlsStream::connect(StdTcp(tcp), cfg, &mut rng, &mut bufs)
        .unwrap_or_else(|e| panic!("TLS 1.3 handshake failed for {host}: {e:?}"));
    let suite = tls.cipher_suite();
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: RustedPS2/1.0 (PlayStation 2)\r\nAccept: text/html,*/*\r\nConnection: close\r\n\r\n"
    );
    tls.write_all(req.as_bytes()).expect("tls write");
    let mut out = Vec::new();
    let mut tmp = [0u8; 2048];
    while out.len() < 4096 {
        match tls.read(&mut tmp, 4000) {
            Ok(0) => break,
            Ok(n) => out.extend_from_slice(&tmp[..n]),
            Err(TlsError::Timeout) if !out.is_empty() => break,
            Err(e) => panic!("TLS read failed for {host}: {e:?}"),
        }
    }
    let first_line = String::from_utf8_lossy(&out)
        .lines()
        .next()
        .unwrap_or("")
        .to_string();
    (suite, first_line)
}

#[test]
#[ignore = "requires live internet access"]
fn live_tls13_interop_against_modern_https_sites() {
    for (host, path) in [
        ("example.com", "/"),
        ("pt.wikipedia.org", "/wiki/PlayStation_2"),
        ("news.ycombinator.com", "/"),
        ("lite.cnn.com", "/"),
        ("text.npr.org", "/"),
        ("html.duckduckgo.com", "/html/"),
    ] {
        let (suite, status) = fetch_https_head(host, path);
        println!("[OK] https://{host}{path} -> {suite:?} | {status}");
        assert!(
            status.starts_with("HTTP/1.1 "),
            "expected HTTP/1.1 status from {host}, got: {status}"
        );
    }
}
