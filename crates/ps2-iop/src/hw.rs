//! Typed PlayStation 2 IOP MMIO base addresses and volatile register accessors.

/// Expansion Bay / SPEED ASIC register base (DEV9, SMAP Ethernet, ATA HDD).
pub const EXP_BAY_BASE: usize = 0xB000_0000;
/// DEV9 / SSBUS interface control register window.
pub const DEV9_CTRL_BASE: usize = 0xBF80_1460;
/// DEV9 expansion bay power control register (`u16`, bit 2 = power on).
pub const DEV9_REG_POWER: usize = 0xBF80_146C;
/// DEV9 expansion bay hardware type/revision register (`u16`).
pub const DEV9_REG_REV: usize = 0xBF80_146E;
/// IOP USB 1.1 OHCI host controller MMIO base.
pub const OHCI_BASE: usize = 0xBF80_1600;
/// SPU2 core and DMA control MMIO base.
pub const SPU2_BASE: usize = 0xBF90_0000;
/// IOP DMA Controller (DMAC0 channels 0..6) base.
pub const IOP_DMAC0_BASE: usize = 0xBF80_1080;
/// IOP DMA Controller (DMAC1 channels 7..12, including DEV9/SIF) base.
pub const IOP_DMAC1_BASE: usize = 0xBF80_1500;

/// Hardware IRQ line indices used with `intrman::register_intr_handler`.
pub mod irq {
    pub const VBLANK_START: i32 = 0;
    pub const VBLANK_END: i32 = 11;
    pub const SPU2: i32 = 9;
    pub const DEV9: i32 = 13;
    pub const USB_OHCI: i32 = 22;
}

/// SPEED expansion ASIC common control, IRQ, and EEPROM PIO registers relative to [`EXP_BAY_BASE`].
pub mod speed {
    pub const REV_0: usize = 0x00;
    pub const REV_1: usize = 0x02;
    pub const REV_3: usize = 0x04;
    pub const DMA_CTRL: usize = 0x24;
    pub const INTR_STAT: usize = 0x28;
    pub const INTR_MASK: usize = 0x2A;
    pub const PIO_DIR: usize = 0x2C;
    pub const PIO_DATA: usize = 0x2E;
    pub const XFR_CTRL: usize = 0x32;
    pub const IF_CTRL: usize = 0x64;
    pub const PIO_MODE: usize = 0x70;
    pub const MWDMA_MODE: usize = 0x72;
    pub const UDMA_MODE: usize = 0x74;

    /// `IF_CTRL` (`0x64`) bit masks.
    pub const IF_UDMA: u16 = 1 << 0;
    pub const IF_READ: u16 = 1 << 1;
    pub const IF_ATA_DMAEN: u16 = 1 << 2;
    pub const IF_HDD_RESET: u16 = 1 << 6;
    pub const IF_ATA_RESET: u16 = 1 << 7;

    /// Capability bit flags reported in `REV_3`.
    pub const CAP_SMAP: u16 = 1 << 0;
    pub const CAP_ATA: u16 = 1 << 1;
    pub const CAP_UART: u16 = 1 << 3;
    pub const CAP_DVR: u16 = 1 << 4;

    /// Serial EEPROM bit-bang pins on `PIO_DATA` (`0x2E`) / `PIO_DIR` (`0x2C`).
    pub const PIO_LED: u8 = 0x01;
    pub const PIO_EEPROM_DOUT: u8 = 0x10;
    pub const PIO_EEPROM_DIN: u8 = 0x20;
    pub const PIO_EEPROM_CLK: u8 = 0x40;
    pub const PIO_EEPROM_CS: u8 = 0x80;
}

/// SPEED / SMAP Ethernet MAC and descriptor ring MMIO offsets relative to [`EXP_BAY_BASE`].
pub mod smap {
    /// Buffer descriptor byte-swap control (`0x00` = little-endian, `0x01` = byte-swapped).
    pub const BD_MODE: usize = 0x0102;
    /// SMAP interrupt status mirror (`u16` read).
    pub const INTR_STAT: usize = 0x0028;
    /// SMAP interrupt enable mask (`u16` R/W).
    pub const INTR_ENA: usize = 0x002A;
    /// SMAP interrupt clear register (`u16` write-1-to-clear).
    pub const INTR_CLR: usize = 0x0128;

    /// SMAP interrupt bit masks (shared between SPEED `INTR_STAT`/`INTR_MASK` and `INTR_CLR`).
    pub const INTR_TXDNV: u16 = 1 << 2;
    pub const INTR_RXDNV: u16 = 1 << 3;
    pub const INTR_TXEND: u16 = 1 << 4;
    pub const INTR_RXEND: u16 = 1 << 5;
    pub const INTR_EMAC3: u16 = 1 << 6;
    pub const INTR_ALL: u16 = INTR_TXDNV | INTR_RXDNV | INTR_TXEND | INTR_RXEND | INTR_EMAC3;

    /// TX FIFO registers (`0x1000..=0x1100`).
    pub const TXFIFO_CTRL: usize = 0x1000;
    pub const TXFIFO_WR_PTR: usize = 0x1004;
    pub const TXFIFO_SIZE: usize = 0x1008;
    pub const TXFIFO_FRAME_CNT: usize = 0x100C;
    pub const TXFIFO_FRAME_INC: usize = 0x1010;
    pub const TXFIFO_DATA: usize = 0x1100;
    pub const TXFIFO_RESET: u8 = 0x01;

    /// RX FIFO registers (`0x1030..=0x1200`).
    pub const RXFIFO_CTRL: usize = 0x1030;
    pub const RXFIFO_RD_PTR: usize = 0x1034;
    pub const RXFIFO_SIZE: usize = 0x1038;
    pub const RXFIFO_FRAME_CNT: usize = 0x103C;
    pub const RXFIFO_FRAME_DEC: usize = 0x1040;
    pub const RXFIFO_DATA: usize = 0x1200;
    pub const RXFIFO_RESET: u8 = 0x01;

    /// On-chip SMAP SRAM ring geometry (4 KB TX SRAM @ `0x1000..=0x1FFF`, 16 KB RX SRAM @ `0x4000..=0x7FFF`).
    pub const TX_SRAM_BASE: u16 = 0x1000;
    pub const TX_SRAM_SIZE: u16 = 0x1000;
    pub const RX_SRAM_BASE: u16 = 0x4000;
    pub const RX_SRAM_SIZE: u16 = 0x4000;
    pub const BD_COUNT: usize = 64;

    /// Descriptor rings (64 × 8-byte descriptors each).
    pub const TX_BD_BASE: usize = 0x3000;
    pub const RX_BD_BASE: usize = 0x3200;

    /// TX descriptor `ctrl_stat` flags.
    pub const BD_TX_READY: u16 = 0x8000;
    pub const BD_TX_GENFCS: u16 = 0x0200;
    pub const BD_TX_GENPAD: u16 = 0x0100;
    /// Fatal TX completion error bits (LOSSCR | EDEFER | ECOLL | LCOLL | UNDERRUN | SQE).
    pub const BD_TX_ERR_MASK: u16 = 0x00F3;

    /// RX descriptor `ctrl_stat` flags.
    pub const BD_RX_EMPTY: u16 = 0x8000;
    pub const BD_RX_ERR_MASK: u16 = 0x03FF;

    /// EMAC3 core register block base (big-endian 32-bit accessed as hi16@+0, lo16@+2).
    pub const EMAC3_BASE: usize = 0x2000;
    pub const E3_MR0: usize = 0x00;
    pub const E3_MR1: usize = 0x04;
    pub const E3_TMR0: usize = 0x08;
    pub const E3_TMR1: usize = 0x0C;
    pub const E3_RMR: usize = 0x10;
    pub const E3_ISR: usize = 0x14;
    pub const E3_ISER: usize = 0x18;
    pub const E3_ADDR_HI: usize = 0x1C;
    pub const E3_ADDR_LO: usize = 0x20;
    pub const E3_PTR: usize = 0x2C;
    pub const E3_IAHT0: usize = 0x40;
    pub const E3_IAHT1: usize = 0x44;
    pub const E3_IAHT2: usize = 0x48;
    pub const E3_IAHT3: usize = 0x4C;
    pub const E3_IFGAP: usize = 0x58;
    pub const E3_STACR: usize = 0x5C;
    pub const E3_TRTR: usize = 0x60;
    pub const E3_RWMR: usize = 0x64;

    /// `E3_MR0` bit masks.
    pub const E3_RXMAC_IDLE: u32 = 1 << 31;
    pub const E3_TXMAC_IDLE: u32 = 1 << 30;
    pub const E3_SOFT_RESET: u32 = 1 << 29;
    pub const E3_TXMAC_ENABLE: u32 = 1 << 28;
    pub const E3_RXMAC_ENABLE: u32 = 1 << 27;

    /// `E3_MR1` bit masks.
    pub const E3_FDX_ENABLE: u32 = 1 << 31;
    pub const E3_FLOWCTRL_ENABLE: u32 = 1 << 28;
    pub const E3_ALLOW_PF: u32 = 1 << 27;
    /// `SMAP_E3_IST` (100 Mbps speed select bit in `E3_MR1`).
    pub const E3_SPEED_100M: u32 = 1 << 24;
    /// Base MR1 FIFO/burst configuration without 100M speed bit (4K RX / 2K TX / multi-req / 64B burst).
    pub const E3_MR1_BASE_10M: u32 = 0x0064_8000;
    /// Base MR1 FIFO/burst configuration with 100M speed bit set (`E3_SPEED_100M | E3_MR1_BASE_10M`).
    pub const E3_MR1_BASE: u32 = E3_SPEED_100M | E3_MR1_BASE_10M;

    /// `E3_TMR0` trigger bit for TX channel 0.
    pub const E3_TX_GNP_0: u32 = 1 << 31;

    /// `E3_RMR` standard filter: strip pad/FCS, accept unicast + broadcast.
    pub const E3_RMR_DEFAULT: u32 = 0xC058_0000;

    /// `E3_STACR` (MDIO PHY management) bit definitions.
    pub const E3_PHY_OP_COMP: u32 = 1 << 15;
    pub const E3_PHY_READ: u32 = 1 << 12;
    pub const E3_PHY_WRITE: u32 = 1 << 13;
    pub const E3_PHY_OPBC_83MHZ: u32 = 2 << 10;
    pub const E3_PHY_ADDR_SHIFT: u32 = 5;
    pub const E3_PHY_DATA_SHIFT: u32 = 16;

    /// Standard IEEE 802.3 MII PHY register addresses.
    pub const PHY_DEFAULT_ADDR: u8 = 1;
    pub const PHY_REG_BMCR: u8 = 0x00;
    pub const PHY_REG_BMSR: u8 = 0x01;
    pub const PHY_REG_ANAR: u8 = 0x04;
    pub const PHY_REG_ANLPAR: u8 = 0x05;

    pub const PHY_BMCR_RESET: u16 = 1 << 15;
    pub const PHY_BMCR_AN_ENABLE: u16 = 1 << 12;
    pub const PHY_BMCR_AN_RESTART: u16 = 1 << 9;
    pub const PHY_BMSR_LINK_UP: u16 = 1 << 2;
    pub const PHY_BMSR_AN_COMPLETE: u16 = 1 << 5;
    pub const PHY_AN_100TX_FD: u16 = 1 << 8;
    pub const PHY_AN_100TX_HD: u16 = 1 << 7;
    pub const PHY_AN_10T_FD: u16 = 1 << 6;
    pub const PHY_AN_10T_HD: u16 = 1 << 5;
    pub const PHY_AN_SELECTOR_IEEE8023: u16 = 0x0001;
}

/// ATA / IDE HDD interface offsets relative to [`EXP_BAY_BASE`].
pub mod ata {
    pub const DATA: usize = 0x0040;
    pub const ERROR_FEATURE: usize = 0x0042;
    pub const SECTOR_COUNT: usize = 0x0044;
    pub const LBA_LOW: usize = 0x0046;
    pub const LBA_MID: usize = 0x0048;
    pub const LBA_HIGH: usize = 0x004A;
    pub const DEVICE: usize = 0x004C;
    pub const STATUS_CMD: usize = 0x004E;
    pub const ALT_STATUS_CTRL: usize = 0x005C;

    /// SPEED IRQ mask bit for ATA HDD interrupt.
    pub const SPEED_INTR_ATA: u16 = 1 << 0;
    pub const SPEED_INTR_ATA_FIFO: u16 = 1 << 1;

    /// ATA status register bits (`STATUS_CMD` / `ALT_STATUS_CTRL`).
    pub const STAT_ERR: u8 = 0x01;
    pub const STAT_DRQ: u8 = 0x08;
    pub const STAT_DF: u8 = 0x20;
    pub const STAT_DRDY: u8 = 0x40;
    pub const STAT_BSY: u8 = 0x80;

    /// Standard ATA PIO commands.
    pub const CMD_READ_SECTORS: u8 = 0x20;
    pub const CMD_READ_SECTORS_EXT: u8 = 0x24;
    pub const CMD_WRITE_SECTORS: u8 = 0x30;
    pub const CMD_WRITE_SECTORS_EXT: u8 = 0x34;
    pub const CMD_EXECUTE_DEVICE_DIAG: u8 = 0x90;
    pub const CMD_STANDBY_IMMEDIATE: u8 = 0xE0;
    pub const CMD_FLUSH_CACHE: u8 = 0xE7;
    pub const CMD_FLUSH_CACHE_EXT: u8 = 0xEA;
    pub const CMD_IDENTIFY_DEVICE: u8 = 0xEC;
}

/// OHCI USB 1.1 controller register offsets relative to [`OHCI_BASE`].
pub mod ohci {
    pub const HC_REVISION: usize = 0x00;
    pub const HC_CONTROL: usize = 0x04;
    pub const HC_COMMAND_STATUS: usize = 0x08;
    pub const HC_INTERRUPT_STATUS: usize = 0x0C;
    pub const HC_INTERRUPT_ENABLE: usize = 0x10;
    pub const HC_INTERRUPT_DISABLE: usize = 0x14;
    pub const HC_HCCA: usize = 0x18;
    pub const HC_CONTROL_HEAD_ED: usize = 0x20;
    pub const HC_CONTROL_CURRENT_ED: usize = 0x24;
    pub const HC_BULK_HEAD_ED: usize = 0x28;
    pub const HC_BULK_CURRENT_ED: usize = 0x2C;
    pub const HC_FM_INTERVAL: usize = 0x34;
    pub const HC_PERIODIC_START: usize = 0x40;
    pub const HC_RH_DESCRIPTOR_A: usize = 0x48;
    pub const HC_RH_DESCRIPTOR_B: usize = 0x4C;
    pub const HC_RH_STATUS: usize = 0x50;
    pub const HC_RH_PORT_STATUS_0: usize = 0x54;

    /// `HC_CONTROL` bits.
    pub const CTRL_CLE: u32 = 1 << 4;
    pub const CTRL_BLE: u32 = 1 << 5;
    pub const CTRL_HCFS_OPERATIONAL: u32 = 2 << 6;
    pub const CTRL_CBSR_1_4: u32 = 0x03;

    /// `HC_COMMAND_STATUS` bits.
    pub const CMD_HCR: u32 = 1 << 0;
    pub const CMD_CLF: u32 = 1 << 1;
    pub const CMD_BLF: u32 = 1 << 2;

    /// `HC_INTERRUPT_*` bits.
    pub const INTR_WDH: u32 = 1 << 1;
    pub const INTR_SF: u32 = 1 << 2;
    pub const INTR_RHSC: u32 = 1 << 6;
    pub const INTR_MIE: u32 = 1 << 31;

    /// `OhciEd.flags` sKip bit (causes HC to skip ED on next frame traversal).
    pub const ED_SKIP: u32 = 1 << 14;

    /// `HC_RH_STATUS` / `HC_RH_PORT_STATUS` bits.
    pub const RHS_LPSC: u32 = 1 << 16;
    pub const RHPS_CCS: u32 = 1 << 0;
    pub const RHPS_PES: u32 = 1 << 1;
    pub const RHPS_PRS: u32 = 1 << 4;
    pub const RHPS_PPS: u32 = 1 << 8;
    pub const RHPS_PRSC: u32 = 1 << 20;
}

/// Reads an 8-bit volatile MMIO register.
///
/// # Safety
/// `addr` must point to a valid IOP MMIO register mapped in KSEG1 (`0xA000_0000..=0xBFFF_FFFF`).
#[inline]
pub unsafe fn mmio_read8(addr: usize) -> u8 {
    unsafe { core::ptr::read_volatile(addr as *const u8) }
}

/// Writes an 8-bit volatile MMIO register.
///
/// # Safety
/// `addr` must point to a valid writable IOP MMIO register.
#[inline]
pub unsafe fn mmio_write8(addr: usize, val: u8) {
    unsafe { core::ptr::write_volatile(addr as *mut u8, val) }
}

/// Reads a 16-bit volatile MMIO register.
///
/// # Safety
/// `addr` must be 2-byte aligned and point to a valid IOP MMIO register.
#[inline]
pub unsafe fn mmio_read16(addr: usize) -> u16 {
    unsafe { core::ptr::read_volatile(addr as *const u16) }
}

/// Writes a 16-bit volatile MMIO register.
///
/// # Safety
/// `addr` must be 2-byte aligned and point to a valid writable IOP MMIO register.
#[inline]
pub unsafe fn mmio_write16(addr: usize, val: u16) {
    unsafe { core::ptr::write_volatile(addr as *mut u16, val) }
}

/// Reads a 32-bit volatile MMIO register.
///
/// # Safety
/// `addr` must be 4-byte aligned and point to a valid IOP MMIO register.
#[inline]
pub unsafe fn mmio_read32(addr: usize) -> u32 {
    unsafe { core::ptr::read_volatile(addr as *const u32) }
}

/// Writes a 32-bit volatile MMIO register.
///
/// # Safety
/// `addr` must be 4-byte aligned and point to a valid writable IOP MMIO register.
#[inline]
pub unsafe fn mmio_write32(addr: usize, val: u32) {
    unsafe { core::ptr::write_volatile(addr as *mut u32, val) }
}

/// Executes `count` real MIPS I `nop` instructions (never dead-code-eliminated by LLVM)
/// for hardware setup/hold timing inside IRQ context where `delay_thread` cannot be called.
#[inline]
pub fn delay_nops(count: u32) {
    #[cfg(target_arch = "mips")]
    {
        let mut i = 0u32;
        while i < count {
            // Safety: MIPS I `nop` has no architectural side effects besides advancing the pipeline.
            unsafe {
                core::arch::asm!("nop", options(nomem, nostack));
            }
            i += 1;
        }
    }
    #[cfg(not(target_arch = "mips"))]
    {
        for _ in 0..count {
            core::hint::spin_loop();
        }
    }
}
