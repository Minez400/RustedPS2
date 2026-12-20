//! Real PlayStation 2 IOP `AUDSRV` (`0x0870_884E`) SIFRPC driver for PCM streaming & ADPCM SFX.
//!
//! RPC command IDs, struct layouts, and logarithmic SPU2 volume LUT verified against
//! `ps2dev/ps2sdk` `ee/rpc/audsrv/{include/audsrv.h, src/audsrv_rpc.h, src/audsrv_rpc.c}`.

/// Official `AUDSRV` IOP SIFRPC Server ID (`ps2sdk/ee/rpc/audsrv/include/audsrv.h`).
pub const AUDSRV_IRX_ID: u32 = 0x0870_884E;

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudsrvFn {
    Init = 0x0000,
    Quit = 0x0001,
    FormatOk = 0x0002,
    SetFormat = 0x0003,
    PlayAudio = 0x0004,
    WaitAudio = 0x0005,
    StopAudio = 0x0006,
    SetVolume = 0x0007,
    SetThreshold = 0x0008,
    PlayCd = 0x0009,
    StopCd = 0x000A,
    GetCdPos = 0x000B,
    GetTrackPos = 0x000C,
    GetNumTracks = 0x000D,
    GetTrackOffset = 0x000E,
    PauseCd = 0x0011,
    ResumeCd = 0x0012,
    PlaySectors = 0x0013,
    GetCdStatus = 0x0014,
    GetCdType = 0x0015,
    InitAdpcm = 0x0016,
    LoadAdpcm = 0x0017,
    PlayAdpcm = 0x0018,
    AdpcmSetVolume = 0x0019,
    Available = 0x001A,
    Queued = 0x001B,
    FreeAdpcm = 0x001C,
    IsAdpcmPlaying = 0x001D,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudsrvError {
    RpcNotReady,
    OutOfMemory,
    CallFailed(i32),
}

/// `audsrv_fmt_t` (`12` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudsrvFmt {
    pub freq: i32,
    pub bits: i32,
    pub channels: i32,
}

impl AudsrvFmt {
    pub const CD_44K_STEREO: Self = Self {
        freq: 44_100,
        bits: 16,
        channels: 2,
    };

    pub const PS2_48K_STEREO: Self = Self {
        freq: 48_000,
        bits: 16,
        channels: 2,
    };
}

/// `audsrv_adpcm_t` (`20` bytes on 32-bit EE ILP32 ABI).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudsrvAdpcm {
    pub pitch: i32,
    pub loop_mode: i32,
    pub channels: i32,
    pub buffer: u32,
    pub size: i32,
}

/// Logarithmic SPU2 gain curve (`0..=100` quantized into 26 steps -> `0..=0x3FFF`) from `audsrv_rpc.c`.
pub const SPU2_VOL_LUT: [u16; 26] = [
    0x0000, 0x0000, 0x0096, 0x0190, 0x0230, 0x0320, 0x042E, 0x0532, 0x05FA, 0x06C2, 0x088E, 0x09F6,
    0x0BC2, 0x0DC0, 0x0FF0, 0x118A, 0x1482, 0x1752, 0x1B4E, 0x1F40, 0x2378, 0x28D2, 0x2EFE, 0x34F8,
    0x3A5C, 0x3FFF,
];

#[inline]
pub const fn volume_to_spu2_gain(volume_0_to_100: i32) -> u16 {
    let clamped = if volume_0_to_100 < 0 {
        0
    } else if volume_0_to_100 > 100 {
        100
    } else {
        volume_0_to_100
    };
    SPU2_VOL_LUT[(clamped / 4) as usize]
}

/// Computes `(left_gain, right_gain)` SPU2 registers for `volume` (`0..=100`) and `pan` (`-100..=+100`).
#[inline]
pub const fn pan_and_volume_gains(volume_0_to_100: i32, pan: i32) -> (u16, u16) {
    let v = if volume_0_to_100 < 0 {
        0
    } else if volume_0_to_100 > 100 {
        100
    } else {
        volume_0_to_100
    };
    let p = if pan < -100 {
        -100
    } else if pan > 100 {
        100
    } else {
        pan
    };
    let mut vl = v;
    let mut vr = v;
    if p < 0 {
        vr = (vr * (100 + p)) / 100;
    } else if p > 0 {
        vl = (vl * (100 - p)) / 100;
    }
    (volume_to_spu2_gain(vl), volume_to_spu2_gain(vr))
}

#[inline]
pub const fn encode_adpcm_load_args(iop_addr: u32, size: u32, sample_id: u32) -> [u32; 3] {
    [iop_addr, size, sample_id]
}

#[cfg(target_arch = "mips")]
pub mod hw {
    use core::ptr::{read_volatile, write_volatile};

    use ps2_hal::critical::CriticalCell;
    use ps2_hal::syscall::ee_sync;

    use crate::iop::hw::{alloc_iop_heap, dma_upload_to_iop, free_iop_heap};
    use crate::sif_rpc::hw::{iop_reboot_count, AlignedDmaBuf, SifRpcClient};

    use super::*;

    static AUDSRV_CLIENT: SifRpcClient = SifRpcClient::new();
    static AUDSRV_INIT_EPOCH: CriticalCell<u32> = CriticalCell::new(u32::MAX);
    static SBUFF: AlignedDmaBuf<[u32; 4096]> = AlignedDmaBuf::new([0; 4096]);

    fn ensure_bound() -> Result<bool, AudsrvError> {
        if !AUDSRV_CLIENT.is_bound() {
            AUDSRV_INIT_EPOCH.set(u32::MAX);
        }
        AUDSRV_CLIENT
            .ensure_bound(AUDSRV_IRX_ID, 8192)
            .map_err(|_| AudsrvError::RpcNotReady)
    }

    fn call_words(func: AudsrvFn, words: &[u32], recv_words: usize) -> Result<i32, AudsrvError> {
        if !ensure_bound()? {
            return Err(AudsrvError::RpcNotReady);
        }
        SBUFF.with_uncached(|sb_arr, phys| {
            let sb_uc = sb_arr.cast::<u32>();
            for (i, &w) in words.iter().enumerate() {
                unsafe { write_volatile(sb_uc.add(i), w) };
            }
            AUDSRV_CLIENT
                .call_bound_uncached(
                    func as i32,
                    phys,
                    (words.len() * 4).max(4),
                    phys,
                    (recv_words * 4).max(4),
                )
                .map_err(|_| AudsrvError::RpcNotReady)?;
            Ok(unsafe { read_volatile(sb_uc) as i32 })
        })
    }

    /// Binds and initializes `AUDSRV` IOP service (non-blocking fail cleanly if IOP IRX not loaded).
    pub fn audsrv_init() -> Result<(), AudsrvError> {
        let epoch = iop_reboot_count();
        if AUDSRV_INIT_EPOCH.get() == epoch && AUDSRV_CLIENT.is_bound() {
            return Ok(());
        }
        if !ensure_bound()? {
            return Err(AudsrvError::RpcNotReady);
        }
        let ret = SBUFF.with_uncached(|sb_arr, phys| {
            AUDSRV_CLIENT
                .call_bound_uncached(AudsrvFn::Init as i32, phys, 64, phys, 64)
                .map_err(|_| AudsrvError::RpcNotReady)?;
            Ok(unsafe { read_volatile(sb_arr.cast::<u32>()) as i32 })
        })?;
        if ret != 0 {
            return Err(AudsrvError::CallFailed(ret));
        }
        let _ = call_words(AudsrvFn::InitAdpcm, &[0], 1);
        AUDSRV_INIT_EPOCH.set(epoch);
        Ok(())
    }

    pub fn audsrv_quit() -> Result<(), AudsrvError> {
        let rc = call_words(AudsrvFn::Quit, &[0], 1)?;
        AUDSRV_INIT_EPOCH.set(u32::MAX);
        if rc == 0 {
            Ok(())
        } else {
            Err(AudsrvError::CallFailed(rc))
        }
    }

    pub fn audsrv_set_format(fmt: AudsrvFmt) -> Result<(), AudsrvError> {
        let rc = call_words(
            AudsrvFn::SetFormat,
            &[fmt.freq as u32, fmt.bits as u32, fmt.channels as u32],
            1,
        )?;
        if rc == 0 {
            Ok(())
        } else {
            Err(AudsrvError::CallFailed(rc))
        }
    }

    pub fn audsrv_set_volume(volume_0_to_100: i32) -> Result<(), AudsrvError> {
        let gain = u32::from(volume_to_spu2_gain(volume_0_to_100));
        let rc = call_words(AudsrvFn::SetVolume, &[gain], 1)?;
        if rc == 0 {
            Ok(())
        } else {
            Err(AudsrvError::CallFailed(rc))
        }
    }

    pub fn audsrv_set_threshold(bytes: usize) -> Result<(), AudsrvError> {
        let rc = call_words(AudsrvFn::SetThreshold, &[bytes as u32], 1)?;
        if rc == 0 {
            Ok(())
        } else {
            Err(AudsrvError::CallFailed(rc))
        }
    }

    pub fn audsrv_available() -> Result<usize, AudsrvError> {
        let rc = call_words(AudsrvFn::Available, &[0], 1)?;
        Ok(rc.max(0) as usize)
    }

    pub fn audsrv_queued() -> Result<usize, AudsrvError> {
        let rc = call_words(AudsrvFn::Queued, &[0], 1)?;
        Ok(rc.max(0) as usize)
    }

    /// Streams raw PCM bytes to AUDSRV's ring buffer in chunks up to `16380` bytes.
    pub fn audsrv_play_audio(pcm: &[u8]) -> Result<usize, AudsrvError> {
        if pcm.is_empty() {
            return Ok(0);
        }
        if !ensure_bound()? {
            return Err(AudsrvError::RpcNotReady);
        }
        let max_copy = 16_368;
        // Write bulk PCM payload via UCAB (0x3000_0000) for write-combining bursts, then read
        // the 4-byte reply word through the uncached (0x2000_0000) alias.
        SBUFF.with_ucab(|sb_ucab_arr, sb_uc_arr, phys| {
            let sb_ucab = sb_ucab_arr.cast::<u8>();
            let sb_uc_words = sb_uc_arr.cast::<u32>();

            let mut offset = 0usize;
            let mut total_sent = 0usize;
            while offset < pcm.len() {
                let copy = (pcm.len() - offset).min(max_copy);
                unsafe {
                    core::ptr::write_unaligned(sb_ucab.cast::<u32>(), copy as u32);
                    core::ptr::copy_nonoverlapping(pcm.as_ptr().add(offset), sb_ucab.add(4), copy);
                }
                ee_sync();
                AUDSRV_CLIENT
                    .call_bound_uncached(AudsrvFn::PlayAudio as i32, phys, copy + 4, phys, 4)
                    .map_err(|_| AudsrvError::RpcNotReady)?;
                let copied = unsafe { read_volatile(sb_uc_words) as i32 };
                if copied < 0 {
                    return Err(AudsrvError::CallFailed(copied));
                }
                let accepted = (copied as usize).min(copy);
                total_sent += accepted;
                offset += accepted;
                if accepted < copy {
                    break;
                }
            }
            Ok(total_sent)
        })
    }

    pub fn audsrv_stop_audio() -> Result<(), AudsrvError> {
        let _ = call_words(AudsrvFn::StopAudio, &[0], 1)?;
        Ok(())
    }

    /// Uploads a `.vag` buffer to SPU2 hardware RAM via AUDSRV + IOP Heap and returns metadata.
    pub fn audsrv_load_adpcm(vag_bytes: &[u8], sample_id: u32) -> Result<AudsrvAdpcm, AudsrvError> {
        if vag_bytes.is_empty() {
            return Err(AudsrvError::CallFailed(-1));
        }
        let aligned = (vag_bytes.len() + 15) & !15;
        let iop_addr = alloc_iop_heap(aligned).map_err(|_| AudsrvError::RpcNotReady)?;
        if iop_addr == 0 {
            return Err(AudsrvError::OutOfMemory);
        }
        if dma_upload_to_iop(vag_bytes, iop_addr).is_err() {
            let _ = free_iop_heap(iop_addr);
            return Err(AudsrvError::RpcNotReady);
        }

        let args = encode_adpcm_load_args(iop_addr, vag_bytes.len() as u32, sample_id);
        let res = if !ensure_bound()? {
            Err(AudsrvError::RpcNotReady)
        } else {
            SBUFF.with_uncached(|sb_arr, phys| {
                let sb_uc = sb_arr.cast::<u32>();
                for (i, &w) in args.iter().enumerate() {
                    unsafe { write_volatile(sb_uc.add(i), w) };
                }
                AUDSRV_CLIENT
                    .call_bound_uncached(
                        AudsrvFn::LoadAdpcm as i32,
                        phys,
                        args.len() * 4,
                        phys,
                        16,
                    )
                    .map_err(|_| AudsrvError::RpcNotReady)?;
                let err_code = unsafe { read_volatile(sb_uc) as i32 };
                if err_code != 0 {
                    return Err(AudsrvError::CallFailed(err_code));
                }
                Ok(AudsrvAdpcm {
                    pitch: unsafe { read_volatile(sb_uc.add(1)) as i32 },
                    loop_mode: unsafe { read_volatile(sb_uc.add(2)) as i32 },
                    channels: unsafe { read_volatile(sb_uc.add(3)) as i32 },
                    buffer: sample_id,
                    size: vag_bytes.len() as i32,
                })
            })
        };
        let _ = free_iop_heap(iop_addr);
        res
    }

    pub fn audsrv_ch_play_adpcm(channel: i32, sample_id: u32) -> Result<i32, AudsrvError> {
        call_words(AudsrvFn::PlayAdpcm, &[channel as u32, sample_id], 1)
    }

    pub fn audsrv_adpcm_set_volume_pan(
        channel: i32,
        volume_0_to_100: i32,
        pan: i32,
    ) -> Result<(), AudsrvError> {
        let (vl, vr) = pan_and_volume_gains(volume_0_to_100, pan);
        let rc = call_words(
            AudsrvFn::AdpcmSetVolume,
            &[channel as u32, u32::from(vl), u32::from(vr)],
            1,
        )?;
        if rc == 0 {
            Ok(())
        } else {
            Err(AudsrvError::CallFailed(rc))
        }
    }

    pub fn audsrv_free_adpcm(sample_id: u32) -> Result<(), AudsrvError> {
        let _ = call_words(AudsrvFn::FreeAdpcm, &[sample_id], 1)?;
        Ok(())
    }

    pub fn audsrv_is_adpcm_playing(channel: i32, sample_id: u32) -> Result<bool, AudsrvError> {
        Ok(call_words(AudsrvFn::IsAdpcmPlaying, &[channel as u32, sample_id], 1)? != 0)
    }
}
