//! Pure-Rust `#![no_std]` zero-dependency Ethernet/ARP/IPv4/ICMP/DHCP/UDP/TCP stack
//! designed for the PlayStation 2 Emotion Engine (`Thin IOP + Smart EE`).
//!
//! Runs directly on top of raw Ethernet frames supplied by RustedPS2's native `rps2-smap.irx`
//! (or any [`FrameDevice`] implementation for deterministic host testing).

#![no_std]
#![forbid(unsafe_code)]

pub mod arp;
pub mod dhcp;
pub mod stack;
mod stack_ops;
pub mod tcp;
mod tcp_tx;
pub mod udp;
pub mod wire;

pub use dhcp::{DhcpLease, DhcpState};
pub use stack::{NetStack, StackError, StackSocketKind};
pub use tcp::TcpState;

/// Hardware-independent raw Ethernet II frame transport (`14..=1518` bytes without FCS).
pub trait FrameDevice {
    /// Returns the 6-byte Ethernet MAC address of the adapter.
    fn mac_addr(&self) -> [u8; 6];
    /// Returns `true` when the physical Ethernet link is up.
    fn link_up(&mut self) -> bool;
    /// Transmits one raw Ethernet II frame (without trailing 4-byte FCS).
    fn tx_frame(&mut self, frame: &[u8]) -> bool;
    /// Drains all currently queued incoming Ethernet II frames into `on_frame`.
    fn rx_frames<F: FnMut(&[u8])>(&mut self, on_frame: F);
}
