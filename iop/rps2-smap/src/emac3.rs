//! Low-level MMIO primitives for SPEED/SMAP EMAC3 registers, buffer descriptors, FIFOs, and MDIO PHY.

use ps2_iop::hw::{mmio_read16, mmio_read8, mmio_write16, mmio_write8, smap, EXP_BAY_BASE};

/// Reads a big-endian 32-bit EMAC3 register (`hi16 @ +0`, `lo16 @ +2`).
#[inline]
pub unsafe fn emac3_read(off: usize) -> u32 {
    unsafe {
        let base = EXP_BAY_BASE + smap::EMAC3_BASE + off;
        let hi = u32::from(mmio_read16(base));
        let lo = u32::from(mmio_read16(base + 2));
        (hi << 16) | lo
    }
}

/// Writes a big-endian 32-bit EMAC3 register (`hi16 @ +0`, `lo16 @ +2`).
#[inline]
pub unsafe fn emac3_write(off: usize, val: u32) {
    unsafe {
        let base = EXP_BAY_BASE + smap::EMAC3_BASE + off;
        mmio_write16(base, (val >> 16) as u16);
        mmio_write16(base + 2, (val & 0xFFFF) as u16);
    }
}

/// Triggers a TX or RX FIFO hardware reset and polls until cleared.
#[inline]
pub unsafe fn reset_fifo(ctrl_addr: usize, reset_bit: u8) {
    unsafe {
        mmio_write8(ctrl_addr, reset_bit);
        for _ in 0..4096 {
            if (mmio_read8(ctrl_addr) & reset_bit) == 0 {
                break;
            }
        }
    }
}

/// Reads `(ctrl_stat, length, pointer)` from an 8-byte TX or RX buffer descriptor.
#[inline]
pub unsafe fn read_bd(ring_base: usize, idx: usize) -> (u16, u16, u16) {
    unsafe {
        let addr = EXP_BAY_BASE + ring_base + idx * 8;
        let ctrl = mmio_read16(addr);
        let len = mmio_read16(addr + 4);
        let ptr = mmio_read16(addr + 6);
        (ctrl, len, ptr)
    }
}

/// Populates an 8-byte buffer descriptor, committing `ctrl_stat` last for hardware atomicity.
#[inline]
pub unsafe fn write_bd(ring_base: usize, idx: usize, ctrl: u16, reserved: u16, len: u16, ptr: u16) {
    unsafe {
        let addr = EXP_BAY_BASE + ring_base + idx * 8;
        mmio_write16(addr + 2, reserved);
        mmio_write16(addr + 4, len);
        mmio_write16(addr + 6, ptr);
        mmio_write16(addr, ctrl);
    }
}

/// Reads one 16-bit register from the external MII PHY over EMAC3 `STACR`.
pub unsafe fn phy_read(phy_addr: u8, reg: u8) -> Option<u16> {
    unsafe {
        let cmd = smap::E3_PHY_READ
            | smap::E3_PHY_OPBC_83MHZ
            | (u32::from(phy_addr & 0x1F) << smap::E3_PHY_ADDR_SHIFT)
            | u32::from(reg & 0x1F);
        emac3_write(smap::E3_STACR, cmd);
        for _ in 0..4096 {
            let v = emac3_read(smap::E3_STACR);
            if (v & smap::E3_PHY_OP_COMP) != 0 {
                return Some((v >> smap::E3_PHY_DATA_SHIFT) as u16);
            }
        }
        None
    }
}

/// Writes one 16-bit register to the external MII PHY over EMAC3 `STACR`.
pub unsafe fn phy_write(phy_addr: u8, reg: u8, data: u16) -> bool {
    unsafe {
        let cmd = (u32::from(data) << smap::E3_PHY_DATA_SHIFT)
            | smap::E3_PHY_WRITE
            | smap::E3_PHY_OPBC_83MHZ
            | (u32::from(phy_addr & 0x1F) << smap::E3_PHY_ADDR_SHIFT)
            | u32::from(reg & 0x1F);
        emac3_write(smap::E3_STACR, cmd);
        for _ in 0..4096 {
            if (emac3_read(smap::E3_STACR) & smap::E3_PHY_OP_COMP) != 0 {
                return true;
            }
        }
        false
    }
}
