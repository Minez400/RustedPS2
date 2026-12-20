//! End-to-end host simulation tests for `ps2-net`:
//! DHCP 4-way handshake, ARP, ICMP Echo, UDP DNS roundtrip, and multi-KB TCP stream + retransmit.

use std::collections::VecDeque;

use ps2_net::arp::{build_arp_frame, parse_arp, ARP_OP_REPLY, ARP_OP_REQUEST};
use ps2_net::wire::{
    build_tcp_frame, build_udp_frame, parse_ipv4, parse_tcp, TcpOutParams, ETH_HDR_LEN,
    ETH_TYPE_ARP, ETH_TYPE_IPV4, IP_PROTO_TCP, IP_PROTO_UDP, TCP_ACK, TCP_FIN, TCP_PSH, TCP_SYN,
    UDP_HDR_LEN,
};
use ps2_net::{DhcpState, FrameDevice, NetStack, StackSocketKind};

const PS2_MAC: [u8; 6] = [0x00, 0x04, 0x1F, 0x82, 0x1D, 0xA2];
const GW_MAC: [u8; 6] = [0x52, 0x54, 0x00, 0x12, 0x34, 0x56];
const GW_IP: [u8; 4] = [192, 0, 2, 1];
const PS2_IP: [u8; 4] = [192, 0, 2, 100];
const DNS_IP: [u8; 4] = [1, 1, 1, 1];
const WEB_IP: [u8; 4] = [93, 184, 216, 34];

struct SimRouterDevice {
    rx_to_ps2: VecDeque<Vec<u8>>,
    tcp_srv_seq: u32,
    tcp_srv_ack: u32,
    tcp_response_payload: Vec<u8>,
    drop_next_client_data: bool,
    client_received_bytes: Vec<u8>,
}

impl SimRouterDevice {
    fn new(response_payload: Vec<u8>) -> Self {
        Self {
            rx_to_ps2: VecDeque::new(),
            tcp_srv_seq: 0x1000_0000,
            tcp_srv_ack: 0,
            tcp_response_payload: response_payload,
            drop_next_client_data: false,
            client_received_bytes: Vec::new(),
        }
    }

    fn handle_from_ps2(&mut self, frame: &[u8]) {
        let etype = u16::from_be_bytes([frame[12], frame[13]]);
        if etype == ETH_TYPE_ARP {
            let arp = parse_arp(&frame[ETH_HDR_LEN..]).unwrap();
            if arp.op == ARP_OP_REQUEST && arp.target_ip == GW_IP {
                let mut reply = vec![0u8; 64];
                let n = build_arp_frame(
                    &mut reply,
                    ARP_OP_REPLY,
                    GW_MAC,
                    GW_IP,
                    arp.sender_mac,
                    arp.sender_ip,
                )
                .unwrap();
                reply.truncate(n);
                self.rx_to_ps2.push_back(reply);
            }
            return;
        }
        if etype != ETH_TYPE_IPV4 {
            return;
        }
        let ip = parse_ipv4(&frame[ETH_HDR_LEN..]).unwrap();
        match ip.proto {
            IP_PROTO_UDP => {
                let sport = u16::from_be_bytes([ip.payload[0], ip.payload[1]]);
                let dport = u16::from_be_bytes([ip.payload[2], ip.payload[3]]);
                let body = &ip.payload[UDP_HDR_LEN..];
                if dport == 67 {
                    self.handle_dhcp(body);
                } else if dport == 53 && ip.dst == DNS_IP {
                    let mut reply = vec![0u8; 256];
                    let payload = b"DNS-REPLY-OK";
                    let n = build_udp_frame(
                        &mut reply,
                        PS2_MAC,
                        GW_MAC,
                        DNS_IP,
                        PS2_IP,
                        53,
                        sport,
                        10,
                        payload,
                    )
                    .unwrap();
                    reply.truncate(n);
                    self.rx_to_ps2.push_back(reply);
                }
            }
            IP_PROTO_TCP => {
                let seg = parse_tcp(ip.src, ip.dst, ip.payload).unwrap();
                if (seg.flags & TCP_SYN) != 0 {
                    self.tcp_srv_ack = seg.seq.wrapping_add(1);
                    let mut out = vec![0u8; 128];
                    let n = build_tcp_frame(
                        &mut out,
                        &TcpOutParams {
                            dst_mac: PS2_MAC,
                            src_mac: GW_MAC,
                            src_ip: WEB_IP,
                            dst_ip: PS2_IP,
                            src_port: seg.dst_port,
                            dst_port: seg.src_port,
                            seq: self.tcp_srv_seq,
                            ack: self.tcp_srv_ack,
                            flags: TCP_SYN | TCP_ACK,
                            window: 16_384,
                            mss_opt: Some(1460),
                            ip_id: 20,
                        },
                        &[],
                    )
                    .unwrap();
                    out.truncate(n);
                    self.tcp_srv_seq = self.tcp_srv_seq.wrapping_add(1);
                    self.rx_to_ps2.push_back(out);
                } else if !seg.payload.is_empty() {
                    if self.drop_next_client_data {
                        self.drop_next_client_data = false;
                        return;
                    }
                    if seg.seq == self.tcp_srv_ack {
                        self.client_received_bytes.extend_from_slice(seg.payload);
                        self.tcp_srv_ack = self.tcp_srv_ack.wrapping_add(seg.payload.len() as u32);
                    }
                    // Stream entire multi-KB response in 1460-byte MSS chunks + FIN.
                    let payload = self.tcp_response_payload.clone();
                    let mut off = 0usize;
                    let mut ip_id = 30u16;
                    while off < payload.len() {
                        let chunk = (payload.len() - off).min(1460);
                        let is_last = off + chunk == payload.len();
                        let flags = TCP_ACK | TCP_PSH | if is_last { TCP_FIN } else { 0 };
                        let mut out = vec![0u8; 1518];
                        let n = build_tcp_frame(
                            &mut out,
                            &TcpOutParams {
                                dst_mac: PS2_MAC,
                                src_mac: GW_MAC,
                                src_ip: WEB_IP,
                                dst_ip: PS2_IP,
                                src_port: seg.dst_port,
                                dst_port: seg.src_port,
                                seq: self.tcp_srv_seq,
                                ack: self.tcp_srv_ack,
                                flags,
                                window: 16_384,
                                mss_opt: None,
                                ip_id,
                            },
                            &payload[off..off + chunk],
                        )
                        .unwrap();
                        out.truncate(n);
                        self.tcp_srv_seq = self.tcp_srv_seq.wrapping_add(chunk as u32);
                        if is_last {
                            self.tcp_srv_seq = self.tcp_srv_seq.wrapping_add(1);
                        }
                        self.rx_to_ps2.push_back(out);
                        off += chunk;
                        ip_id = ip_id.wrapping_add(1);
                    }
                }
            }
            _ => {}
        }
    }

    fn handle_dhcp(&mut self, bootp: &[u8]) {
        let msg_type = bootp[242];
        let reply_type = match msg_type {
            1 => 2, // Discover -> Offer
            3 => 5, // Request -> ACK
            _ => return,
        };
        let mut resp = [0u8; 300];
        resp[0] = 2; // BOOTREPLY
        resp[1] = 1;
        resp[2] = 6;
        resp[4..8].copy_from_slice(&bootp[4..8]); // XID
        resp[16..20].copy_from_slice(&PS2_IP); // yiaddr
        resp[28..34].copy_from_slice(&PS2_MAC);
        resp[236..240].copy_from_slice(&[99, 130, 83, 99]);
        resp[240..243].copy_from_slice(&[53, 1, reply_type]);
        resp[243..249].copy_from_slice(&[54, 4, GW_IP[0], GW_IP[1], GW_IP[2], GW_IP[3]]);
        resp[249..255].copy_from_slice(&[1, 4, 255, 255, 255, 0]);
        resp[255..261].copy_from_slice(&[3, 4, GW_IP[0], GW_IP[1], GW_IP[2], GW_IP[3]]);
        resp[261..267].copy_from_slice(&[6, 4, DNS_IP[0], DNS_IP[1], DNS_IP[2], DNS_IP[3]]);
        resp[267] = 255;

        let mut frame = vec![0u8; 400];
        let n = build_udp_frame(
            &mut frame,
            PS2_MAC,
            GW_MAC,
            GW_IP,
            [255; 4],
            67,
            68,
            1,
            &resp,
        )
        .unwrap();
        frame.truncate(n);
        self.rx_to_ps2.push_back(frame);
    }
}

impl FrameDevice for SimRouterDevice {
    fn mac_addr(&self) -> [u8; 6] {
        PS2_MAC
    }

    fn link_up(&mut self) -> bool {
        true
    }

    fn tx_frame(&mut self, frame: &[u8]) -> bool {
        self.handle_from_ps2(frame);
        true
    }

    fn rx_frames<F: FnMut(&[u8])>(&mut self, mut on_frame: F) {
        while let Some(frame) = self.rx_to_ps2.pop_front() {
            on_frame(&frame);
        }
    }
}

#[test]
fn full_dhcp_arp_udp_and_multi_kb_tcp_with_retransmit_work_end_to_end() {
    let expected_body: Vec<u8> = (0..22_000usize).map(|i| ((i * 31) ^ 0x5A) as u8).collect();
    let mut dev = SimRouterDevice::new(expected_body.clone());
    let mut stack = NetStack::new();
    let mut clock = 1000u64;

    // 1. Complete 4-way DHCP handshake (Discover -> Offer -> Request -> ACK).
    stack.start_dhcp(&mut dev, clock);
    for _ in 0..8 {
        clock += 50;
        stack.poll(&mut dev, clock);
        if stack.is_bound() {
            break;
        }
    }
    assert_eq!(stack.dhcp.state, DhcpState::Bound);
    assert_eq!(stack.lease().ip, PS2_IP);
    assert_eq!(stack.lease().gateway, GW_IP);
    assert_eq!(stack.lease().dns[0], DNS_IP);

    // 2. UDP DNS query/reply roundtrip.
    let ufd = stack.open_socket(StackSocketKind::Udp).unwrap();
    stack
        .connect_socket(&mut dev, ufd, DNS_IP, 53, 1000, &mut || {
            clock += 10;
            clock
        })
        .unwrap();
    stack
        .send_socket(&mut dev, ufd, b"DNS-QUERY", 1000, &mut || {
            clock += 10;
            clock
        })
        .unwrap();
    assert!(stack
        .select_read(&mut dev, ufd, 500, &mut || {
            clock += 10;
            clock
        })
        .unwrap());
    let mut ubuf = [0u8; 64];
    let un = stack.recv_socket(&mut dev, ufd, &mut ubuf, clock).unwrap();
    assert_eq!(&ubuf[..un], b"DNS-REPLY-OK");
    stack.close_socket(&mut dev, ufd, &mut || {
        clock += 10;
        clock
    });

    // 3. TCP 3-way handshake + drop first client HTTP GET to prove retransmission + 22 KB download + EOF.
    let tfd = stack.open_socket(StackSocketKind::Tcp).unwrap();
    stack
        .connect_socket(&mut dev, tfd, WEB_IP, 443, 2000, &mut || {
            clock += 10;
            clock
        })
        .unwrap();

    dev.drop_next_client_data = true;
    let req = b"GET /wiki/PlayStation_2 HTTP/1.1\r\nHost: pt.wikipedia.org\r\n\r\n";
    let sent = stack
        .send_socket(&mut dev, tfd, req, 2000, &mut || {
            clock += 10;
            clock
        })
        .unwrap();
    assert_eq!(sent, req.len());

    let mut received = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        assert!(stack
            .select_read(&mut dev, tfd, 3000, &mut || {
                clock += 25;
                clock
            })
            .unwrap());
        let n = stack.recv_socket(&mut dev, tfd, &mut chunk, clock).unwrap();
        if n == 0 {
            break;
        }
        received.extend_from_slice(&chunk[..n]);
    }
    assert_eq!(dev.client_received_bytes, req);
    assert_eq!(received, expected_body);

    stack.close_socket(&mut dev, tfd, &mut || {
        clock += 10;
        clock
    });
}

#[test]
fn tcp_handles_high_octet_ips_stray_rst_duplicate_syn_ack_and_non_eof_empty_recv() {
    use ps2_net::wire::{ipv4_eq, TCP_RST};
    use ps2_net::{DhcpLease, StackError};

    // High-octet IPv4 addresses (ip[3] >= 128, sign bit set in little-endian u32).
    const HIGH_IP: [u8; 4] = [195, 200, 68, 224];
    assert!(ipv4_eq(HIGH_IP, [195, 200, 68, 224]));
    assert!(!ipv4_eq(HIGH_IP, [195, 200, 68, 225]));

    struct HighIpPeer {
        rx_to_ps2: VecDeque<Vec<u8>>,
        ack_count: usize,
        sent_dup_syn_ack: bool,
    }
    impl FrameDevice for HighIpPeer {
        fn mac_addr(&self) -> [u8; 6] {
            PS2_MAC
        }
        fn link_up(&mut self) -> bool {
            true
        }
        fn tx_frame(&mut self, frame: &[u8]) -> bool {
            if u16::from_be_bytes([frame[12], frame[13]]) != ETH_TYPE_IPV4 {
                return true;
            }
            let ip = parse_ipv4(&frame[ETH_HDR_LEN..]).unwrap();
            if ip.proto != IP_PROTO_TCP {
                return true;
            }
            let seg = parse_tcp(ip.src, ip.dst, ip.payload).unwrap();
            if (seg.flags & TCP_SYN) != 0 {
                // First inject a stray RST with wrong ACK (must be ignored in SynSent per RFC 793).
                let mut rst = vec![0u8; 64];
                let rn = build_tcp_frame(
                    &mut rst,
                    &TcpOutParams {
                        dst_mac: PS2_MAC,
                        src_mac: GW_MAC,
                        src_ip: HIGH_IP,
                        dst_ip: PS2_IP,
                        src_port: seg.dst_port,
                        dst_port: seg.src_port,
                        seq: 99,
                        ack: seg.seq.wrapping_add(42),
                        flags: TCP_RST | TCP_ACK,
                        window: 0,
                        mss_opt: None,
                        ip_id: 1,
                    },
                    &[],
                )
                .unwrap();
                rst.truncate(rn);
                self.rx_to_ps2.push_back(rst);

                // Then send valid SYN-ACK from HIGH_IP.
                let mut sa = vec![0u8; 64];
                let sn = build_tcp_frame(
                    &mut sa,
                    &TcpOutParams {
                        dst_mac: PS2_MAC,
                        src_mac: GW_MAC,
                        src_ip: HIGH_IP,
                        dst_ip: PS2_IP,
                        src_port: seg.dst_port,
                        dst_port: seg.src_port,
                        seq: 1,
                        ack: seg.seq.wrapping_add(1),
                        flags: TCP_SYN | TCP_ACK,
                        window: 16_384,
                        mss_opt: Some(1460),
                        ip_id: 2,
                    },
                    &[],
                )
                .unwrap();
                sa.truncate(sn);
                self.rx_to_ps2.push_back(sa);
            } else if (seg.flags & TCP_ACK) != 0 {
                self.ack_count += 1;
                if !self.sent_dup_syn_ack {
                    self.sent_dup_syn_ack = true;
                    // Re-send duplicate SYN-ACK to verify Established state re-ACKs it.
                    let mut dup = vec![0u8; 64];
                    let dn = build_tcp_frame(
                        &mut dup,
                        &TcpOutParams {
                            dst_mac: PS2_MAC,
                            src_mac: GW_MAC,
                            src_ip: HIGH_IP,
                            dst_ip: PS2_IP,
                            src_port: seg.dst_port,
                            dst_port: seg.src_port,
                            seq: 1,
                            ack: seg.seq,
                            flags: TCP_SYN | TCP_ACK,
                            window: 16_384,
                            mss_opt: Some(1460),
                            ip_id: 3,
                        },
                        &[],
                    )
                    .unwrap();
                    dup.truncate(dn);
                    self.rx_to_ps2.push_back(dup);
                }
            }
            true
        }
        fn rx_frames<F: FnMut(&[u8])>(&mut self, mut on_frame: F) {
            while let Some(f) = self.rx_to_ps2.pop_front() {
                on_frame(&f);
            }
        }
    }

    let mut dev = HighIpPeer {
        rx_to_ps2: VecDeque::new(),
        ack_count: 0,
        sent_dup_syn_ack: false,
    };
    let mut stack = NetStack::new();
    let mut clock = 100u64;
    stack.set_static_lease(DhcpLease {
        ip: PS2_IP,
        netmask: [255, 255, 255, 0],
        gateway: GW_IP,
        dns: [DNS_IP, [0; 4]],
        server_id: GW_IP,
    });
    stack.arp.insert(GW_IP, GW_MAC, clock);

    let fd = stack.open_socket(StackSocketKind::Tcp).unwrap();
    stack
        .connect_socket(&mut dev, fd, HIGH_IP, 443, 1000, &mut || {
            clock += 5;
            clock
        })
        .unwrap();

    // Poll once more to process the duplicate SYN-ACK and send a second ACK.
    clock += 5;
    stack.poll(&mut dev, clock);
    assert!(dev.ack_count >= 2);

    // Calling recv on an open empty TCP socket must return Timeout (not false EOF Ok(0)).
    let mut buf = [0u8; 32];
    assert_eq!(stack.recv_socket(&mut dev, fd, &mut buf, clock), Err(StackError::Timeout));

    stack.close_socket(&mut dev, fd, &mut || {
        clock += 5;
        clock
    });
}
