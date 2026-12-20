#![no_std]
#![cfg_attr(target_arch = "mips", feature(asm_experimental_arch))]
//! Pure-Rust `#![no_std]` runtime and ABI layer for PlayStation 2 IOP (MIPS R3000A) modules.
//!
//! Designed around the **Thin IOP + Smart EE** model:
//! - Minimal, zero-allocation drivers on the 37 MHz / 2 MB IOP handling IRQs and MMIO.
//! - Large-burst, bounds-checked EE↔IOP transport packets (`ring`) so heavy protocol stacks
//!   (TCP/IP, TLS 1.3, filesystems) execute safely on the 294 MHz / 32 MB Emotion Engine.

pub mod abi;
pub mod ata_proto;
pub mod hw;
pub mod kernel;
pub mod ring;
pub mod smap_proto;
pub mod sync;
pub mod usb_proto;

/// Standard return code from an IOP module entry point (`_start`).
#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleStatus {
    /// Keep the module resident in IOP memory after initialization succeeds.
    Resident = 0,
    /// Unload the module immediately after initialization completes or fails.
    NoResident = 1,
    /// Keep the module resident and mark it eligible for later dynamic unloading.
    RemovableResident = 2,
}

impl ModuleStatus {
    #[inline]
    pub const fn as_raw(self) -> i32 {
        self as i32
    }
}

/// Encodes a `(major, minor)` module version (`0..=99` each) into true 16-bit BCD
/// (`version_bcd(1, 2) == 0x0102`, `version_bcd(12, 34) == 0x1234`).
#[inline]
pub const fn version_bcd(major: u8, minor: u8) -> u16 {
    let maj_hi = ((major / 10) % 10) as u16;
    let maj_lo = (major % 10) as u16;
    let min_hi = ((minor / 10) % 10) as u16;
    let min_lo = (minor % 10) as u16;
    (maj_hi << 12) | (maj_lo << 8) | (min_hi << 4) | min_lo
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn module_status_codes_match_iop_loader_contract() {
        assert_eq!(ModuleStatus::Resident.as_raw(), 0);
        assert_eq!(ModuleStatus::NoResident.as_raw(), 1);
        assert_eq!(ModuleStatus::RemovableResident.as_raw(), 2);
        assert_eq!(version_bcd(1, 2), 0x0102);
        assert_eq!(version_bcd(12, 34), 0x1234);
        assert_eq!(version_bcd(0, 99), 0x0099);
    }
}
