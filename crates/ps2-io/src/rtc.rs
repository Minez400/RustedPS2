//! PlayStation 2 Real-Time Clock (RTC) via CDVD S-Command `sceCdReadClock` (`0x8000_0593`).

/// Decoded PlayStation 2 Real-Time Clock timestamp (`year` = 2000..=2099).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ps2DateTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

/// Converts a single Binary-Coded Decimal (BCD) byte (`0x00..=0x99`) to binary (`0..=99`).
#[inline]
pub const fn bcd_to_u8(bcd: u8) -> u8 {
    ((bcd >> 4) & 0x0F) * 10 + (bcd & 0x0F)
}

impl Ps2DateTime {
    /// Decodes the 8-byte Sony `sceCdCLOCK` structure returned by `CdReadClock`:
    /// `[stat, second, minute, hour, pad, day, month, year]` (all BCD, year since 2000).
    pub const fn from_cdvd_clock_bytes(raw: &[u8; 8]) -> Self {
        let sec = bcd_to_u8(raw[1]);
        let min = bcd_to_u8(raw[2]);
        let hour = bcd_to_u8(raw[3]);
        let day = bcd_to_u8(raw[5]);
        let month = bcd_to_u8(raw[6] & 0x1F);
        let year = 2000u16 + (bcd_to_u8(raw[7]) as u16);
        Self {
            year,
            month,
            day,
            hour,
            minute: min,
            second: sec,
        }
    }
}

/// CDVD S-Command SIFRPC server ID (`CD_SERVER_SCMD` in `ps2sdk/ee/rpc/cdvd/src/libcdvd.c`).
pub const CDVD_SCMD_SERVER_ID: u32 = 0x8000_0593;
/// S-Command RPC function ID for `sceCdReadClock`.
pub const CDVD_SCMD_READ_CLOCK: i32 = 0x01;

#[cfg(target_arch = "mips")]
pub mod hw {
    use core::ptr::read_volatile;

    use super::{Ps2DateTime, CDVD_SCMD_READ_CLOCK, CDVD_SCMD_SERVER_ID};
    use crate::sif_rpc::hw::{AlignedDmaBuf, SifRpcClient};
    use crate::sif_rpc::SifError;

    static CDVD_CLIENT: SifRpcClient = SifRpcClient::new();
    static CDVD_BUF: AlignedDmaBuf<[u8; 64]> = AlignedDmaBuf::new([0; 64]);

    /// Reads the PlayStation 2 battery-backed Real-Time Clock via `CDVD_SCMD`.
    pub fn read_rtc() -> Result<Ps2DateTime, SifError> {
        if !CDVD_CLIENT.ensure_bound(CDVD_SCMD_SERVER_ID, 4096)? {
            return Err(SifError::RpcInitTimeout);
        }
        CDVD_BUF.with_uncached(|buf_uc, phys| {
            CDVD_CLIENT.call_bound_uncached(CDVD_SCMD_READ_CLOCK, phys, 0, phys, 16)?;
            // Response layout in `libcdvd.c`: word 0 = result (non-zero ok), bytes 4..12 = sceCdCLOCK[8].
            let base_uc = buf_uc.cast::<u8>();
            let status = unsafe { read_volatile(base_uc.cast::<i32>()) };
            if status == 0 {
                return Err(SifError::IopNotReady);
            }
            let mut raw = [0u8; 8];
            for (i, slot) in raw.iter_mut().enumerate() {
                *slot = unsafe { read_volatile(base_uc.add(4 + i)) };
            }
            if raw[0] != 0 {
                return Err(SifError::IopNotReady);
            }
            Ok(Ps2DateTime::from_cdvd_clock_bytes(&raw))
        })
    }
}
