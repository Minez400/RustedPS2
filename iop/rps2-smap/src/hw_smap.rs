//! Low-level SPEED / SMAP Ethernet MAC (EMAC3), MII PHY, and TX/RX descriptor ring driver.

use ps2_iop::hw::{
    mmio_read32, mmio_write16, mmio_write32, mmio_write8, smap, EXP_BAY_BASE,
};
use ps2_iop::smap_proto::{smap_link, SMAP_MAX_ETH_FRAME, SMAP_MIN_ETH_FRAME};

use crate::emac3::{emac3_read, emac3_write, phy_read, phy_write, read_bd, reset_fifo, write_bd};

/// Power-of-two software RX ring (16 slots -> `& RX_RING_MASK` avoids MIPS I `divu` and saves 12 KB `.bss`).
pub const RX_RING_SLOTS: usize = 16;
const RX_RING_MASK: usize = RX_RING_SLOTS - 1;
pub const RX_SLOT_BYTES: usize = 1520;
/// Maximum RX BDs drained per hardware IRQ to prevent an RX flood from starving the IOP.
const IRQ_RX_DRAIN_BUDGET: usize = 8;

/// 4-byte aligned Ethernet frame slot (`data` at offset 0 for direct aligned `u32` FIFO stores).
#[repr(C, align(4))]
#[derive(Clone, Copy)]
pub struct RxFrameSlot {
    pub data: [u8; RX_SLOT_BYTES],
    pub len: u16,
}

impl RxFrameSlot {
    pub const EMPTY: Self = Self {
        data: [0; RX_SLOT_BYTES],
        len: 0,
    };
}

pub struct SmapDriver {
    pub hw_ready: bool,
    pub mac_eeprom_ok: bool,
    pub mac: [u8; 6],
    pub phy_addr: u8,
    pub speed_rev: u16,
    pub speed_caps: u16,
    pub phy_bmsr: u16,
    pub phy_anlpar: u16,
    pub link_flags: u16,
    applied_mr1: u32,

    // Hardware descriptor & SRAM pointers
    tx_head: usize,
    tx_tail: usize,
    tx_inflight: usize,
    tx_sram_ptr: u16,
    tx_sram_used: usize,
    tx_bd_bytes: [u16; smap::BD_COUNT],
    rx_bd_idx: usize,

    // Software RX ring drained by EE via `RX_BATCH`
    rx_ring: [RxFrameSlot; RX_RING_SLOTS],
    rx_head: usize,
    rx_tail: usize,
    rx_count: usize,

    // Telemetry counters
    pub tx_frames: u32,
    pub rx_frames: u32,
    pub rx_drops: u32,
    pub tx_errors: u32,
    pub irq_count: u32,
}

impl SmapDriver {
    pub const fn new() -> Self {
        Self {
            hw_ready: false,
            mac_eeprom_ok: false,
            mac: [0; 6],
            phy_addr: smap::PHY_DEFAULT_ADDR,
            speed_rev: 0,
            speed_caps: 0,
            phy_bmsr: 0,
            phy_anlpar: 0,
            link_flags: 0,
            applied_mr1: 0,
            tx_head: 0,
            tx_tail: 0,
            tx_inflight: 0,
            tx_sram_ptr: 0,
            tx_sram_used: 0,
            tx_bd_bytes: [0; smap::BD_COUNT],
            rx_bd_idx: 0,
            rx_ring: [RxFrameSlot::EMPTY; RX_RING_SLOTS],
            rx_head: 0,
            rx_tail: 0,
            rx_count: 0,
            tx_frames: 0,
            rx_frames: 0,
            rx_drops: 0,
            tx_errors: 0,
            irq_count: 0,
        }
    }

    #[inline]
    pub fn rx_queued(&self) -> u32 {
        self.rx_count as u32
    }

    #[inline]
    pub fn tx_ring_free(&self) -> u32 {
        (smap::BD_COUNT - self.tx_inflight) as u32
    }

    /// Reads MII BMSR (double-read per IEEE 802.3 latch) and ANLPAR with IRQs **enabled** so
    /// slow MDIO transactions never block hardware interrupts.
    pub fn read_phy_status_unlocked(phy_addr: u8) -> (u16, u16) {
        unsafe {
            let _ = phy_read(phy_addr, smap::PHY_REG_BMSR);
            let bmsr = phy_read(phy_addr, smap::PHY_REG_BMSR).unwrap_or(0);
            let anlpar = phy_read(phy_addr, smap::PHY_REG_ANLPAR).unwrap_or(0);
            (bmsr, anlpar)
        }
    }

    /// Disables EMAC3 TX/RX engines and masks/clears SMAP interrupts (used for rollback on error).
    pub fn shutdown_hardware(&mut self) {
        self.hw_ready = false;
        unsafe {
            emac3_write(smap::E3_MR0, 0);
            emac3_write(smap::E3_ISER, 0);
            emac3_write(smap::E3_ISR, 0xFFFF_FFFF);
            mmio_write16(EXP_BAY_BASE + smap::INTR_CLR, smap::INTR_ALL);
        }
    }

    /// Resets FIFOs, descriptor tables, EMAC3 core, and starts IEEE 802.3 PHY auto-negotiation.
    pub fn init_hardware(&mut self, mac: [u8; 6], mac_ok: bool, speed_rev: u16, speed_caps: u16) {
        self.phy_addr = smap::PHY_DEFAULT_ADDR;
        self.speed_rev = speed_rev;
        self.speed_caps = speed_caps;
        self.mac_eeprom_ok = mac_ok;
        if mac != [0u8; 6] && mac != [0xFFu8; 6] {
            self.mac = mac;
        } else {
            self.mac = [0x02, 0x52, 0x50, 0x53, 0x32, 0x01];
        }
        self.link_flags = if self.mac_eeprom_ok {
            smap_link::MAC_EEPROM_OK
        } else {
            0
        };

        unsafe {
            // Clear any stale interrupts before resetting hardware.
            mmio_write16(EXP_BAY_BASE + smap::INTR_CLR, smap::INTR_ALL);

            // Disable byte-swapping so BDs and FIFOs use native little-endian layout.
            mmio_write8(EXP_BAY_BASE + smap::BD_MODE, 0x00);

            // Reset TX and RX FIFOs.
            reset_fifo(EXP_BAY_BASE + smap::TXFIFO_CTRL, smap::TXFIFO_RESET);
            reset_fifo(EXP_BAY_BASE + smap::RXFIFO_CTRL, smap::RXFIFO_RESET);

            // Soft-reset EMAC3 core.
            emac3_write(smap::E3_MR0, smap::E3_SOFT_RESET);
            for _ in 0..4096 {
                if (emac3_read(smap::E3_MR0) & smap::E3_SOFT_RESET) == 0 {
                    break;
                }
            }

            // Initialize all 64 TX and 64 RX buffer descriptors.
            for i in 0..smap::BD_COUNT {
                write_bd(smap::TX_BD_BASE, i, 0, 0, 0, 0);
                write_bd(smap::RX_BD_BASE, i, smap::BD_RX_EMPTY, 0, 0, 0);
            }
            self.tx_head = 0;
            self.tx_tail = 0;
            self.tx_inflight = 0;
            self.tx_sram_ptr = 0;
            self.tx_sram_used = 0;
            self.tx_bd_bytes = [0; smap::BD_COUNT];
            self.rx_bd_idx = 0;

            // Configure EMAC3 baseline parameters (100/FDX default until PHY settles).
            let init_mr1 = smap::E3_FDX_ENABLE | smap::E3_MR1_BASE;
            emac3_write(smap::E3_MR1, init_mr1);
            self.applied_mr1 = init_mr1;
            emac3_write(smap::E3_RMR, smap::E3_RMR_DEFAULT);
            emac3_write(smap::E3_ISR, 0x01C0);
            emac3_write(smap::E3_ISER, 0x01C0);

            let addr_hi = u32::from(u16::from_be_bytes([self.mac[0], self.mac[1]]));
            let addr_lo = u32::from_be_bytes([self.mac[2], self.mac[3], self.mac[4], self.mac[5]]);
            emac3_write(smap::E3_ADDR_HI, addr_hi);
            emac3_write(smap::E3_ADDR_LO, addr_lo);

            emac3_write(smap::E3_PTR, 0x0000_FFFF);
            emac3_write(smap::E3_IAHT0, 0);
            emac3_write(smap::E3_IAHT1, 0);
            emac3_write(smap::E3_IAHT2, 0);
            emac3_write(smap::E3_IAHT3, 0);
            emac3_write(smap::E3_IFGAP, 4);
            emac3_write(smap::E3_TRTR, 0x6000_0000);
            emac3_write(smap::E3_RWMR, 0x0800_4000);

            // Reset PHY and advertise 10/100 half & full duplex auto-negotiation.
            let _ = phy_write(self.phy_addr, smap::PHY_REG_BMCR, smap::PHY_BMCR_RESET);
            for _ in 0..2048 {
                if let Some(bmcr) = phy_read(self.phy_addr, smap::PHY_REG_BMCR) {
                    if (bmcr & smap::PHY_BMCR_RESET) == 0 {
                        break;
                    }
                }
            }
            let anar = smap::PHY_AN_100TX_FD
                | smap::PHY_AN_100TX_HD
                | smap::PHY_AN_10T_FD
                | smap::PHY_AN_10T_HD
                | smap::PHY_AN_SELECTOR_IEEE8023;
            let _ = phy_write(self.phy_addr, smap::PHY_REG_ANAR, anar);
            let _ = phy_write(
                self.phy_addr,
                smap::PHY_REG_BMCR,
                smap::PHY_BMCR_AN_ENABLE | smap::PHY_BMCR_AN_RESTART,
            );

            // Enable MAC TX and RX engines.
            emac3_write(smap::E3_MR0, smap::E3_TXMAC_ENABLE | smap::E3_RXMAC_ENABLE);
        }

        self.hw_ready = true;
        self.link_flags |= smap_link::HW_READY;
        let (bmsr, anlpar) = Self::read_phy_status_unlocked(self.phy_addr);
        self.apply_phy_link(bmsr, anlpar);
    }

    /// Applies pre-read MII BMSR/ANLPAR values using strict IEEE 802.3 auto-negotiation priority
    /// (`100TX-FD > 100TX-HD > 10T-FD > 10T-HD`) and updates `E3_MR1` speed & duplex bits.
    pub fn apply_phy_link(&mut self, bmsr: u16, anlpar: u16) {
        if !self.hw_ready {
            return;
        }
        self.phy_bmsr = bmsr;
        self.phy_anlpar = anlpar;

        let mut flags = smap_link::HW_READY;
        if self.mac_eeprom_ok {
            flags |= smap_link::MAC_EEPROM_OK;
        }
        if (bmsr & smap::PHY_BMSR_LINK_UP) != 0 {
            flags |= smap_link::UP;
            // IEEE 802.3 Clause 28 priority resolution: pick the single highest common mode.
            let (is_100m, is_fdx) = if (anlpar & smap::PHY_AN_100TX_FD) != 0 {
                (true, true)
            } else if (anlpar & smap::PHY_AN_100TX_HD) != 0 {
                (true, false)
            } else if (anlpar & smap::PHY_AN_10T_FD) != 0 {
                (false, true)
            } else {
                (false, false)
            };
            if is_100m {
                flags |= smap_link::SPEED_100M;
            }
            if is_fdx {
                flags |= smap_link::FULL_DUPLEX;
            }
            let desired_mr1 = smap::E3_MR1_BASE_10M
                | if is_100m { smap::E3_SPEED_100M } else { 0 }
                | if is_fdx { smap::E3_FDX_ENABLE } else { 0 };
            if desired_mr1 != self.applied_mr1 {
                unsafe {
                    // Wait briefly for MAC idle before updating EMAC3 MR1 speed/duplex bits.
                    emac3_write(smap::E3_MR0, 0);
                    for _ in 0..1024 {
                        let mr0 = emac3_read(smap::E3_MR0);
                        if (mr0 & (smap::E3_TXMAC_IDLE | smap::E3_RXMAC_IDLE))
                            == (smap::E3_TXMAC_IDLE | smap::E3_RXMAC_IDLE)
                        {
                            break;
                        }
                    }
                    emac3_write(smap::E3_MR1, desired_mr1);
                    emac3_write(smap::E3_MR0, smap::E3_TXMAC_ENABLE | smap::E3_RXMAC_ENABLE);
                }
                self.applied_mr1 = desired_mr1;
            }
        }
        self.link_flags = flags;
    }

    /// Reclaims TX descriptors that hardware has finished transmitting and accounts TX errors.
    pub fn reclaim_tx_bds(&mut self) {
        unsafe {
            while self.tx_inflight > 0 {
                let (ctrl, _, _) = read_bd(smap::TX_BD_BASE, self.tx_tail);
                if (ctrl & smap::BD_TX_READY) != 0 {
                    break;
                }
                if (ctrl & smap::BD_TX_ERR_MASK) != 0 {
                    self.tx_errors = self.tx_errors.wrapping_add(1);
                }
                let freed = usize::from(self.tx_bd_bytes[self.tx_tail]);
                self.tx_bd_bytes[self.tx_tail] = 0;
                self.tx_sram_used = self.tx_sram_used.saturating_sub(freed);
                self.tx_tail = (self.tx_tail + 1) & (smap::BD_COUNT - 1);
                self.tx_inflight -= 1;
            }
        }
    }

    /// Attempts a non-blocking TX frame submission into SMAP TX SRAM (no spin-wait under IRQ lock).
    /// Returns `Err(status::ERR_BUSY)` if TX ring/SRAM needs a brief drain retry by the caller.
    pub fn try_tx_submit_frame(&mut self, frame: &[u8]) -> Result<(), i32> {
        if !self.hw_ready {
            return Err(-4);
        }
        if frame.len() < SMAP_MIN_ETH_FRAME || frame.len() > SMAP_MAX_ETH_FRAME {
            self.tx_errors = self.tx_errors.wrapping_add(1);
            return Err(-3);
        }

        self.reclaim_tx_bds();
        if self.tx_inflight >= smap::BD_COUNT - 1 {
            return Err(-5);
        }

        let padded_len = (frame.len() + 3) & !3;
        let tx_cap = usize::from(smap::TX_SRAM_SIZE);
        let mut fifo_off = self.tx_sram_ptr & (smap::TX_SRAM_SIZE - 4);
        if usize::from(fifo_off) + padded_len > tx_cap {
            if self.tx_inflight > 0 {
                return Err(-5);
            }
            fifo_off = 0;
        } else if self.tx_sram_used + padded_len > tx_cap {
            return Err(-5);
        }
        let bd_ptr = smap::TX_SRAM_BASE.wrapping_add(fifo_off);

        unsafe {
            mmio_write16(EXP_BAY_BASE + smap::TXFIFO_WR_PTR, fifo_off);
            let mut off = 0usize;
            while off + 4 <= frame.len() {
                let word = u32::from_le_bytes([
                    frame[off],
                    frame[off + 1],
                    frame[off + 2],
                    frame[off + 3],
                ]);
                mmio_write32(EXP_BAY_BASE + smap::TXFIFO_DATA, word);
                off += 4;
            }
            if off < frame.len() {
                let mut tail = [0u8; 4];
                let rem = frame.len() - off;
                tail[..rem].copy_from_slice(&frame[off..]);
                mmio_write32(EXP_BAY_BASE + smap::TXFIFO_DATA, u32::from_le_bytes(tail));
            }

            let ctrl = smap::BD_TX_READY | smap::BD_TX_GENFCS | smap::BD_TX_GENPAD;
            write_bd(smap::TX_BD_BASE, self.tx_head, ctrl, 0, frame.len() as u16, bd_ptr);
            mmio_write8(EXP_BAY_BASE + smap::TXFIFO_FRAME_INC, 1);
            emac3_write(smap::E3_TMR0, smap::E3_TX_GNP_0);
        }

        let next_off = usize::from(fifo_off) + padded_len;
        self.tx_sram_ptr = if next_off >= tx_cap {
            0
        } else {
            next_off as u16
        };
        self.tx_bd_bytes[self.tx_head] = padded_len as u16;
        self.tx_sram_used += padded_len;
        self.tx_head = (self.tx_head + 1) & (smap::BD_COUNT - 1);
        self.tx_inflight += 1;
        self.tx_frames = self.tx_frames.wrapping_add(1);
        Ok(())
    }

    /// Drains up to `budget` completed frames from SMAP RX BDs into the software ring buffer.
    pub fn poll_rx_hw_budget(&mut self, budget: usize) {
        if !self.hw_ready {
            return;
        }
        unsafe {
            for _ in 0..budget {
                let (ctrl, len, ptr) = read_bd(smap::RX_BD_BASE, self.rx_bd_idx);
                if (ctrl & smap::BD_RX_EMPTY) != 0 {
                    break;
                }

                let frame_len = usize::from(len);
                let ok_frame = (ctrl & smap::BD_RX_ERR_MASK) == 0
                    && (SMAP_MIN_ETH_FRAME..=SMAP_MAX_ETH_FRAME).contains(&frame_len);

                if ok_frame && self.rx_count < RX_RING_SLOTS {
                    let rd_ptr = smap::RX_SRAM_BASE | (ptr & (smap::RX_SRAM_SIZE - 4));
                    mmio_write16(EXP_BAY_BASE + smap::RXFIFO_RD_PTR, rd_ptr);
                    let slot = &mut self.rx_ring[self.rx_head];
                    slot.len = len;
                    // `slot.data` is 4-byte aligned (offset 0 of `#[repr(C, align(4))]`) and `RX_SLOT_BYTES`
                    // (1520) is a multiple of 4 >= `align4(SMAP_MAX_ETH_FRAME)`: store u32 words directly!
                    let words = frame_len.div_ceil(4);
                    let dst32 = slot.data.as_mut_ptr().cast::<u32>();
                    for w in 0..words {
                        core::ptr::write(dst32.add(w), mmio_read32(EXP_BAY_BASE + smap::RXFIFO_DATA));
                    }
                    self.rx_head = (self.rx_head + 1) & RX_RING_MASK;
                    self.rx_count += 1;
                    self.rx_frames = self.rx_frames.wrapping_add(1);
                } else {
                    self.rx_drops = self.rx_drops.wrapping_add(1);
                }

                write_bd(smap::RX_BD_BASE, self.rx_bd_idx, smap::BD_RX_EMPTY, 0, 0, 0);
                mmio_write8(EXP_BAY_BASE + smap::RXFIFO_FRAME_DEC, 1);
                self.rx_bd_idx = (self.rx_bd_idx + 1) & (smap::BD_COUNT - 1);
            }
        }
    }

    /// Drains all completed frames from SMAP RX BDs into the software ring buffer.
    #[inline]
    pub fn poll_rx_hw(&mut self) {
        self.poll_rx_hw_budget(smap::BD_COUNT);
    }

    /// Pops the oldest received frame directly into an `RX_BATCH` payload buffer without an
    /// intermediate bounce buffer, returning the advanced byte cursor if it fit.
    pub fn pop_rx_into_packed(&mut self, out: &mut [u8], cursor: usize) -> Option<usize> {
        if self.rx_count == 0 {
            return None;
        }
        let slot = &self.rx_ring[self.rx_tail];
        let len = usize::from(slot.len);
        let next = ps2_iop::smap_proto::pack_rx_record(out, cursor, &slot.data[..len])?;
        self.rx_tail = (self.rx_tail + 1) & RX_RING_MASK;
        self.rx_count -= 1;
        Some(next)
    }

    /// Acknowledges SMAP hardware interrupts (clearing EMAC3 source BEFORE SPEED `INTR_CLR`)
    /// and drains a bounded RX budget inside IRQ context.
    pub fn handle_irq(&mut self, active_bits: u16) {
        self.irq_count = self.irq_count.wrapping_add(1);
        unsafe {
            if (active_bits & smap::INTR_EMAC3) != 0 {
                let isr = emac3_read(smap::E3_ISR);
                if isr != 0 {
                    emac3_write(smap::E3_ISR, isr);
                }
            }
            mmio_write16(EXP_BAY_BASE + smap::INTR_CLR, active_bits & smap::INTR_ALL);
        }
        if (active_bits & (smap::INTR_RXEND | smap::INTR_RXDNV)) != 0 {
            self.poll_rx_hw_budget(IRQ_RX_DRAIN_BUDGET);
        }
        if (active_bits & (smap::INTR_TXEND | smap::INTR_TXDNV)) != 0 {
            self.reclaim_tx_bds();
        }
    }
}
