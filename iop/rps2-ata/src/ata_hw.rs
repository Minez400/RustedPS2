//! Low-level SPEED / DEV9 ATA-6 PIO block driver (bus reset, LBA28 & LBA48, `IDENTIFY`, `READ`, `WRITE`, `FLUSH`, `STANDBY`).

use ps2_iop::ata_proto::{ata_flags, ATA_MAX_BURST_SECTORS, ATA_SECTOR_BYTES};
use ps2_iop::hw::{ata, mmio_read16, mmio_write16, speed, EXP_BAY_BASE};
use ps2_iop::ring::status;

const ATA_FAST_SPIN: u32 = 256;
const ATA_WAIT_SLICE_US: i32 = 100;
/// Maximum wait for slow HDD spin-up / cache flush (~5 seconds in 100 us slices).
const ATA_WAIT_SLICES: u32 = 50_000;

#[inline]
fn delay_us(us: i32) {
    #[cfg(target_arch = "mips")]
    unsafe {
        let _ = crate::thbase::delay_thread(us);
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = us;
    }
}

#[derive(Clone, Copy)]
pub struct DriveState {
    pub present: bool,
    pub lba48: bool,
    pub flags: u32,
    pub total_sectors: u64,
    pub model: [u8; 40],
}

impl DriveState {
    pub const fn new() -> Self {
        Self {
            present: false,
            lba48: false,
            flags: 0,
            total_sectors: 0,
            model: [b' '; 40],
        }
    }
}

pub struct AtaDriver {
    pub drives: [DriveState; 2],
    pub speed_rev: u16,
    pub read_ops: u32,
    pub write_ops: u32,
    pub last_status: u8,
    pub last_error: u8,
    pub last_raw_status: u16,
    pub probe_stage: u8,
}

impl AtaDriver {
    pub const fn new() -> Self {
        Self {
            drives: [DriveState::new(); 2],
            speed_rev: 0,
            read_ops: 0,
            write_ops: 0,
            last_status: 0,
            last_error: 0,
            last_raw_status: 0,
            probe_stage: 0,
        }
    }

    #[inline]
    pub fn drive(&self, idx: u8) -> &DriveState {
        &self.drives[(idx & 1) as usize]
    }

    #[inline]
    unsafe fn reg_r16(off: usize) -> u16 {
        mmio_read16(EXP_BAY_BASE + off)
    }

    #[inline]
    unsafe fn reg_r(off: usize) -> u8 {
        (Self::reg_r16(off) & 0xFF) as u8
    }

    #[inline]
    unsafe fn reg_w(off: usize, val: u8) {
        mmio_write16(EXP_BAY_BASE + off, u16::from(val));
    }

    #[inline]
    unsafe fn delay_400ns() {
        for _ in 0..4 {
            let _ = Self::reg_r16(ata::ALT_STATUS_CTRL);
        }
    }

    /// Executes the PS2 SPEED ASIC ATA bus reset (`SPD_R_IF_CTRL` -> `0x80` -> `0x00` -> `0x48`),
    /// programs baseline PIO mode 0 timing, and pulses ATA `SRST` with `nIEN=1`.
    pub fn bus_reset(&mut self) {
        unsafe {
            // 1. Assert SPEED ATA interface reset, then hard-reset HDD (bit 6 = 0), then release
            //    HDD reset + enable ATA wait-state (`0x48 = IF_HDD_RESET | 0x08`).
            mmio_write16(EXP_BAY_BASE + speed::IF_CTRL, speed::IF_ATA_RESET);
            delay_us(100);
            mmio_write16(EXP_BAY_BASE + speed::IF_CTRL, 0x0000);
            delay_us(100);
            mmio_write16(EXP_BAY_BASE + speed::IF_CTRL, speed::IF_HDD_RESET | 0x0008);
            mmio_write16(EXP_BAY_BASE + speed::PIO_MODE, 0x0092);
            delay_us(3_000);

            // 2. Assert ATA SRST + nIEN (`0x06`), then clear SRST keeping nIEN=1 (`0x02`).
            Self::reg_w(ata::ALT_STATUS_CTRL, 0x06);
            delay_us(100);
            Self::reg_w(ata::ALT_STATUS_CTRL, 0x02);
            delay_us(3_000);

            let _ = self.wait_not_busy();
        }
    }

    /// Waits for `BSY == 0` (and optionally `DRQ == 0` when `require_no_drq == true`).
    unsafe fn wait_status(&mut self, require_no_drq: bool) -> Result<u8, i32> {
        let busy_mask = if require_no_drq {
            ata::STAT_BSY | ata::STAT_DRQ
        } else {
            ata::STAT_BSY
        };
        for i in 0..(ATA_FAST_SPIN + ATA_WAIT_SLICES) {
            let raw = Self::reg_r16(ata::ALT_STATUS_CTRL);
            self.last_raw_status = raw;
            let st = (raw & 0xFF) as u8;
            self.last_status = st;
            if raw == 0xFF7F || raw == 0xFFFF || st == 0xFF {
                return Err(status::ERR_HARDWARE);
            }
            if (st & busy_mask) == 0 {
                return Ok(st);
            }
            if i >= ATA_FAST_SPIN {
                delay_us(ATA_WAIT_SLICE_US);
            }
        }
        Err(status::ERR_BUSY)
    }

    #[inline]
    unsafe fn wait_not_busy(&mut self) -> Result<u8, i32> {
        self.wait_status(false)
    }

    #[inline]
    unsafe fn wait_idle(&mut self) -> Result<u8, i32> {
        self.wait_status(true)
    }

    unsafe fn wait_drq(&mut self) -> Result<(), i32> {
        for i in 0..(ATA_FAST_SPIN + ATA_WAIT_SLICES) {
            let raw = Self::reg_r16(ata::ALT_STATUS_CTRL);
            self.last_raw_status = raw;
            let st = (raw & 0xFF) as u8;
            self.last_status = st;
            if raw == 0xFF7F || raw == 0xFFFF || st == 0xFF {
                return Err(status::ERR_HARDWARE);
            }
            if (st & ata::STAT_BSY) == 0 {
                if (st & (ata::STAT_ERR | ata::STAT_DF)) != 0 {
                    self.last_error = Self::reg_r(ata::ERROR_FEATURE);
                    return Err(status::ERR_HARDWARE);
                }
                if (st & ata::STAT_DRQ) != 0 {
                    return Ok(());
                }
            }
            if i >= ATA_FAST_SPIN {
                delay_us(ATA_WAIT_SLICE_US);
            }
        }
        Err(status::ERR_BUSY)
    }

    /// Probes drive `drive` (`0` = master, `1` = slave) via SPEED ATA reset + `IDENTIFY DEVICE (0xEC)`.
    pub fn identify(&mut self, drive: u8, speed_rev: u16) -> Result<(), i32> {
        let idx = (drive & 1) as usize;
        self.speed_rev = speed_rev;
        self.drives[idx] = DriveState::new();
        self.last_error = 0;
        self.probe_stage = 1;

        self.bus_reset();

        unsafe {
            // Select target drive (`0xA0` = master, `0xB0` = slave) and disable ATA IRQ assertion.
            Self::reg_w(ata::ALT_STATUS_CTRL, 0x02);
            let _ = self.wait_idle();
            let dev_sel = 0xA0 | ((drive & 1) << 4);
            Self::reg_w(ata::DEVICE, dev_sel);
            Self::delay_400ns();

            let raw0 = Self::reg_r16(ata::STATUS_CMD);
            self.last_raw_status = raw0;
            let st0 = (raw0 & 0xFF) as u8;
            self.last_status = st0;
            // `0xFF7F` / `0xFFFF` / `st0 == 0xFF` indicate a floating bus with no HDD attached.
            // Note: `st0 == 0x00` (`BSY=0, DRDY=0`) is normal immediately after ATA hard/soft reset
            // on both real PS2 drives and PCSX2 DEV9 until `EXECUTE DEVICE DIAGNOSTIC (0x90)` runs.
            if raw0 == 0xFF7F || raw0 == 0xFFFF || st0 == 0xFF {
                self.probe_stage = 2;
                return Err(status::ERR_HARDWARE);
            }

            let st_ready = self.wait_idle()?;
            if (st_ready & ata::STAT_DRDY) == 0 {
                // Bring drive into READY state via EXECUTE DEVICE DIAGNOSTIC (0x90).
                self.probe_stage = 3;
                Self::reg_w(ata::STATUS_CMD, ata::CMD_EXECUTE_DEVICE_DIAG);
                Self::delay_400ns();
                let _ = self.wait_idle()?;
                // Re-select target drive after diagnostic resets device selection to drive 0.
                Self::reg_w(ata::DEVICE, dev_sel);
                Self::delay_400ns();
                let st_re = self.wait_idle()?;
                if (st_re & ata::STAT_DRDY) == 0 {
                    return Err(status::ERR_HARDWARE);
                }
            }

            self.probe_stage = 4;
            Self::reg_w(ata::SECTOR_COUNT, 0);
            Self::reg_w(ata::LBA_LOW, 0);
            Self::reg_w(ata::LBA_MID, 0);
            Self::reg_w(ata::LBA_HIGH, 0);
            Self::reg_w(ata::STATUS_CMD, ata::CMD_IDENTIFY_DEVICE);
            Self::delay_400ns();

            let raw1 = Self::reg_r16(ata::STATUS_CMD);
            self.last_raw_status = raw1;
            let st1 = (raw1 & 0xFF) as u8;
            self.last_status = st1;
            if raw1 == 0xFF7F || raw1 == 0xFFFF || st1 == 0x00 || st1 == 0xFF {
                self.probe_stage = 5;
                return Err(status::ERR_HARDWARE);
            }
            self.probe_stage = 6;
            self.wait_drq()?;

            // Stream all 256 IDENTIFY words without allocating a 512 B array on the IOP thread stack.
            let mut model = [b' '; 40];
            let mut w49 = 0u16;
            let mut w60 = 0u16;
            let mut w61 = 0u16;
            let mut w82 = 0u16;
            let mut w83 = 0u16;
            let mut w100 = 0u16;
            let mut w101 = 0u16;
            let mut w102 = 0u16;
            let mut w103 = 0u16;
            for i in 0..256usize {
                let w = mmio_read16(EXP_BAY_BASE + ata::DATA);
                if (27..47).contains(&i) {
                    let k = (i - 27) * 2;
                    model[k] = (w >> 8) as u8;
                    model[k + 1] = (w & 0xFF) as u8;
                } else {
                    match i {
                        49 => w49 = w,
                        60 => w60 = w,
                        61 => w61 = w,
                        82 => w82 = w,
                        83 => w83 = w,
                        100 => w100 = w,
                        101 => w101 = w,
                        102 => w102 = w,
                        103 => w103 = w,
                        _ => {}
                    }
                }
            }
            let _ = Self::reg_r16(ata::STATUS_CMD);

            let mut flags = ata_flags::PRESENT;
            if (w49 & (1 << 9)) != 0 {
                flags |= ata_flags::LBA28;
            }
            if (w49 & (1 << 8)) != 0 {
                flags |= ata_flags::DMA_SUPPORTED;
            }
            if (w82 & (1 << 5)) != 0 {
                flags |= ata_flags::WRITE_CACHE;
            }
            let lba28_sectors = (u32::from(w61) << 16) | u32::from(w60);
            let lba48_supported = (w83 & (1 << 10)) != 0;
            let mut lba48 = false;
            let total = if lba48_supported {
                flags |= ata_flags::LBA48;
                lba48 = true;
                u64::from(w100)
                    | (u64::from(w101) << 16)
                    | (u64::from(w102) << 32)
                    | (u64::from(w103) << 48)
            } else {
                u64::from(lba28_sectors)
            };

            let d = &mut self.drives[idx];
            d.present = true;
            d.lba48 = lba48;
            d.flags = flags;
            d.total_sectors = total;
            d.model = model;
            self.probe_stage = 7;
            Ok(())
        }
    }

    unsafe fn issue_lba_cmd(
        &mut self,
        drive: u8,
        lba: u64,
        count: u8,
        cmd28: u8,
        cmd48: u8,
    ) -> Result<(), i32> {
        let d = self.drives[(drive & 1) as usize];
        let end_lba = lba.saturating_add(u64::from(count));
        let needs_48 = end_lba > (1u64 << 28);
        if needs_48 && !d.lba48 {
            return Err(status::ERR_TOO_LARGE);
        }
        // Per ATA-6, wait for BSY=0 and DRQ=0 BEFORE writing the DEVICE register.
        self.wait_idle()?;
        if needs_48 {
            let dev = 0x40 | ((drive & 1) << 4);
            Self::reg_w(ata::DEVICE, dev);
            Self::delay_400ns();
            self.wait_idle()?;
            // High bytes first (LBA48 HOB), then low bytes.
            Self::reg_w(ata::SECTOR_COUNT, 0);
            Self::reg_w(ata::LBA_LOW, ((lba >> 24) & 0xFF) as u8);
            Self::reg_w(ata::LBA_MID, ((lba >> 32) & 0xFF) as u8);
            Self::reg_w(ata::LBA_HIGH, ((lba >> 40) & 0xFF) as u8);
            Self::reg_w(ata::SECTOR_COUNT, count);
            Self::reg_w(ata::LBA_LOW, (lba & 0xFF) as u8);
            Self::reg_w(ata::LBA_MID, ((lba >> 8) & 0xFF) as u8);
            Self::reg_w(ata::LBA_HIGH, ((lba >> 16) & 0xFF) as u8);
            Self::reg_w(ata::STATUS_CMD, cmd48);
        } else {
            let dev = 0xE0 | ((drive & 1) << 4) | (((lba >> 24) & 0x0F) as u8);
            Self::reg_w(ata::DEVICE, dev);
            Self::delay_400ns();
            self.wait_idle()?;
            Self::reg_w(ata::SECTOR_COUNT, count);
            Self::reg_w(ata::LBA_LOW, (lba & 0xFF) as u8);
            Self::reg_w(ata::LBA_MID, ((lba >> 8) & 0xFF) as u8);
            Self::reg_w(ata::LBA_HIGH, ((lba >> 16) & 0xFF) as u8);
            Self::reg_w(ata::STATUS_CMD, cmd28);
        }
        Self::delay_400ns();
        Ok(())
    }

    /// Reads `count` sectors (`1..=8`) from `lba` into `dst` (must be `>= count * 512` bytes).
    pub fn read_sectors(
        &mut self,
        drive: u8,
        lba: u64,
        count: u8,
        dst: &mut [u8],
    ) -> Result<u16, i32> {
        let d = self.drives[(drive & 1) as usize];
        let n = usize::from(count);
        if !d.present {
            return Err(status::ERR_HARDWARE);
        }
        if n == 0 || n > ATA_MAX_BURST_SECTORS || dst.len() < n * ATA_SECTOR_BYTES {
            return Err(status::ERR_TOO_LARGE);
        }
        if d.total_sectors == 0 || lba.saturating_add(n as u64) > d.total_sectors {
            return Err(status::ERR_TOO_LARGE);
        }

        unsafe {
            self.issue_lba_cmd(
                drive,
                lba,
                count,
                ata::CMD_READ_SECTORS,
                ata::CMD_READ_SECTORS_EXT,
            )?;
            let aligned = ((dst.as_ptr() as usize) & 1) == 0;
            for s in 0..n {
                self.wait_drq()?;
                let base = s * ATA_SECTOR_BYTES;
                if aligned {
                    let out16 = dst.as_mut_ptr().add(base).cast::<u16>();
                    for w in 0..256 {
                        core::ptr::write(out16.add(w), mmio_read16(EXP_BAY_BASE + ata::DATA));
                    }
                } else {
                    for w in 0..256 {
                        let word = mmio_read16(EXP_BAY_BASE + ata::DATA).to_le_bytes();
                        dst[base + w * 2] = word[0];
                        dst[base + w * 2 + 1] = word[1];
                    }
                }
            }
            let st = self.wait_not_busy()?;
            if (st & (ata::STAT_ERR | ata::STAT_DF)) != 0 {
                self.last_error = Self::reg_r(ata::ERROR_FEATURE);
                return Err(status::ERR_HARDWARE);
            }
        }
        self.read_ops = self.read_ops.wrapping_add(1);
        Ok(u16::from(count))
    }

    /// Writes `count` sectors (`1..=8`) from `src` to `lba`.
    pub fn write_sectors(
        &mut self,
        drive: u8,
        lba: u64,
        count: u8,
        src: &[u8],
    ) -> Result<u16, i32> {
        let d = self.drives[(drive & 1) as usize];
        let n = usize::from(count);
        if !d.present {
            return Err(status::ERR_HARDWARE);
        }
        if n == 0 || n > ATA_MAX_BURST_SECTORS || src.len() < n * ATA_SECTOR_BYTES {
            return Err(status::ERR_TOO_LARGE);
        }
        if d.total_sectors == 0 || lba.saturating_add(n as u64) > d.total_sectors {
            return Err(status::ERR_TOO_LARGE);
        }

        unsafe {
            self.issue_lba_cmd(
                drive,
                lba,
                count,
                ata::CMD_WRITE_SECTORS,
                ata::CMD_WRITE_SECTORS_EXT,
            )?;
            let aligned = ((src.as_ptr() as usize) & 1) == 0;
            for s in 0..n {
                self.wait_drq()?;
                let base = s * ATA_SECTOR_BYTES;
                if aligned {
                    let in16 = src.as_ptr().add(base).cast::<u16>();
                    for w in 0..256 {
                        mmio_write16(EXP_BAY_BASE + ata::DATA, core::ptr::read(in16.add(w)));
                    }
                } else {
                    for w in 0..256 {
                        let word = u16::from_le_bytes([src[base + w * 2], src[base + w * 2 + 1]]);
                        mmio_write16(EXP_BAY_BASE + ata::DATA, word);
                    }
                }
            }
            let st = self.wait_not_busy()?;
            if (st & (ata::STAT_ERR | ata::STAT_DF)) != 0 {
                self.last_error = Self::reg_r(ata::ERROR_FEATURE);
                return Err(status::ERR_HARDWARE);
            }
        }
        self.write_ops = self.write_ops.wrapping_add(1);
        Ok(u16::from(count))
    }

    /// Flushes the drive's volatile write cache to non-volatile platters/flash.
    pub fn flush_cache(&mut self, drive: u8) -> Result<(), i32> {
        let d = self.drives[(drive & 1) as usize];
        if !d.present {
            return Err(status::ERR_HARDWARE);
        }
        unsafe {
            self.wait_idle()?;
            Self::reg_w(ata::DEVICE, 0xE0 | ((drive & 1) << 4));
            Self::delay_400ns();
            self.wait_idle()?;
            let cmd = if d.lba48 {
                ata::CMD_FLUSH_CACHE_EXT
            } else {
                ata::CMD_FLUSH_CACHE
            };
            Self::reg_w(ata::STATUS_CMD, cmd);
            Self::delay_400ns();
            let st = self.wait_not_busy()?;
            if (st & (ata::STAT_ERR | ata::STAT_DF)) != 0 {
                self.last_error = Self::reg_r(ata::ERROR_FEATURE);
                return Err(status::ERR_HARDWARE);
            }
        }
        Ok(())
    }

    /// Issues `STANDBY IMMEDIATE (0xE0)` to spin down the HDD cleanly before power-off.
    pub fn standby(&mut self, drive: u8) -> Result<(), i32> {
        let d = self.drives[(drive & 1) as usize];
        if !d.present {
            return Err(status::ERR_HARDWARE);
        }
        unsafe {
            self.wait_idle()?;
            Self::reg_w(ata::DEVICE, 0xE0 | ((drive & 1) << 4));
            Self::delay_400ns();
            self.wait_idle()?;
            Self::reg_w(ata::STATUS_CMD, ata::CMD_STANDBY_IMMEDIATE);
            Self::delay_400ns();
            let st = self.wait_not_busy()?;
            if (st & (ata::STAT_ERR | ata::STAT_DF)) != 0 {
                self.last_error = Self::reg_r(ata::ERROR_FEATURE);
                return Err(status::ERR_HARDWARE);
            }
        }
        Ok(())
    }
}
