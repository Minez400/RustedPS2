//! PlayStation 2 EE Image Processing Unit (IPU) hardware register encoders & MPEG stream header parser.
//! Register addresses and command bitfields verified directly from `ps2dev/ps2sdk`:
//! `common/include/ee_regs.h` and `ee/mpeg/src/libmpeg_core.c`.

pub const IPU_CMD: usize = 0x1000_2000;
pub const IPU_CTRL: usize = 0x1000_2010;
pub const IPU_BP: usize = 0x1000_2020;
pub const IPU_TOP: usize = 0x1000_2030;
pub const IPU_OUT_FIFO: usize = 0x1000_7000;
pub const IPU_IN_FIFO: usize = 0x1000_7010;

pub const IPU_CTRL_ECD: u32 = 1 << 14;
pub const IPU_CTRL_MP1: u32 = 1 << 23;
pub const IPU_CTRL_RST: u32 = 1 << 30;
pub const IPU_CTRL_BUSY: u32 = 1 << 31;

pub const IPU_CMD_BCLR: u32 = 0x0000_0000;
pub const IPU_CMD_IDEC: u32 = 0x1000_0000;
pub const IPU_CMD_BDEC: u32 = 0x2000_0000;
pub const IPU_CMD_VDEC: u32 = 0x3000_0000;
pub const IPU_CMD_FDEC: u32 = 0x4000_0000;
pub const IPU_CMD_SETIQ: u32 = 0x5000_0000;
pub const IPU_CMD_SETVQ: u32 = 0x6000_0000;
pub const IPU_CMD_CSC: u32 = 0x7000_0000;
pub const IPU_CMD_PACK: u32 = 0x8000_0000;
pub const IPU_CMD_SETTH: u32 = 0x9000_0000;

#[inline]
pub const fn encode_bclr(bit_pos: u32) -> u32 {
    IPU_CMD_BCLR | (bit_pos & 0x7F)
}

#[inline]
pub const fn encode_bdec(mbi: u32, dcr: u32, dt: u32, qsc: u32) -> u32 {
    IPU_CMD_BDEC
        | ((mbi & 1) << 27)
        | ((dcr & 1) << 26)
        | ((dt & 1) << 25)
        | ((qsc & 0x1F) << 16)
}

#[inline]
pub const fn encode_fdec(advance_bits: u32) -> u32 {
    IPU_CMD_FDEC | (advance_bits & 0x3F)
}

#[inline]
pub const fn encode_setiq(iqm: u32) -> u32 {
    IPU_CMD_SETIQ | ((iqm & 1) << 27)
}

/// Encodes an IPU YCbCr->RGB color-space conversion command (`mbc` = 16x16 macroblocks <= 2047).
#[inline]
pub const fn encode_csc(mbc: u32, output_rgb16: bool, dither: bool) -> u32 {
    IPU_CMD_CSC
        | ((output_rgb16 as u32) << 27)
        | ((dither as u32) << 26)
        | (mbc & 0x7FF)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IpuBpStatus {
    pub bp_bits: u8,
    pub ifc_qwords: u8,
    pub fp_qwords: u8,
}

impl IpuBpStatus {
    #[inline]
    pub const fn from_raw(bp_reg: u32) -> Self {
        Self {
            bp_bits: (bp_reg & 0x7F) as u8,
            ifc_qwords: ((bp_reg >> 8) & 0x0F) as u8,
            fp_qwords: ((bp_reg >> 16) & 0x03) as u8,
        }
    }

    #[inline]
    pub const fn total_qw_to_rewind(self) -> u32 {
        self.ifc_qwords as u32 + self.fp_qwords as u32
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MpegSeqHeader {
    pub width: u16,
    pub height: u16,
    pub aspect_code: u8,
    pub fps_code: u8,
}

impl MpegSeqHeader {
    pub const fn fps_f32(self) -> f32 {
        match self.fps_code {
            1 => 23.976,
            2 => 24.0,
            3 => 25.0,
            4 => 29.97,
            5 => 30.0,
            6 => 50.0,
            7 => 59.94,
            8 => 60.0,
            _ => 30.0,
        }
    }
}

/// Scans `data` for the ISO/IEC 11172/13818 Sequence Header start code (`00 00 01 B3`)
/// and extracts 12-bit `(width, height)`, `aspect_code`, and `fps_code`.
pub fn parse_mpeg_sequence_header(data: &[u8]) -> Option<MpegSeqHeader> {
    if data.len() < 8 {
        return None;
    }
    for i in 0..=(data.len() - 8) {
        if data[i] == 0x00 && data[i + 1] == 0x00 && data[i + 2] == 0x01 && data[i + 3] == 0xB3 {
            let b4 = u16::from(data[i + 4]);
            let b5 = u16::from(data[i + 5]);
            let b6 = u16::from(data[i + 6]);
            let b7 = data[i + 7];
            let width = (b4 << 4) | (b5 >> 4);
            let height = ((b5 & 0x0F) << 8) | b6;
            if width > 0 && height > 0 {
                return Some(MpegSeqHeader {
                    width,
                    height,
                    aspect_code: b7 >> 4,
                    fps_code: b7 & 0x0F,
                });
            }
        }
    }
    None
}

#[cfg(target_arch = "mips")]
pub mod hw {
    use ps2_formats::Qword;
    use ps2_hal::critical::CriticalCell;
    use ps2_hal::dmac::hw::{
        send_to_ipu, start_recv_from_ipu_phys, start_send_to_ipu_phys, wait_channel,
    };
    use ps2_hal::dmac::{D3_FROM_IPU_BASE, D4_TO_IPU_BASE};
    use ps2_hal::mmio::{read_u32, to_dma_phys_addr, to_uncached_addr, write_u32};
    use ps2_hal::syscall::{flush_cache, spin_nops, CacheOp};

    use super::*;

    pub fn ipu_wait_idle() {
        while unsafe { (read_u32(IPU_CTRL) & IPU_CTRL_BUSY) != 0 } {
            spin_nops();
        }
    }

    pub fn ipu_reset(mpeg1: bool) {
        unsafe {
            write_u32(IPU_CTRL, IPU_CTRL_RST);
            ipu_wait_idle();
            write_u32(IPU_CMD, encode_bclr(0));
            ipu_wait_idle();
            if mpeg1 {
                let c = read_u32(IPU_CTRL) | IPU_CTRL_MP1;
                write_u32(IPU_CTRL, c);
            }
        }
    }

    /// Returns the number of quadwords currently queued inside the 8-QW IPU input FIFO (`IPU_BP.IFC`).
    #[inline]
    pub fn ipu_in_fifo_qwc() -> u32 {
        (unsafe { read_u32(IPU_BP) } >> 8) & 0x0F
    }

    /// Feeds up to the free space in the 8-QW `IPU_IN_FIFO` without deadlocking `D4_TO_IPU`.
    /// Returns the number of quadwords actually submitted.
    pub fn ipu_try_feed_bitstream(qwords: &[Qword]) -> usize {
        if qwords.is_empty() {
            return 0;
        }
        let queued = ipu_in_fifo_qwc() as usize;
        let free = 8usize.saturating_sub(queued);
        if free == 0 {
            return 0;
        }
        let take = qwords.len().min(free);
        send_to_ipu(&qwords[..take]);
        take
    }

    pub fn ipu_feed_bitstream(qwords: &[Qword]) {
        let mut off = 0usize;
        while off < qwords.len() {
            let take = (qwords.len() - off).min(8);
            send_to_ipu(&qwords[off..off + take]);
            off += take;
        }
    }

    /// Runs hardware `IPU CSC` converting IPU macroblocks (`src_qwords`) to `dst_rgba_qwords`.
    /// Arms `D3_FROM_IPU` and `D4_TO_IPU` concurrently before issuing `IPU_CMD_CSC` so the
    /// 8-QW FIFOs stream in lockstep without deadlocking.
    pub fn ipu_csc_macroblocks(
        src_qwords: &[Qword],
        dst_rgba_qwords: &mut [Qword],
        mb_count: u32,
        output_rgb16: bool,
    ) {
        #[repr(C, align(64))]
        struct AlignedIpuBounce([Qword; 256]);
        static IPU_CSC_BOUNCE: CriticalCell<AlignedIpuBounce> =
            CriticalCell::new(AlignedIpuBounce([Qword::ZERO; 256]));

        if dst_rgba_qwords.is_empty() || src_qwords.is_empty() || mb_count == 0 {
            return;
        }
        // Each macroblock is 24 QWs input (YCbCr 4:2:0) and 64 QWs (RGB32) or 32 QWs (RGB16) output.
        let out_qws_per_mb = if output_rgb16 { 32usize } else { 64usize };
        let in_qws_per_mb = 24usize;
        // Clamp macroblock count to what both input and output slices can actually hold so
        // `encode_csc` never commands more macroblocks than DMA transfers (prevents deadlock).
        let total_mbs = (mb_count as usize)
            .min(src_qwords.len() / in_qws_per_mb)
            .min(dst_rgba_qwords.len() / out_qws_per_mb);
        if total_mbs == 0 {
            return;
        }

        let dst_addr = dst_rgba_qwords.as_mut_ptr() as usize;
        let dst_cacheline_safe = (dst_addr & 0x3F) == 0 && (dst_rgba_qwords.len() & 3) == 0;

        flush_cache(CacheOp::WritebackDcache);
        if dst_cacheline_safe {
            // Batch to <= 512 macroblocks per CSC call so both D3_FROM_IPU (<= 32768 QWs) and
            // D4_TO_IPU (<= 12288 QWs) stay below the 65535 QW single-transfer limit.
            let max_mbs_per_batch = 512usize;
            let mut done_mbs = 0usize;
            while done_mbs < total_mbs {
                let batch_mbs = (total_mbs - done_mbs).min(max_mbs_per_batch);
                let src_start = done_mbs * in_qws_per_mb;
                let in_qws = (batch_mbs * in_qws_per_mb) as u16;
                let dst_start = done_mbs * out_qws_per_mb;
                let out_qws = (batch_mbs * out_qws_per_mb) as u16;
                let dst_phys = to_dma_phys_addr(dst_rgba_qwords[dst_start..].as_mut_ptr() as usize);
                let src_phys = to_dma_phys_addr(src_qwords[src_start..].as_ptr() as usize);
                // Safety: Both slices stay alive until `wait_channel` returns, `dst` is 64B-aligned/padded,
                // and D-Cache was flushed above.
                unsafe {
                    start_recv_from_ipu_phys(dst_phys, out_qws);
                    start_send_to_ipu_phys(src_phys, in_qws);
                    write_u32(IPU_CMD, encode_csc(batch_mbs as u32, output_rgb16, false));
                }
                wait_channel(D4_TO_IPU_BASE);
                wait_channel(D3_FROM_IPU_BASE);
                ipu_wait_idle();
                done_mbs += batch_mbs;
            }
            flush_cache(CacheOp::WritebackDcache);
        } else {
            // Bounce through a 64-byte-aligned static buffer so post-DMA cache line writeback
            // can never clobber stack/heap neighbors sharing a boundary 64B cache line.
            let max_mbs_per_batch = (256 / out_qws_per_mb).max(1);
            IPU_CSC_BOUNCE.with(|bounce| {
                let bounce_ptr = bounce.0.as_mut_ptr();
                let bounce_phys = to_dma_phys_addr(bounce_ptr as usize);
                let bounce_uc = to_uncached_addr(bounce_ptr as usize) as *const Qword;
                let mut done_mbs = 0usize;
                while done_mbs < total_mbs {
                    let batch_mbs = (total_mbs - done_mbs).min(max_mbs_per_batch);
                    let src_start = done_mbs * in_qws_per_mb;
                    let in_qws = (batch_mbs * in_qws_per_mb) as u16;
                    let out_qws = batch_mbs * out_qws_per_mb;
                    let dst_start = done_mbs * out_qws_per_mb;
                    let src_phys = to_dma_phys_addr(src_qwords[src_start..].as_ptr() as usize);
                    unsafe {
                        start_recv_from_ipu_phys(bounce_phys, out_qws as u16);
                        start_send_to_ipu_phys(src_phys, in_qws);
                        write_u32(IPU_CMD, encode_csc(batch_mbs as u32, output_rgb16, false));
                    }
                    wait_channel(D4_TO_IPU_BASE);
                    wait_channel(D3_FROM_IPU_BASE);
                    ipu_wait_idle();
                    for i in 0..out_qws {
                        dst_rgba_qwords[dst_start + i] =
                            unsafe { core::ptr::read_volatile(bounce_uc.add(i)) };
                    }
                    done_mbs += batch_mbs;
                }
            });
        }
    }
}
