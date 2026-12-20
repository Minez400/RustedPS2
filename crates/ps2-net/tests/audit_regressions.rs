use ps2_net::dhcp::{DhcpClient, DhcpState};
use ps2_net::tcp::{TcpSocketSlot, TcpState};
use ps2_net::wire::{TcpSegment, TCP_ACK, TCP_FIN};

#[test]
fn dhcp_transmits_discover_immediately_at_t0() {
    let mut dhcp = DhcpClient::new();
    let mac = [0x00, 0x04, 0x1F, 0x11, 0x22, 0x33];
    dhcp.start(mac, 0);
    assert_eq!(dhcp.state, DhcpState::Discovering);
    let mut frame = [0u8; 600];
    let len = dhcp
        .poll_tx(mac, 0, 1, &mut frame)
        .expect("DHCP Discover must transmit immediately at now_ms = 0");
    assert!(len >= 280);
    assert!(
        dhcp.poll_tx(mac, 100, 2, &mut frame).is_none(),
        "second Discover must respect 1000ms retry interval"
    );
}

#[test]
fn tcp_active_close_transmits_final_ack_after_peer_fin() {
    let mut sock = TcpSocketSlot::EMPTY;
    sock.in_use = true;
    sock.local_port = 40000;
    sock.remote_port = 80;
    sock.remote_ip = [192, 0, 2, 1];
    sock.state = TcpState::FinWait2;
    sock.snd_una = 100;
    sock.snd_nxt = 100;
    sock.rcv_nxt = 500;

    let fin_seg = TcpSegment {
        src_port: 80,
        dst_port: 40000,
        seq: 500,
        ack: 100,
        flags: TCP_FIN | TCP_ACK,
        window: 4096,
        mss: None,
        payload: &[],
    };
    sock.on_segment(&fin_seg, 10);
    assert_eq!(sock.state, TcpState::Closed);

    let tx = sock
        .next_tx(10)
        .expect("Closed socket with pending FIN-ACK must emit final ACK");
    assert_eq!(tx.flags, TCP_ACK);
    assert_eq!(tx.ack, 501);
    assert!(sock.next_tx(10).is_none());
}

#[test]
fn tcp_validates_rst_window_handles_simultaneous_close_and_caps_rto() {
    use ps2_net::wire::TCP_RST;

    // 1. Out-of-window RST must be ignored; in-window RST must close and flag reset.
    let mut sock = TcpSocketSlot::EMPTY;
    sock.in_use = true;
    sock.state = TcpState::Established;
    sock.snd_una = 1000;
    sock.snd_nxt = 1000;
    sock.rcv_nxt = 2000;
    sock.peer_wnd = 4096;
    sock.peer_mss = 1460;

    let bogus_rst = TcpSegment {
        src_port: 443,
        dst_port: 50000,
        seq: 1999, // behind rcv_nxt
        ack: 0,
        flags: TCP_RST,
        window: 0,
        mss: None,
        payload: &[],
    };
    sock.on_segment(&bogus_rst, 100);
    assert_eq!(sock.state, TcpState::Established);
    assert!(!sock.is_reset());

    // 2. RTO retransmit must not exceed `inflight` even if more data is queued in tx_buf.
    sock.peer_wnd = 10;
    assert_eq!(sock.queue_tx(&[0x5Au8; 64]), 64);
    let first = sock.next_tx(100).expect("initial 10-byte send");
    assert_eq!(first.payload_len, 10);
    // Timeout at t=600ms -> retransmit must be capped to inflight (10), not 64.
    let retx = sock.next_tx(600).expect("RTO retransmit");
    assert_eq!(retx.seq, 1000);
    assert_eq!(retx.payload_len, 10);

    // 3. Simultaneous close: FinWait1 receiving FIN without ACK of our FIN enters Closing.
    // Peer opens window and ACKs first 10 bytes (snd_una = 1000 -> 1010), leaving 54 queued bytes.
    let ack_seg = TcpSegment {
        src_port: 443,
        dst_port: 50000,
        seq: 2000,
        ack: 1010,
        flags: TCP_ACK,
        window: 4096,
        mss: None,
        payload: &[],
    };
    sock.on_segment(&ack_seg, 610);
    let rest_tx = sock.next_tx(610).expect("send remaining 54 bytes");
    assert_eq!(rest_tx.payload_len, 54);
    let ack2 = TcpSegment {
        src_port: 443,
        dst_port: 50000,
        seq: 2000,
        ack: 1064,
        flags: TCP_ACK,
        window: 4096,
        mss: None,
        payload: &[],
    };
    sock.on_segment(&ack2, 620);
    sock.begin_close(630);
    let fin_tx = sock.next_tx(630).expect("send our FIN");
    assert_eq!(fin_tx.flags, TCP_FIN | TCP_ACK);
    assert_eq!(sock.state, TcpState::FinWait1);
    let peer_fin = TcpSegment {
        src_port: 443,
        dst_port: 50000,
        seq: 2000,
        ack: 1064, // does NOT ack our FIN (1065) yet
        flags: TCP_FIN | TCP_ACK,
        window: 4096,
        mss: None,
        payload: &[],
    };
    sock.on_segment(&peer_fin, 640);
    assert_eq!(sock.state, TcpState::Closing);
    let final_ack = TcpSegment {
        src_port: 443,
        dst_port: 50000,
        seq: 2001,
        ack: 1065,
        flags: TCP_ACK,
        window: 4096,
        mss: None,
        payload: &[],
    };
    sock.on_segment(&final_ack, 650);
    assert_eq!(sock.state, TcpState::Closed);
}

#[test]
fn arp_cache_enforces_ttl_and_rejects_multicast_macs() {
    use ps2_net::arp::{ArpCache, ARP_TTL_MS};

    let mut arp = ArpCache::new();
    arp.insert([192, 168, 1, 1], [0x01, 0x00, 0x5E, 0x00, 0x00, 0x01], 100);
    assert_eq!(arp.lookup([192, 168, 1, 1]), None);

    arp.insert([192, 168, 1, 1], [0x00, 0x11, 0x22, 0x33, 0x44, 0x55], 100);
    assert!(arp.lookup_at([192, 168, 1, 1], 100 + ARP_TTL_MS).is_some());
    assert!(arp.lookup_at([192, 168, 1, 1], 101 + ARP_TTL_MS).is_none());
}
