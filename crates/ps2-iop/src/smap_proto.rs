//! Shared EE↔IOP wire protocol for RustedPS2's raw Ethernet frame bridge (`rps2-smap.irx`).
//!
//! Service ID: [`crate::ring::service_id::NET_FRAME_BRIDGE`] (`0x5250_0002`).
//! Every structure is 16-byte aligned for clean EE/IOP SIF DMA bursts.

use crate::ring::RPS2_PROTO_MAGIC;

/// Maximum raw Ethernet II frame size without FCS (14-byte header + 1500-byte MTU + 4-byte VLAN).
pub const SMAP_MAX_ETH_FRAME: usize = 1518;
/// Minimum valid Ethernet II frame header length.
pub const SMAP_MIN_ETH_FRAME: usize = 14;
/// 16-byte aligned single-frame TX RPC buffer size (`16-byte header + 1520-byte body`).
pub const SMAP_TX_BUF_BYTES: usize = 1536;
/// Maximum number of Ethernet frames drained in a single `RX_BATCH` SIF RPC call.
pub const SMAP_RX_MAX_BATCH: usize = 4;
/// 16-byte aligned batch RX RPC buffer size (`16 + 4 * (4 + 1520) = 6112` rounded to `6400`).
pub const SMAP_RX_BATCH_BUF_BYTES: usize = 6400;

/// Operation codes served on [`crate::ring::service_id::NET_FRAME_BRIDGE`].
pub mod smap_op {
    /// Returns live MAC address, PHY link state, and TX/RX/IRQ counters ([`SmapInfoReply`]).
    pub const GET_INFO: i32 = 1;
    /// Transmits one raw Ethernet frame ([`SmapFrameHeader`] + payload) -> [`SmapTxReply`].
    pub const TX_FRAME: i32 = 2;
    /// Drains up to [`super::SMAP_RX_MAX_BATCH`] received frames in one SIF DMA burst.
    pub const RX_BATCH: i32 = 3;
    /// Refreshes PHY link negotiation and updates EMAC3 mode -> [`SmapInfoReply`].
    pub const POLL_LINK: i32 = 4;
}

/// Bit flags reported in [`SmapInfoReply::link_flags`] and [`SmapRxBatchHeader::link_flags`].
pub mod smap_link {
    pub const UP: u16 = 1 << 0;
    pub const SPEED_100M: u16 = 1 << 1;
    pub const FULL_DUPLEX: u16 = 1 << 2;
    pub const HW_READY: u16 = 1 << 3;
    pub const MAC_EEPROM_OK: u16 = 1 << 4;
}

/// Live Ethernet adapter telemetry returned by `GET_INFO` / `POLL_LINK` (64 bytes, 16-byte aligned).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SmapInfoReply {
    pub magic: u32,
    pub driver_version_bcd: u16,
    pub link_flags: u16,
    pub mac: [u8; 6],
    pub phy_addr: u8,
    pub _pad0: u8,
    pub phy_bmsr: u16,
    pub phy_anlpar: u16,
    pub speed_rev: u16,
    pub speed_caps: u16,
    pub tx_frames: u32,
    pub rx_frames: u32,
    pub rx_drops: u32,
    pub tx_errors: u32,
    pub rx_queued: u32,
    pub irq_count: u32,
    pub tx_ring_free: u32,
    pub _reserved: [u32; 3],
}

impl SmapInfoReply {
    #[inline]
    pub const fn is_valid(&self) -> bool {
        self.magic == RPS2_PROTO_MAGIC
    }

    #[inline]
    pub const fn link_up(&self) -> bool {
        (self.link_flags & smap_link::UP) != 0
    }

    #[inline]
    pub const fn is_100m(&self) -> bool {
        (self.link_flags & smap_link::SPEED_100M) != 0
    }

    #[inline]
    pub const fn is_full_duplex(&self) -> bool {
        (self.link_flags & smap_link::FULL_DUPLEX) != 0
    }
}

/// 16-byte header preceding raw Ethernet bytes in a `TX_FRAME` request.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SmapFrameHeader {
    pub magic: u32,
    pub frame_len: u16,
    pub flags: u16,
    pub seq: u32,
    pub _reserved: u32,
}

/// 16-byte reply returned by `TX_FRAME` (piggybacks `rx_queued` to avoid extra polling RPCs).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SmapTxReply {
    pub magic: u32,
    pub status: i32,
    pub tx_frames: u32,
    pub rx_queued: u32,
}

/// 16-byte header preceding packed RX frame records in an `RX_BATCH` reply.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SmapRxBatchHeader {
    pub magic: u32,
    pub frame_count: u16,
    pub link_flags: u16,
    pub remaining_queued: u32,
    pub total_bytes: u32,
}

impl SmapRxBatchHeader {
    #[inline]
    pub const fn to_le_bytes(self) -> [u8; 16] {
        let m = self.magic.to_le_bytes();
        let fc = self.frame_count.to_le_bytes();
        let lf = self.link_flags.to_le_bytes();
        let rq = self.remaining_queued.to_le_bytes();
        let tb = self.total_bytes.to_le_bytes();
        [
            m[0], m[1], m[2], m[3], fc[0], fc[1], lf[0], lf[1], rq[0], rq[1], rq[2], rq[3], tb[0],
            tb[1], tb[2], tb[3],
        ]
    }

    #[inline]
    pub const fn from_le_bytes(b: [u8; 16]) -> Self {
        Self {
            magic: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            frame_count: u16::from_le_bytes([b[4], b[5]]),
            link_flags: u16::from_le_bytes([b[6], b[7]]),
            remaining_queued: u32::from_le_bytes([b[8], b[9], b[10], b[11]]),
            total_bytes: u32::from_le_bytes([b[12], b[13], b[14], b[15]]),
        }
    }
}

/// 4-byte record prefix before each packed Ethernet frame inside an `RX_BATCH` payload.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SmapRxRecordHeader {
    pub frame_len: u16,
    pub flags: u16,
}

/// Rounds `n` up to the next 4-byte boundary.
#[inline]
pub const fn align4(n: usize) -> usize {
    (n + 3) & !3
}

/// Appends one raw Ethernet frame record into `batch_buf` starting at `cursor`.
/// Returns the updated `cursor` on success, or `None` if it does not fit.
pub fn pack_rx_record(batch_buf: &mut [u8], cursor: usize, frame: &[u8]) -> Option<usize> {
    if !(SMAP_MIN_ETH_FRAME..=SMAP_MAX_ETH_FRAME).contains(&frame.len()) {
        return None;
    }
    let rec_hdr = core::mem::size_of::<SmapRxRecordHeader>();
    let padded = align4(frame.len());
    let next = cursor.checked_add(rec_hdr)?.checked_add(padded)?;
    if next > batch_buf.len() {
        return None;
    }
    let len_bytes = (frame.len() as u16).to_le_bytes();
    batch_buf[cursor] = len_bytes[0];
    batch_buf[cursor + 1] = len_bytes[1];
    batch_buf[cursor + 2] = 0;
    batch_buf[cursor + 3] = 0;
    let body = cursor + rec_hdr;
    batch_buf[body..body + frame.len()].copy_from_slice(frame);
    for b in &mut batch_buf[body + frame.len()..next] {
        *b = 0;
    }
    Some(next)
}

/// Iterates over every valid frame slice packed in an `RX_BATCH` reply buffer.
pub fn for_each_rx_frame<F>(batch_buf: &[u8], mut f: F) -> Option<SmapRxBatchHeader>
where
    F: FnMut(&[u8]),
{
    let hdr_sz = core::mem::size_of::<SmapRxBatchHeader>();
    if batch_buf.len() < hdr_sz {
        return None;
    }
    let hdr_bytes: [u8; 16] = batch_buf[..16].try_into().ok()?;
    let hdr = SmapRxBatchHeader::from_le_bytes(hdr_bytes);
    if hdr.magic != RPS2_PROTO_MAGIC {
        return None;
    }
    let limit = (hdr.total_bytes as usize).min(batch_buf.len());
    let mut cursor = hdr_sz;
    let mut count = 0u16;
    while count < hdr.frame_count && cursor + 4 <= limit {
        let len = u16::from_le_bytes([batch_buf[cursor], batch_buf[cursor + 1]]) as usize;
        let body = cursor + 4;
        let padded = align4(len);
        if !(SMAP_MIN_ETH_FRAME..=SMAP_MAX_ETH_FRAME).contains(&len) || body + padded > limit {
            break;
        }
        f(&batch_buf[body..body + len]);
        cursor = body + padded;
        count += 1;
    }
    Some(hdr)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{align_of, size_of};

    #[test]
    fn smap_wire_structs_are_16_byte_aligned() {
        assert_eq!(size_of::<SmapInfoReply>(), 64);
        assert_eq!(align_of::<SmapInfoReply>(), 16);
        assert_eq!(size_of::<SmapFrameHeader>(), 16);
        assert_eq!(align_of::<SmapFrameHeader>(), 16);
        assert_eq!(size_of::<SmapTxReply>(), 16);
        assert_eq!(align_of::<SmapTxReply>(), 16);
        assert_eq!(size_of::<SmapRxBatchHeader>(), 16);
        assert_eq!(align_of::<SmapRxBatchHeader>(), 16);
        assert_eq!(SMAP_TX_BUF_BYTES % 16, 0);
        assert_eq!(SMAP_RX_BATCH_BUF_BYTES % 16, 0);
    }

    #[test]
    fn pack_and_iterate_rx_batch_roundtrips_frames() {
        let mut buf = [0u8; 256];
        let mut cursor = size_of::<SmapRxBatchHeader>();
        let f1 = [0xAAu8; 17];
        let f2 = [0x55u8; 42];
        cursor = pack_rx_record(&mut buf, cursor, &f1).unwrap();
        cursor = pack_rx_record(&mut buf, cursor, &f2).unwrap();

        let hdr = SmapRxBatchHeader {
            magic: RPS2_PROTO_MAGIC,
            frame_count: 2,
            link_flags: smap_link::UP | smap_link::SPEED_100M,
            remaining_queued: 0,
            total_bytes: cursor as u32,
        };
        buf[..16].copy_from_slice(&hdr.to_le_bytes());

        let mut seen = 0usize;
        let mut lens = [0usize; 2];
        let parsed = for_each_rx_frame(&buf, |frame| {
            lens[seen] = frame.len();
            if seen == 0 {
                assert_eq!(frame, &f1);
            } else {
                assert_eq!(frame, &f2);
            }
            seen += 1;
        })
        .unwrap();
        assert_eq!(parsed.frame_count, 2);
        assert_eq!(seen, 2);
        assert_eq!(lens, [17, 42]);
    }
}
