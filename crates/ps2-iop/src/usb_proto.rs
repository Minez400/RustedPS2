//! Typed EE↔IOP wire protocol for RustedPS2's native USB 1.1 OHCI host bridge (`rps2-usb.irx`).
//!
//! All headers are 16-byte aligned (matching SIF DMA burst granularity) so the IOP drives OHCI
//! hardware schedules (HCCA, EDs, TDs, IRQ 22) while USB class drivers (HID keyboard/mouse,
//! Mass Storage BBB + FAT32) run cleanly at 294 MHz on the Emotion Engine.

/// Maximum data payload transferred in one USB control or bulk/interrupt SIF RPC call.
pub const USB_MAX_XFER_BYTES: usize = 2048;
/// Total 16-byte aligned RPC buffer size (`32`-byte header + `2048`-byte transfer payload).
pub const USB_RPC_BUF_BYTES: usize = 32 + USB_MAX_XFER_BYTES;

/// Operation codes served by [`crate::ring::service_id::USB_HOST_BRIDGE`].
pub mod usb_op {
    /// Queries OHCI controller revision, root hub port count, and live port status bits.
    pub const QUERY_INFO: i32 = 1;
    /// Resets and enables a root hub port (`port = 0` or `1`).
    pub const PORT_RESET: i32 = 2;
    /// Executes a synchronous USB control transfer (SETUP + optional DATA IN/OUT + STATUS).
    pub const CONTROL_XFER: i32 = 3;
    /// Executes a synchronous USB bulk or interrupt IN/OUT transfer.
    pub const BULK_XFER: i32 = 4;
}

/// Direction and speed flags for [`UsbControlReq::flags`] / [`UsbBulkReq::flags`].
pub mod usb_flags {
    /// Transfer direction is Device-to-Host (`IN`). When clear, direction is Host-to-Device (`OUT`).
    pub const DIR_IN: u16 = 1 << 0;
    /// Target device operates at USB 1.1 Low Speed (1.5 Mbps, e.g., keyboards/mice).
    pub const LOW_SPEED: u16 = 1 << 1;
    /// Use DATA1 toggle as the starting packet toggle for bulk/interrupt transfers.
    pub const DATA1_TOGGLE: u16 = 1 << 2;
}

/// Reply returned by [`usb_op::QUERY_INFO`] (48 bytes, 16-byte aligned).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsbInfoReply {
    pub magic: u32,
    pub status: i32,
    pub driver_version_bcd: u16,
    pub num_ports: u16,
    pub hc_revision: u32,
    pub hc_control: u32,
    pub port_status: [u32; 2],
    pub irq_count: u32,
    pub xfer_count: u32,
    pub _reserved: [u32; 2],
}

/// Request for [`usb_op::PORT_RESET`] (16 bytes, 16-byte aligned).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsbPortReq {
    pub magic: u32,
    pub port: u32,
    pub _reserved: [u32; 2],
}

/// Request header for [`usb_op::CONTROL_XFER`] (32 bytes, 16-byte aligned).
/// For `OUT` transfers (`DIR_IN` clear), `data_len` payload bytes immediately follow.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsbControlReq {
    pub magic: u32,
    pub dev_addr: u8,
    pub endpoint: u8,
    pub max_packet: u16,
    pub flags: u16,
    pub data_len: u16,
    pub setup: [u8; 8],
    pub timeout_ms: u32,
    pub _reserved: [u32; 2],
}

/// Request header for [`usb_op::BULK_XFER`] (32 bytes, 16-byte aligned).
/// For `OUT` transfers (`DIR_IN` clear), `data_len` payload bytes immediately follow.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsbBulkReq {
    pub magic: u32,
    pub dev_addr: u8,
    pub endpoint: u8,
    pub max_packet: u16,
    pub flags: u16,
    pub data_len: u16,
    pub timeout_ms: u32,
    pub _reserved: [u32; 4],
}

/// Reply header returned by [`usb_op::CONTROL_XFER`] and [`usb_op::BULK_XFER`] (32 bytes, 16-byte aligned).
/// For `IN` transfers, `actual_len` received bytes immediately follow.
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UsbXferReply {
    pub magic: u32,
    pub status: i32,
    pub actual_len: u16,
    pub cc: u8,
    pub next_toggle: u8,
    pub _reserved: [u32; 5],
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::{align_of, size_of};

    #[test]
    fn usb_wire_structs_are_16_byte_aligned_and_bounded() {
        assert_eq!(align_of::<UsbInfoReply>(), 16);
        assert_eq!(size_of::<UsbInfoReply>(), 48);
        assert_eq!(align_of::<UsbPortReq>(), 16);
        assert_eq!(size_of::<UsbPortReq>(), 16);
        assert_eq!(align_of::<UsbControlReq>(), 16);
        assert_eq!(size_of::<UsbControlReq>(), 32);
        assert_eq!(align_of::<UsbBulkReq>(), 16);
        assert_eq!(size_of::<UsbBulkReq>(), 32);
        assert_eq!(align_of::<UsbXferReply>(), 16);
        assert_eq!(size_of::<UsbXferReply>(), 32);
        assert_eq!(USB_RPC_BUF_BYTES, 2080);
    }
}
