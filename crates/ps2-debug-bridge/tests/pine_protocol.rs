use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;
use std::time::Duration;

use ps2_debug_bridge::pine::{
    encode_pine_packet, EmuStatus, PineClient, PineOpcode, PINE_STATUS_OK,
};

fn send_reply(stream: &mut std::net::TcpStream, payload: &[u8]) {
    let total = (4 + 1 + payload.len()) as u32;
    let mut out = Vec::with_capacity(total as usize);
    out.extend_from_slice(&total.to_le_bytes());
    out.push(PINE_STATUS_OK);
    out.extend_from_slice(payload);
    stream.write_all(&out).unwrap();
}

#[test]
fn pine_client_round_trips_status_version_title_and_ee_ram_over_tcp() {
    let pkt = encode_pine_packet(PineOpcode::Read32, &0x0010_0000u32.to_le_bytes());
    assert_eq!(pkt.len(), 9);
    assert_eq!(u32::from_le_bytes(pkt[0..4].try_into().unwrap()), 9);
    assert_eq!(pkt[4], PineOpcode::Read32 as u8);

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
    let port = listener.local_addr().unwrap().port();

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut fake_word: u32 = 0xCAFE_BABE;
        loop {
            let mut len_buf = [0u8; 4];
            if stream.read_exact(&mut len_buf).is_err() {
                break;
            }
            let total = u32::from_le_bytes(len_buf) as usize;
            let mut body = vec![0u8; total - 4];
            stream.read_exact(&mut body).unwrap();
            match body[0] {
                0x0F => send_reply(&mut stream, &0u32.to_le_bytes()), // Running
                0x08 => {
                    let s = b"PCSX2 v2.2.0\0";
                    let mut p = (s.len() as u32).to_le_bytes().to_vec();
                    p.extend_from_slice(s);
                    send_reply(&mut stream, &p);
                }
                0x0B => {
                    let s = b"engine-demo.elf\0";
                    let mut p = (s.len() as u32).to_le_bytes().to_vec();
                    p.extend_from_slice(s);
                    send_reply(&mut stream, &p);
                }
                0x02 => send_reply(&mut stream, &fake_word.to_le_bytes()),
                0x06 => {
                    fake_word = u32::from_le_bytes(body[5..9].try_into().unwrap());
                    send_reply(&mut stream, &[]);
                }
                _ => break,
            }
        }
    });

    let mut client = PineClient::connect(port, Duration::from_secs(2)).expect("connect");
    assert_eq!(client.status().unwrap(), EmuStatus::Running);
    assert_eq!(client.version().unwrap(), "PCSX2 v2.2.0");
    assert_eq!(client.game_title().unwrap(), "engine-demo.elf");
    assert_eq!(client.read_u32(0x0010_2000).unwrap(), 0xCAFE_BABE);
    client.write_u32(0x0010_2000, 0x1234_5678).unwrap();
    assert_eq!(client.read_u32(0x0010_2000).unwrap(), 0x1234_5678);
    drop(client);
    server.join().unwrap();
}

#[cfg(unix)]
#[test]
fn pine_client_supports_unix_domain_socket_and_std_error_trait() {
    use ps2_debug_bridge::pine::PineError;
    use std::os::unix::net::UnixListener;

    // Verify PineError implements std::error::Error cleanly.
    let err: Box<dyn std::error::Error> = Box::new(PineError::RemoteFailure(0xFF));
    assert!(err.to_string().contains("0xFF"));

    let sock_path = std::env::temp_dir().join(format!(
        "rps2_pine_test_{}.sock",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&sock_path);
    let listener = UnixListener::bind(&sock_path).expect("bind unix sock");

    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut len_buf = [0u8; 4];
        stream.read_exact(&mut len_buf).unwrap();
        let total = u32::from_le_bytes(len_buf) as usize;
        let mut body = vec![0u8; total - 4];
        stream.read_exact(&mut body).unwrap();
        assert_eq!(body[0], PineOpcode::Status as u8);
        let reply = [9u8, 0, 0, 0, PINE_STATUS_OK, 1, 0, 0, 0]; // Paused
        stream.write_all(&reply).unwrap();
    });

    let mut client = PineClient::connect_unix(&sock_path, Duration::from_secs(2)).expect("unix connect");
    assert_eq!(client.status().unwrap(), EmuStatus::Paused);
    drop(client);
    server.join().unwrap();
    let _ = std::fs::remove_file(&sock_path);
}
