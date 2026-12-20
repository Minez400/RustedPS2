//! Emotion Engine client for RustedPS2's native pure-Rust USB 1.1 OHCI bridge (`rps2-usb.irx`).

pub use ps2_iop::ring::{service_id, status, RPS2_PROTO_MAGIC};
pub use ps2_iop::usb_proto::{
    usb_flags, usb_op, UsbBulkReq, UsbControlReq, UsbInfoReply, UsbPortReq, UsbXferReply,
    USB_MAX_XFER_BYTES, USB_RPC_BUF_BYTES,
};

#[cfg(target_arch = "mips")]
pub mod hw {
    use core::mem::size_of;
    use core::ptr::{read_unaligned, write_volatile};

    use super::{
        service_id, status, usb_op, UsbInfoReply, UsbPortReq, UsbXferReply, RPS2_PROTO_MAGIC,
        USB_RPC_BUF_BYTES,
    };
    use crate::iop_bridge::BridgeError;
    use crate::sif_rpc_hw::hw::{AlignedDmaBuf, SifRpcClient};

    static USB_CLIENT: SifRpcClient = SifRpcClient::new();
    static USB_TX: AlignedDmaBuf<[u8; USB_RPC_BUF_BYTES]> =
        AlignedDmaBuf::new([0; USB_RPC_BUF_BYTES]);
    static USB_RX: AlignedDmaBuf<[u8; USB_RPC_BUF_BYTES]> =
        AlignedDmaBuf::new([0; USB_RPC_BUF_BYTES]);

    /// Binds to RustedPS2's native `rps2-usb.irx` RPC server (`0x5250_0004`).
    pub fn bind_usb_bridge() -> Result<bool, BridgeError> {
        Ok(USB_CLIENT.bind_once(service_id::USB_HOST_BRIDGE)?)
    }

    /// Queries OHCI controller revision, port count, and live root hub port statuses.
    pub fn query_usb_info() -> Result<UsbInfoReply, BridgeError> {
        let reply = USB_TX.with_uncached(|_, tx_phys| {
            USB_RX.with_uncached(|rx_uc, rx_phys| {
                USB_CLIENT.call_uncached(
                    service_id::USB_HOST_BRIDGE,
                    usb_op::QUERY_INFO,
                    tx_phys,
                    16,
                    rx_phys,
                    size_of::<UsbInfoReply>(),
                )?;
                Ok::<UsbInfoReply, BridgeError>(unsafe {
                    read_unaligned(rx_uc.cast::<UsbInfoReply>())
                })
            })
        })?;
        if reply.magic != RPS2_PROTO_MAGIC {
            return Err(BridgeError::BadMagic);
        }
        Ok(reply)
    }

    /// Resets and enables root hub port `port` (`0` or `1`).
    pub fn reset_usb_port(port: u32) -> Result<u16, BridgeError> {
        let req = UsbPortReq {
            magic: RPS2_PROTO_MAGIC,
            port,
            _reserved: [0; 2],
        };
        let reply = USB_TX.with_uncached(|tx_uc, tx_phys| {
            unsafe { write_volatile(tx_uc.cast::<UsbPortReq>(), req) };
            USB_RX.with_uncached(|rx_uc, rx_phys| {
                USB_CLIENT.call_uncached(
                    service_id::USB_HOST_BRIDGE,
                    usb_op::PORT_RESET,
                    tx_phys,
                    size_of::<UsbPortReq>(),
                    rx_phys,
                    size_of::<UsbXferReply>(),
                )?;
                Ok::<UsbXferReply, BridgeError>(unsafe {
                    read_unaligned(rx_uc.cast::<UsbXferReply>())
                })
            })
        })?;
        if reply.magic != RPS2_PROTO_MAGIC {
            return Err(BridgeError::BadMagic);
        }
        if reply.status != status::OK {
            return Err(BridgeError::ProtocolError(reply.status));
        }
        Ok(reply.actual_len)
    }
}
