//! SPU2 Core 1 looped AutoDMA ring buffer, resampling, and hardware setup.

use core::ffi::c_void;
use core::ptr;

#[cfg(target_arch = "mips")]
use ps2_iop::kernel::{IopSemaParam, IopThreadParam, SEMA_ATTR_FIFO, TH_ATTR_C};
use ps2_iop::kernel::{SifRpcQueueSlot, SifRpcServerSlot};
use ps2_iop::sync::{DmaStatic, IrqCell};

pub mod libsd {
    use core::ffi::c_void;

    pub type SdIntrCallback = extern "C" fn(*mut c_void) -> i32;

    pub const SD_PARAM_MMIX: u16 = 0x08 << 8;
    pub const SD_PARAM_MVOLL: u16 = (0x09 << 8) | 0x80;
    pub const SD_PARAM_MVOLR: u16 = (0x0A << 8) | 0x80;
    pub const SD_PARAM_AVOLL: u16 = (0x0D << 8) | 0x80;
    pub const SD_PARAM_AVOLR: u16 = (0x0E << 8) | 0x80;
    pub const SD_PARAM_BVOLL: u16 = (0x0F << 8) | 0x80;
    pub const SD_PARAM_BVOLR: u16 = (0x10 << 8) | 0x80;

    pub const SD_CORE_EFFECT_ENABLE: u16 = 0x2;
    pub const SD_CORE_MUTE_ENABLE: u16 = 0x6;

    pub const SD_TRANS_WRITE: u16 = 0;
    pub const SD_TRANS_STOP: u16 = 2;
    pub const SD_TRANS_LOOP: u16 = 0x10;

    ps2_iop::iop_import_lib!(
        lib = "libsd",
        version = 0x0104,
        ascii8 = "libsd\\0\\0\\0",
        fns = [
            4  => pub fn sce_sd_init(flag: i32) -> i32;
            5  => pub fn sce_sd_set_param(entry: u16, value: u16);
            11 => pub fn sce_sd_set_core_attr(entry: u16, value: u16);
            18 => pub fn sce_sd_block_trans(chan: i16, mode: u16, iop_addr: *mut u8, size: u32) -> i32;
            20 => pub fn sce_sd_block_trans_status(chan: i16, flag: i16) -> u32;
            21 => pub fn sce_sd_set_trans_callback(core: i32, cb: Option<SdIntrCallback>) -> *mut c_void;
        ]
    );
}

/// 64 KB power-of-two PCM ring buffer (~1.36 s @ 24 kHz 16-bit mono, zero bytes in IRX via `.bss`).
pub const RING_CAP: usize = 65_536;
pub const RING_MASK: usize = RING_CAP - 1;
/// Low-latency default pre-buffer (3 KB = ~32 ms @ 24 kHz stereo) so interactive synths start promptly.
/// Long streams (e.g. R2VS video/BGM) can raise this via `FN_SET_THRESHOLD (0x0008)`.
pub const DEFAULT_PRIME_THRESHOLD: usize = 3_072;
pub const MAX_PRIME_THRESHOLD: usize = 49_152;
/// Two 2048-byte AutoDMA halves (each half = two 1024-byte SPU2 512L/512R blocks = 10.67 ms).
const DMA_HALF_BYTES: usize = 2048;
pub const DMA_BUF_BYTES: usize = DMA_HALF_BYTES * 2;
pub const RPC_BUF_BYTES: usize = 16_384;

#[repr(C, align(16))]
pub struct AudioBuffers {
    pub rpc_buf: [u8; RPC_BUF_BYTES],
    pub dma_buf: [u8; DMA_BUF_BYTES],
    pub ring: [u8; RING_CAP],
}

/// Shared control state accessed under short `IrqCell` critical sections.
pub struct AudioCtrl {
    pub r_head: usize,
    pub r_tail: usize,
    pub reset_epoch: u32,
    pub sample_rate: u32,
    pub step_q16: u32,
    pub channels: u32,
    pub prime_threshold: usize,
    pub volume_spu2: u16,
    pub dma_sema: i32,
    pub hw_started: bool,
    pub feeder_started: bool,
    pub priming: bool,
}

/// Feeder-thread-only resampler state (never touched by RPC or ISR).
pub struct ResamplerState {
    pub last_epoch: u32,
    pub phase_q16: u32,
    pub prev_l: i16,
    pub prev_r: i16,
    pub cur_l: i16,
    pub cur_r: i16,
}

impl ResamplerState {
    pub const fn new() -> Self {
        Self {
            last_epoch: 0,
            phase_q16: 0,
            prev_l: 0,
            prev_r: 0,
            cur_l: 0,
            cur_r: 0,
        }
    }

    #[inline]
    pub fn reset(&mut self, epoch: u32) {
        self.last_epoch = epoch;
        self.phase_q16 = 0;
        self.prev_l = 0;
        self.prev_r = 0;
        self.cur_l = 0;
        self.cur_r = 0;
    }
}

pub static RPC_QUEUE: DmaStatic<SifRpcQueueSlot> = DmaStatic::new(SifRpcQueueSlot::zeroed());
pub static RPC_SERVER: DmaStatic<SifRpcServerSlot> = DmaStatic::new(SifRpcServerSlot::zeroed());
pub static AUDIO_BUFS: DmaStatic<AudioBuffers> = DmaStatic::new(AudioBuffers {
    rpc_buf: [0; RPC_BUF_BYTES],
    dma_buf: [0; DMA_BUF_BYTES],
    ring: [0; RING_CAP],
});
pub static AUDIO_CTRL: IrqCell<AudioCtrl> = IrqCell::new(AudioCtrl {
    r_head: 0,
    r_tail: 0,
    reset_epoch: 1,
    sample_rate: 24_000,
    step_q16: (24_000u32 << 16) / 48_000,
    channels: 1,
    prime_threshold: DEFAULT_PRIME_THRESHOLD,
    volume_spu2: 0x3FFF,
    dma_sema: -1,
    hw_started: false,
    feeder_started: false,
    priming: true,
});
static FEEDER_STATE: DmaStatic<ResamplerState> = DmaStatic::new(ResamplerState::new());

#[inline]
pub fn ring_used(head: usize, tail: usize) -> usize {
    head.wrapping_sub(tail) & RING_MASK
}

#[inline]
pub fn ring_free(head: usize, tail: usize) -> usize {
    (RING_CAP - 1) - ring_used(head, tail)
}

#[inline]
pub fn reset_ring_state(st: &mut AudioCtrl) {
    st.r_head = 0;
    st.r_tail = 0;
    st.priming = true;
    st.reset_epoch = st.reset_epoch.wrapping_add(1);
}

#[inline]
pub fn compute_step_q16(rate: u32) -> u32 {
    let clamped = rate.clamp(8_000, 48_000);
    // Fits safely in u32 for all rates <= 48_000 (48_000 << 16 = 3_145_728_000 < u32::MAX).
    (clamped << 16) / 48_000
}

#[cfg(target_arch = "mips")]
#[inline]
unsafe fn write_stereo_i16(
    left_ptr: *mut i16,
    right_ptr: *mut i16,
    out_idx: usize,
    l: i16,
    r: i16,
) {
    ptr::write(left_ptr.add(out_idx), l);
    ptr::write(right_ptr.add(out_idx), r);
}

#[cfg(target_arch = "mips")]
extern "C" fn spu2_trans_irq(_arg: *mut c_void) -> i32 {
    let sema = AUDIO_CTRL.with::<crate::intrman::IrqCtrl, _>(|st| {
        if st.hw_started {
            st.dma_sema
        } else {
            -1
        }
    });
    if sema >= 0 {
        unsafe {
            let _ = crate::thsemap::i_signal_sema(sema);
        }
    }
    1
}

/// Checks if `need` bytes are available in the ring (honoring priming threshold) and returns
/// `(r_tail, reset_epoch)` for zero-copy reading without advancing `r_tail` yet.
#[cfg(target_arch = "mips")]
fn peek_ring_block(need: usize) -> Option<(usize, u32)> {
    AUDIO_CTRL.with::<crate::intrman::IrqCtrl, _>(|st| {
        let avail = ring_used(st.r_head, st.r_tail);
        if st.priming {
            let thresh = st.prime_threshold.max(need);
            if avail < thresh {
                return None;
            }
            st.priming = false;
        }
        if avail < need {
            st.priming = true;
            return None;
        }
        Some((st.r_tail, st.reset_epoch))
    })
}

/// Commits consumption of `consumed` bytes only if `reset_epoch` and `r_tail` are unchanged
/// (eliminating the `r_tail == 0` ABA race across `FN_STOP_AUDIO` / `FN_SET_FORMAT`).
#[cfg(target_arch = "mips")]
fn commit_ring_block(expected_tail: usize, expected_epoch: u32, consumed: usize) {
    AUDIO_CTRL.with::<crate::intrman::IrqCtrl, _>(|st| {
        if st.reset_epoch == expected_epoch && st.r_tail == expected_tail {
            st.r_tail = (expected_tail + consumed) & RING_MASK;
        }
    });
}

/// Fills one 2048-byte SPU2 AutoDMA half (two 1024-byte 512L + 512R blocks = 512 stereo frames)
/// directly from the IOP ring buffer (zero stack scratch buffer, zero double-copy) with fast paths
/// for native 48 kHz stereo and 24 kHz stereo.
#[cfg(target_arch = "mips")]
unsafe fn fill_dma_half(rs: &mut ResamplerState, half_idx: usize) {
    let (ch, step_q16, cur_epoch) = AUDIO_CTRL.with::<crate::intrman::IrqCtrl, _>(|st| {
        (st.channels.clamp(1, 2) as usize, st.step_q16, st.reset_epoch)
    });
    if rs.last_epoch != cur_epoch {
        rs.reset(cur_epoch);
    }

    let base = half_idx * DMA_HALF_BYTES;
    let frame_bytes = ch * 2;
    let bufs_ptr = AUDIO_BUFS.as_ptr();
    let ring_ptr = ptr::addr_of!((*bufs_ptr).ring).cast::<u8>();
    let dma_ptr = ptr::addr_of_mut!((*bufs_ptr).dma_buf).cast::<u8>();

    for blk in 0..2 {
        let blk_off = base + blk * 1024;
        let left_bytes = dma_ptr.add(blk_off);
        let left_i16 = left_bytes.cast::<i16>();
        let right_i16 = left_bytes.add(512).cast::<i16>();

        let total_q16 = rs.phase_q16 + step_q16 * 256;
        let in_frames = ((total_q16 >> 16) as usize).min(256);
        let need_per_block = (in_frames * frame_bytes).min(1024);

        let (start_tail, block_epoch) = if need_per_block > 0 {
            match peek_ring_block(need_per_block) {
                Some(pair) => pair,
                None => {
                    ptr::write_bytes(left_bytes, 0, 1024);
                    rs.phase_q16 = 0;
                    rs.prev_l = 0;
                    rs.prev_r = 0;
                    rs.cur_l = 0;
                    rs.cur_r = 0;
                    continue;
                }
            }
        } else {
            (0, cur_epoch)
        };
        if block_epoch != rs.last_epoch {
            rs.reset(block_epoch);
        }

        // Fast path A: native 48 kHz 16-bit stereo (direct aligned i16 deinterleave).
        if step_q16 == 0x1_0000 && ch == 2 && rs.phase_q16 == 0 && need_per_block == 1024 {
            if start_tail + 1024 <= RING_CAP {
                // Contiguous non-wrapping fast path (no per-sample mask needed).
                let mut s = ring_ptr.add(start_tail).cast::<i16>();
                let mut i = 0usize;
                while i < 256 {
                    let l = ptr::read(s);
                    let r = ptr::read(s.add(1));
                    write_stereo_i16(left_i16, right_i16, i, l, r);
                    s = s.add(2);
                    i += 1;
                }
            } else {
                let mut pos = start_tail;
                let mut i = 0usize;
                while i < 256 {
                    let s = ring_ptr.add(pos).cast::<i16>();
                    let l = ptr::read(s);
                    let r = ptr::read(s.add(1));
                    write_stereo_i16(left_i16, right_i16, i, l, r);
                    pos = (pos + 4) & RING_MASK;
                    i += 1;
                }
            }
            rs.prev_l = ptr::read(left_i16.add(255));
            rs.prev_r = ptr::read(right_i16.add(255));
            rs.cur_l = rs.prev_l;
            rs.cur_r = rs.prev_r;
            commit_ring_block(start_tail, block_epoch, 1024);
            continue;
        }

        // Fast path B: 24 kHz 16-bit stereo (2x midpoint linear upsample, zero multiplies).
        if step_q16 == 0x8000 && ch == 2 && rs.phase_q16 == 0 && need_per_block == 512 {
            let mut pos = start_tail;
            let mut prev_l = rs.prev_l;
            let mut prev_r = rs.prev_r;
            let mut cur_l = rs.cur_l;
            let mut cur_r = rs.cur_r;
            let mut i = 0usize;
            while i < 128 {
                let out_i = i * 2;
                write_stereo_i16(left_i16, right_i16, out_i, prev_l, prev_r);
                let mid_l = ((i32::from(prev_l) + i32::from(cur_l)) >> 1) as i16;
                let mid_r = ((i32::from(prev_r) + i32::from(cur_r)) >> 1) as i16;
                write_stereo_i16(left_i16, right_i16, out_i + 1, mid_l, mid_r);
                prev_l = cur_l;
                prev_r = cur_r;
                let s = ring_ptr.add(pos).cast::<i16>();
                cur_l = ptr::read(s);
                cur_r = ptr::read(s.add(1));
                pos = (pos + 4) & RING_MASK;
                i += 1;
            }
            rs.prev_l = prev_l;
            rs.prev_r = prev_r;
            rs.cur_l = cur_l;
            rs.cur_r = cur_r;
            commit_ring_block(start_tail, block_epoch, 512);
            continue;
        }

        // General linear Q15 resampler for any rate in 8..=48 kHz mono/stereo.
        let mut out_idx = 0usize;
        let mut src_off = 0usize;
        let mut pos = start_tail;
        while out_idx < 256 {
            let frac = (rs.phase_q16 >> 1) as i32; // Q15 in 0..32767
            let l = i32::from(rs.prev_l)
                + (((i32::from(rs.cur_l) - i32::from(rs.prev_l)) * frac) >> 15);
            let r = i32::from(rs.prev_r)
                + (((i32::from(rs.cur_r) - i32::from(rs.prev_r)) * frac) >> 15);
            write_stereo_i16(left_i16, right_i16, out_idx, l as i16, r as i16);
            out_idx += 1;
            rs.phase_q16 += step_q16;
            if rs.phase_q16 >= 0x1_0000 {
                rs.phase_q16 -= 0x1_0000;
                rs.prev_l = rs.cur_l;
                rs.prev_r = rs.cur_r;
                if src_off + frame_bytes <= need_per_block {
                    let s = ring_ptr.add(pos).cast::<i16>();
                    rs.cur_l = ptr::read(s);
                    rs.cur_r = if ch == 2 { ptr::read(s.add(1)) } else { rs.cur_l };
                    pos = (pos + frame_bytes) & RING_MASK;
                    src_off += frame_bytes;
                }
            }
        }
        if need_per_block > 0 {
            commit_ring_block(start_tail, block_epoch, need_per_block);
        }
    }
}

extern "C" fn audio_feeder_thread(_arg: *mut c_void) {
    #[cfg(target_arch = "mips")]
    unsafe {
        // Exclusive to this thread (never touched by RPC or ISR).
        let rs = &mut *FEEDER_STATE.as_ptr();
        loop {
            let (sema, started) =
                AUDIO_CTRL.with::<crate::intrman::IrqCtrl, _>(|st| (st.dma_sema, st.hw_started));
            if sema >= 0 {
                let _ = crate::thsemap::wait_sema(sema);
            } else {
                let _ = crate::thbase::delay_thread(5000);
            }
            let still_started = AUDIO_CTRL.with::<crate::intrman::IrqCtrl, _>(|st| st.hw_started);
            if !started && !still_started {
                continue;
            }
            if !still_started {
                continue;
            }
            let status = libsd::sce_sd_block_trans_status(1, 0);
            let playing_half = ((status >> 24) & 1) as usize;
            fill_dma_half(rs, 1 - playing_half);
        }
    }
}

#[cfg(target_arch = "mips")]
pub unsafe fn start_spu2_hw() -> i32 {
    let (already_started, mut sema, feeder_started, vol) =
        AUDIO_CTRL.with::<crate::intrman::IrqCtrl, _>(|st| {
            (st.hw_started, st.dma_sema, st.feeder_started, st.volume_spu2)
        });
    if already_started {
        return 0;
    }

    if sema < 0 {
        let sp = IopSemaParam {
            attr: SEMA_ATTR_FIFO,
            option: 0,
            initial: 0,
            max: 1,
        };
        sema = crate::thsemap::create_sema(&sp);
        if sema < 0 {
            return -1;
        }
        AUDIO_CTRL.with::<crate::intrman::IrqCtrl, _>(|st| st.dma_sema = sema);
    }

    if !feeder_started {
        let tp = IopThreadParam {
            attr: TH_ATTR_C,
            option: 0,
            entry: audio_feeder_thread,
            stack_size: 2048,
            priority: 0x18,
        };
        let thid = crate::thbase::create_thread(&tp);
        if thid <= 0 {
            return -2;
        }
        if crate::thbase::start_thread(thid, ptr::null_mut()) != 0 {
            let _ = crate::thbase::delete_thread(thid);
            return -2;
        }
        AUDIO_CTRL.with::<crate::intrman::IrqCtrl, _>(|st| st.feeder_started = true);
    }

    let dma_ptr = ptr::addr_of_mut!((*AUDIO_BUFS.as_ptr()).dma_buf).cast::<u8>();
    ptr::write_bytes(dma_ptr, 0, DMA_BUF_BYTES);
    AUDIO_CTRL.with::<crate::intrman::IrqCtrl, _>(reset_ring_state);

    let _ = libsd::sce_sd_init(0);
    for core in 0..2u16 {
        libsd::sce_sd_set_param(libsd::SD_PARAM_MVOLL | core, 0x3FFF);
        libsd::sce_sd_set_param(libsd::SD_PARAM_MVOLR | core, 0x3FFF);
        libsd::sce_sd_set_core_attr(libsd::SD_CORE_MUTE_ENABLE | core, 0);
        libsd::sce_sd_set_core_attr(libsd::SD_CORE_EFFECT_ENABLE | core, 0);
    }
    let bvol = vol.min(0x3FFF) << 1;
    libsd::sce_sd_set_param(libsd::SD_PARAM_AVOLL | 1, 0x3FFF);
    libsd::sce_sd_set_param(libsd::SD_PARAM_AVOLR | 1, 0x3FFF);
    libsd::sce_sd_set_param(libsd::SD_PARAM_BVOLL | 1, bvol);
    libsd::sce_sd_set_param(libsd::SD_PARAM_BVOLR | 1, bvol);
    // Dry voices + AutoDMA1 (MIN dry) + Core0 (SIN dry) to Core 1 final output.
    libsd::sce_sd_set_param(libsd::SD_PARAM_MMIX | 1, 0x0CCC);
    AUDIO_CTRL.with::<crate::intrman::IrqCtrl, _>(|st| st.hw_started = true);
    let _ = libsd::sce_sd_set_trans_callback(1, Some(spu2_trans_irq));
    let _ = libsd::sce_sd_block_trans(
        1,
        libsd::SD_TRANS_WRITE | libsd::SD_TRANS_LOOP,
        dma_ptr,
        DMA_BUF_BYTES as u32,
    );
    0
}

#[cfg(target_arch = "mips")]
pub unsafe fn stop_spu2_hw() {
    let (started, sema) = AUDIO_CTRL.with::<crate::intrman::IrqCtrl, _>(|st| {
        let was = st.hw_started;
        st.hw_started = false;
        reset_ring_state(st);
        (was, st.dma_sema)
    });
    if started {
        let _ = libsd::sce_sd_set_trans_callback(1, None);
        let _ = libsd::sce_sd_block_trans(1, libsd::SD_TRANS_STOP, ptr::null_mut(), 0);
    }
    if sema >= 0 {
        while crate::thsemap::poll_sema(sema) == 0 {}
    }
}
