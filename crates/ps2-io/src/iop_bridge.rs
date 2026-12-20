//! Emotion Engine client for RustedPS2's native pure-Rust IOP bridge (`rps2-core.irx`).
//!
//! Shares the 16-byte aligned packet headers and FNV-1a burst verification directly with
//! `ps2-iop::ring` (zero duplicated wire definitions).

pub use ps2_iop::ring::{
    core_op, fnv1a_32, service_id, status, CoreInfoReply, Rps2PacketHeader, RPS2_PROTO_MAGIC,
    RPS2_PROTO_VERSION,
};

use crate::sif_rpc::SifError;

/// Errors produced by RustedPS2's native EE↔IOP bridge client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BridgeError {
    Sif(SifError),
    BufferTooSmall,
    BadMagic,
    ProtocolError(i32),
}

impl From<SifError> for BridgeError {
    #[inline]
    fn from(err: SifError) -> Self {
        Self::Sif(err)
    }
}

/// Maximum burst payload supported by `rps2-core.irx` (`4096 - 32 = 4064` bytes per RPC call).
pub const CORE_BRIDGE_BUF_BYTES: usize = 4096;
pub const CORE_BRIDGE_MAX_PAYLOAD: usize =
    CORE_BRIDGE_BUF_BYTES - core::mem::size_of::<Rps2PacketHeader>();

/// Formats an echo burst request packet into `buf`, returning total encoded bytes (`header + payload`).
pub fn encode_echo_burst(seq: u32, payload: &[u8], buf: &mut [u8]) -> Result<usize, BridgeError> {
    let hdr_sz = core::mem::size_of::<Rps2PacketHeader>();
    if payload.len() > CORE_BRIDGE_MAX_PAYLOAD || buf.len() < hdr_sz + payload.len() {
        return Err(BridgeError::BufferTooSmall);
    }
    let hdr = Rps2PacketHeader::new(seq, payload.len() as u32);
    unsafe {
        core::ptr::write_unaligned(buf.as_mut_ptr().cast::<Rps2PacketHeader>(), hdr);
    }
    buf[hdr_sz..hdr_sz + payload.len()].copy_from_slice(payload);
    Ok(hdr_sz + payload.len())
}

/// Validates an echo burst reply packet against the original `seq` and `payload` checksum.
pub fn verify_echo_reply(seq: u32, payload: &[u8], reply_buf: &[u8]) -> bool {
    let hdr_sz = core::mem::size_of::<Rps2PacketHeader>();
    if reply_buf.len() < hdr_sz + payload.len() {
        return false;
    }
    let hdr = unsafe { core::ptr::read_unaligned(reply_buf.as_ptr().cast::<Rps2PacketHeader>()) };
    hdr.is_valid()
        && hdr.status == status::OK
        && hdr.seq == seq
        && hdr.payload_len == payload.len() as u32
        && hdr.checksum == fnv1a_32(payload)
        && &reply_buf[hdr_sz..hdr_sz + payload.len()] == payload
}

#[cfg(target_arch = "mips")]
pub mod hw {
    use core::mem::size_of;
    use core::ptr::read_unaligned;

    use ps2_hal::syscall::{flush_cache, CacheOp};

    use super::{
        core_op, encode_echo_burst, service_id, verify_echo_reply, BridgeError, CoreInfoReply,
        CORE_BRIDGE_BUF_BYTES,
    };
    use crate::sif_rpc_hw::hw::{AlignedDmaBuf, SifRpcClient};

    static CORE_CLIENT: SifRpcClient = SifRpcClient::new();
    static CORE_TX: AlignedDmaBuf<[u8; CORE_BRIDGE_BUF_BYTES]> =
        AlignedDmaBuf::new([0; CORE_BRIDGE_BUF_BYTES]);
    static CORE_RX: AlignedDmaBuf<[u8; CORE_BRIDGE_BUF_BYTES]> =
        AlignedDmaBuf::new([0; CORE_BRIDGE_BUF_BYTES]);

    /// Binds to RustedPS2's native `rps2-core.irx` RPC server (`0x5250_0001`).
    pub fn bind_core_bridge() -> Result<bool, BridgeError> {
        Ok(CORE_CLIENT.bind_once(service_id::CORE_BRIDGE)?)
    }

    /// Queries live IOP RAM size, free heap, max contiguous block, and hardware clock ticks.
    pub fn query_core_info() -> Result<CoreInfoReply, BridgeError> {
        let reply_len = size_of::<CoreInfoReply>();
        let reply = CORE_TX.with_uncached(|_, tx_phys| {
            CORE_RX.with_uncached(|rx_uc, rx_phys| {
                CORE_CLIENT.call_uncached(
                    service_id::CORE_BRIDGE,
                    core_op::QUERY_INFO,
                    tx_phys,
                    16,
                    rx_phys,
                    reply_len,
                )?;
                Ok::<CoreInfoReply, BridgeError>(unsafe {
                    read_unaligned(rx_uc.cast::<CoreInfoReply>())
                })
            })
        })?;
        if reply.magic != super::RPS2_PROTO_MAGIC {
            return Err(BridgeError::BadMagic);
        }
        Ok(reply)
    }

    /// Sends a bounded burst payload (up to 4064 bytes) to `rps2-core.irx` and verifies the
    /// echoed bytes + IOP-computed FNV-1a checksum.
    pub fn echo_burst(seq: u32, payload: &[u8]) -> Result<bool, BridgeError> {
        CORE_TX.with_cached(|tx, tx_phys| {
            let total = encode_echo_burst(seq, payload, tx)?;
            let aligned_len = (total + 15) & !15;
            flush_cache(CacheOp::WritebackDcache);
            CORE_RX.with_uncached(|rx_uc, rx_phys| {
                CORE_CLIENT.call_uncached(
                    service_id::CORE_BRIDGE,
                    core_op::ECHO_BURST,
                    tx_phys,
                    aligned_len,
                    rx_phys,
                    aligned_len,
                )?;
                let rx_slice = unsafe { core::slice::from_raw_parts(rx_uc.cast::<u8>(), total) };
                Ok(verify_echo_reply(seq, payload, rx_slice))
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echo_burst_roundtrip_verifies_header_and_checksum() {
        let mut buf = [0u8; 512];
        let payload = b"RustedPS2 native IOP burst transfer payload";
        let total = encode_echo_burst(42, payload, &mut buf).unwrap();
        assert_eq!(total, core::mem::size_of::<Rps2PacketHeader>() + payload.len());

        // Simulate IOP updating checksum in-place.
        let mut hdr = unsafe { core::ptr::read_unaligned(buf.as_ptr().cast::<Rps2PacketHeader>()) };
        hdr.checksum = fnv1a_32(payload);
        unsafe { core::ptr::write_unaligned(buf.as_mut_ptr().cast::<Rps2PacketHeader>(), hdr) };

        assert!(verify_echo_reply(42, payload, &buf[..total]));
        assert!(!verify_echo_reply(43, payload, &buf[..total]));
    }
}
