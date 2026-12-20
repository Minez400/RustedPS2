//! Fixed-capacity zero-allocation UDP datagram socket table (DNS & general UDP).

pub const MAX_UDP_SOCKETS: usize = 4;
const UDP_QUEUE_DEPTH: usize = 2;
const UDP_MAX_DGRAM: usize = 576;

#[derive(Clone, Copy)]
struct UdpDatagram {
    src_ip: [u8; 4],
    src_port: u16,
    len: u16,
    data: [u8; UDP_MAX_DGRAM],
}

impl UdpDatagram {
    const EMPTY: Self = Self {
        src_ip: [0; 4],
        src_port: 0,
        len: 0,
        data: [0; UDP_MAX_DGRAM],
    };
}

pub struct UdpSocketSlot {
    pub in_use: bool,
    pub local_port: u16,
    pub remote_ip: [u8; 4],
    pub remote_port: u16,
    rx_queue: [UdpDatagram; UDP_QUEUE_DEPTH],
    rx_head: usize,
    rx_tail: usize,
    rx_count: usize,
}

impl UdpSocketSlot {
    pub const EMPTY: Self = Self {
        in_use: false,
        local_port: 0,
        remote_ip: [0; 4],
        remote_port: 0,
        rx_queue: [UdpDatagram::EMPTY; UDP_QUEUE_DEPTH],
        rx_head: 0,
        rx_tail: 0,
        rx_count: 0,
    };

    pub fn reset(&mut self) {
        self.in_use = false;
        self.local_port = 0;
        self.remote_ip = [0; 4];
        self.remote_port = 0;
        self.rx_head = 0;
        self.rx_tail = 0;
        self.rx_count = 0;
    }

    #[inline]
    pub const fn has_data(&self) -> bool {
        self.rx_count > 0
    }

    pub fn push_rx(&mut self, src_ip: [u8; 4], src_port: u16, payload: &[u8]) {
        if !self.in_use || self.rx_count >= UDP_QUEUE_DEPTH {
            return;
        }
        if self.remote_port != 0
            && (self.remote_port != src_port || !crate::wire::ipv4_eq(self.remote_ip, src_ip))
        {
            return;
        }
        let take = payload.len().min(UDP_MAX_DGRAM);
        let slot = &mut self.rx_queue[self.rx_head];
        slot.src_ip = src_ip;
        slot.src_port = src_port;
        slot.len = take as u16;
        slot.data[..take].copy_from_slice(&payload[..take]);
        self.rx_head = (self.rx_head + 1) % UDP_QUEUE_DEPTH;
        self.rx_count += 1;
    }

    pub fn pop_rx(&mut self, dst: &mut [u8]) -> Option<usize> {
        if self.rx_count == 0 {
            return None;
        }
        let slot = &self.rx_queue[self.rx_tail];
        let take = usize::from(slot.len).min(dst.len());
        dst[..take].copy_from_slice(&slot.data[..take]);
        self.rx_tail = (self.rx_tail + 1) % UDP_QUEUE_DEPTH;
        self.rx_count -= 1;
        Some(take)
    }
}
