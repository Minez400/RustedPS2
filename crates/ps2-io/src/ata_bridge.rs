//! Emotion Engine client for RustedPS2's native pure-Rust ATA HDD bridge (`rps2-ata.irx`).

pub use ps2_iop::ata_proto::{
    ata_flags, ata_op, AtaIdentifyReply, AtaSectorReply, AtaSectorReq, ATA_MAX_BURST_SECTORS,
    ATA_RPC_BUF_BYTES, ATA_SECTOR_BYTES,
};
pub use ps2_iop::ring::{service_id, status, RPS2_PROTO_MAGIC};

/// Helper that extracts the trimmed ASCII model name from an [`AtaIdentifyReply`].
pub fn model_str(reply: &AtaIdentifyReply) -> &str {
    core::str::from_utf8(&reply.model).unwrap_or("").trim()
}

#[cfg(target_arch = "mips")]
pub mod hw {
    use core::mem::size_of;
    use core::ptr::{read_unaligned, write_volatile};

    use super::{
        ata_op, service_id, status, AtaIdentifyReply, AtaSectorReply, AtaSectorReq,
        ATA_MAX_BURST_SECTORS, ATA_RPC_BUF_BYTES, ATA_SECTOR_BYTES, RPS2_PROTO_MAGIC,
    };
    use crate::iop_bridge::BridgeError;
    use crate::sif_rpc_hw::hw::{AlignedDmaBuf, SifRpcClient};

    static ATA_CLIENT: SifRpcClient = SifRpcClient::new();
    static ATA_TX: AlignedDmaBuf<[u8; ATA_RPC_BUF_BYTES]> =
        AlignedDmaBuf::new([0; ATA_RPC_BUF_BYTES]);
    static ATA_RX: AlignedDmaBuf<[u8; ATA_RPC_BUF_BYTES]> =
        AlignedDmaBuf::new([0; ATA_RPC_BUF_BYTES]);

    /// Binds to RustedPS2's native `rps2-ata.irx` RPC server (`0x5250_0003`).
    pub fn bind_ata_bridge() -> Result<bool, BridgeError> {
        Ok(ATA_CLIENT.bind_once(service_id::ATA_BLOCK_BRIDGE)?)
    }

    /// Probes ATA drive `drive` (`0` = master, `1` = slave) via `IDENTIFY DEVICE`.
    pub fn identify_ata(drive: u8) -> Result<AtaIdentifyReply, BridgeError> {
        let req = AtaSectorReq {
            magic: RPS2_PROTO_MAGIC,
            drive: drive & 1,
            sector_count: 0,
            flags: 0,
            lba: 0,
            seq: 0,
            _reserved: [0; 3],
        };
        let reply = ATA_TX.with_uncached(|tx_uc, tx_phys| {
            unsafe { write_volatile(tx_uc.cast::<AtaSectorReq>(), req) };
            ATA_RX.with_uncached(|rx_uc, rx_phys| {
                ATA_CLIENT.call_uncached(
                    service_id::ATA_BLOCK_BRIDGE,
                    ata_op::IDENTIFY,
                    tx_phys,
                    size_of::<AtaSectorReq>(),
                    rx_phys,
                    size_of::<AtaIdentifyReply>(),
                )?;
                Ok::<AtaIdentifyReply, BridgeError>(unsafe {
                    read_unaligned(rx_uc.cast::<AtaIdentifyReply>())
                })
            })
        })?;
        if reply.magic != RPS2_PROTO_MAGIC {
            return Err(BridgeError::BadMagic);
        }
        Ok(reply)
    }

    /// Reads `count` sectors (`1..=8`) from `lba` into `dst` (must be `>= count * 512` bytes).
    pub fn read_ata_sectors(
        drive: u8,
        lba: u64,
        count: u8,
        dst: &mut [u8],
    ) -> Result<u16, BridgeError> {
        let n = usize::from(count);
        let bytes = n * ATA_SECTOR_BYTES;
        if n == 0 || n > ATA_MAX_BURST_SECTORS || dst.len() < bytes {
            return Err(BridgeError::BufferTooSmall);
        }
        let req = AtaSectorReq {
            magic: RPS2_PROTO_MAGIC,
            drive: drive & 1,
            sector_count: count,
            flags: 0,
            lba,
            seq: 0,
            _reserved: [0; 3],
        };
        let hdr_sz = size_of::<AtaSectorReply>();
        ATA_TX.with_uncached(|tx_uc, tx_phys| {
            unsafe { write_volatile(tx_uc.cast::<AtaSectorReq>(), req) };
            ATA_RX.with_uncached(|rx_uc, rx_phys| {
                ATA_CLIENT.call_uncached(
                    service_id::ATA_BLOCK_BRIDGE,
                    ata_op::READ_SECTORS,
                    tx_phys,
                    size_of::<AtaSectorReq>(),
                    rx_phys,
                    hdr_sz + bytes,
                )?;
                let rx_bytes = rx_uc.cast::<u8>();
                let reply = unsafe { read_unaligned(rx_bytes.cast::<AtaSectorReply>()) };
                if reply.magic != RPS2_PROTO_MAGIC {
                    return Err(BridgeError::BadMagic);
                }
                if reply.status != status::OK {
                    return Err(BridgeError::ProtocolError(reply.status));
                }
                let got = (usize::from(reply.sectors_done) * ATA_SECTOR_BYTES).min(bytes);
                let src = unsafe { core::slice::from_raw_parts(rx_bytes.add(hdr_sz), got) };
                dst[..got].copy_from_slice(src);
                Ok(reply.sectors_done)
            })
        })
    }
}
