//! Pure-Rust `#![no_std]` PlayStation 2 SBV patch (`sbv_patch_enable_lmb`) enabling
//! `LoadModuleBuffer` (`LF_F_MOD_BUF_LOAD = 6`) on stock PS2 BIOS `rom0:LOADFILE`.
//!
//! Machine code, IOP `smod`/`slib` structures, and patch offsets match `ps2dev/ps2sdk v2.0.0`
//! (`ee/sbv/src/{patch_enable_lmb.c, smod.c, slib.c, common.c}`).

/// Exact 32-word MIPS-I IOP handler injected by `sbv_patch_enable_lmb` for `LOADFILE` RPC #6.
pub const LMB_PATCH_TEMPLATE: [u32; 32] = [
    0x27BD_FFD8, // addiu $sp, -40
    0xAFB0_0018, // sw    $s0, 0x18($sp)
    0xAFBF_0020, // sw    $ra, 0x20($sp)
    0x0080_8021, // move  $s0, $a0
    0x8C84_0000, // lw    $a0, 0($a0)
    0x0C00_0000, // jal   [LoadModuleBuffer]
    0xAFB1_001C, //  sw   $s1, 0x1c($sp)
    0x3C11_0000, // lui   $s1, [HI16(result)]
    0x0440_0008, // bltz  $v0, 1f
    0x3631_0000, //  ori  $s1, [LO16(result)]
    0x0040_2021, // move  $a0, $v0
    0x2625_0008, // addiu $a1, $s1, 8
    0x8E06_0004, // lw    $a2, 4($s0)
    0x2607_0104, // addiu $a3, $s0, 0x104
    0x2628_0004, // addiu $t0, $s1, 4
    0x0C00_0000, // jal   [StartModule]
    0xAFA8_0010, //  sw   $t0, 0x10($sp)
    0xAE22_0000, // 1: sw $v0, 0($s1)
    0x0220_1021, // move  $v0, $s1
    0x8FBF_0020, // lw    $ra, 0x20($sp)
    0x8FB1_001C, // lw    $s1, 0x1c($sp)
    0x8FB0_0018, // lw    $s0, 0x18($sp)
    0x03E0_0008, // jr    $ra
    0x27BD_0028, //  addiu $sp, 40
    0x0000_0000,
    0x0000_0000,
    0x7962_424C, // "LBby"
    0x0000_4545, // "EE\0\0"
    0x0000_0000,
    0x0000_0000,
    0x0000_0000,
    0x0000_0000,
];

/// IOP `smod_mod_info_t` layout (`48` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SmodModInfo {
    pub next: u32,
    pub name: u32,
    pub version: u16,
    pub newflags: u16,
    pub id: u16,
    pub unused: u16,
    pub entry: u32,
    pub gp: u32,
    pub text_start: u32,
    pub text_size: u32,
    pub data_size: u32,
    pub bss_size: u32,
    pub unused1: u32,
    pub unused2: u32,
}

impl SmodModInfo {
    pub const SIZE: usize = 48;

    pub fn from_le_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < Self::SIZE {
            return None;
        }
        let u32_at = |o: usize| u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        let u16_at = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]);
        Some(Self {
            next: u32_at(0),
            name: u32_at(4),
            version: u16_at(8),
            newflags: u16_at(10),
            id: u16_at(12),
            unused: u16_at(14),
            entry: u32_at(16),
            gp: u32_at(20),
            text_start: u32_at(24),
            text_size: u32_at(28),
            data_size: u32_at(32),
            bss_size: u32_at(36),
            unused1: u32_at(40),
            unused2: u32_at(44),
        })
    }
}

#[inline]
pub const fn encode_mips_jal(iop_addr: u32) -> u32 {
    0x0C00_0000 | (0x03FF_FFFF & (iop_addr >> 2))
}

#[inline]
pub const fn encode_lui_s1(iop_addr: u32) -> u32 {
    0x3C11_0000 | ((iop_addr >> 16) & 0xFFFF)
}

#[inline]
pub const fn encode_ori_s1(iop_addr: u32) -> u32 {
    0x3631_0000 | (iop_addr & 0xFFFF)
}

/// Decodes a `lui $v0, HI; addiu $v0, $v0, LO` pair into a 32-bit IOP address.
#[inline]
pub const fn decode_lui_addiu_v0(w0: u32, w1: u32) -> Option<u32> {
    if (w0 & 0xFFFF_0000) != 0x3C02_0000 || (w1 & 0xFFFF_0000) != 0x2442_0000 {
        return None;
    }
    let hi = (w0 & 0xFFFF) << 16;
    let lo = ((w1 & 0xFFFF) as i16) as i32 as u32;
    Some(hi.wrapping_add(lo))
}

/// Builds the relocated 32-word `lmb_patch` machine code block for `patch_addr` in IOP RAM.
pub const fn build_lmb_patch(
    patch_addr: u32,
    load_module_buffer_fn: u32,
    start_module_fn: u32,
) -> [u32; 32] {
    let mut code = LMB_PATCH_TEMPLATE;
    let result_addr = patch_addr.wrapping_add(96);
    code[5] = encode_mips_jal(load_module_buffer_fn);
    code[7] = encode_lui_s1(result_addr);
    code[9] = encode_ori_s1(result_addr);
    code[15] = encode_mips_jal(start_module_fn);
    code
}

/// Inspects the `rom0:LOADFILE` RPC dispatch prologue (10 words at `text_start + 0x4C4`).
/// Returns `Some(jump_table_slot6)` if unpatched BIOS needs LMB patch,
/// or `None` if already patched or newer BIOS without the 6-entry cap.
pub fn inspect_loadfile_dispatch(words: &[u32; 10]) -> Option<u32> {
    if words[0] == 0x27BD_FFE8 && words[1] == 0x2C82_0007 {
        return None;
    }
    if words[0] == 0x27BD_FFE8
        && words[1] == 0x2C82_0006
        && words[2] == 0x1440_0003
        && words[3] == 0xAFBF_0010
        && words[5] == 0x0000_1021
        && words[6] == 0x0004_1080
    {
        let hi = (words[7] & 0xFFFF) << 16;
        let lo = ((words[9] & 0xFFFF) as i16) as i32 as u32;
        return Some(hi.wrapping_add(lo).wrapping_add(0x18));
    }
    None
}

#[cfg(target_arch = "mips")]
pub mod hw {
    use core::ptr::write_volatile;

    use ps2_hal::mmio::{to_dma_phys_addr, to_uncached_addr};
    use ps2_hal::syscall::{ee_sync, flush_cache, spin_nops, CacheOp};

    use crate::iop::hw::alloc_iop_heap;
    use crate::sif::SifDmaTransfer;
    use crate::sif_rpc::hw::{iop_reboot_count, sif_get_other_data, CacheLine, SyncCell};
    use crate::sif_rpc::SifError;

    use super::*;

    #[repr(C, align(64))]
    struct AlignedPatch([u32; 32]);

    #[repr(C, align(64))]
    struct AlignedSmBuf([u8; 64]);

    static LMB_PATCH_BUF: SyncCell<AlignedPatch> = SyncCell::new(AlignedPatch([0; 32]));
    static SMEM_WRITE_BUF: SyncCell<AlignedSmBuf> = SyncCell::new(AlignedSmBuf([0; 64]));
    static SBV_LMB_EPOCH: SyncCell<CacheLine<u32>> = SyncCell::new(CacheLine(u32::MAX));

    fn dma_to_iop_sync(src_ee: *const u8, dst_iop: u32, size: u32) -> Result<(), SifError> {
        flush_cache(CacheOp::WritebackDcache);
        ee_sync();
        let dmat = SifDmaTransfer {
            src_ee_phys: to_dma_phys_addr(src_ee as usize),
            dst_iop_addr: dst_iop,
            size_bytes: size,
            attr: 0,
        };
        let qid = unsafe { ps2_hal::syscall::sif_set_dma((&raw const dmat).cast(), 1) };
        if qid == 0 {
            return Err(SifError::DmaFailed);
        }
        while ps2_hal::syscall::sif_dma_stat(qid) >= 0 {
            spin_nops();
        }
        Ok(())
    }

    fn smem_write_word(iop_addr: u32, value: u32) -> Result<(), SifError> {
        let rounded = iop_addr & !0x3F;
        let offset = (iop_addr & 0x3F) as usize;
        let mut tmp = [0u8; 64];
        sif_get_other_data(rounded, &mut tmp)?;
        tmp[offset..offset + 4].copy_from_slice(&value.to_le_bytes());

        let buf_uc = to_uncached_addr(SMEM_WRITE_BUF.get() as usize) as *mut u8;
        for (i, &byte) in tmp.iter().enumerate() {
            unsafe { write_volatile(buf_uc.add(i), byte) };
        }
        dma_to_iop_sync(SMEM_WRITE_BUF.get().cast(), rounded, 64)
    }

    fn read_mod_info(iop_addr: u32) -> Result<SmodModInfo, SifError> {
        let mut raw = [0u8; SmodModInfo::SIZE];
        sif_get_other_data(iop_addr, &mut raw)?;
        SmodModInfo::from_le_bytes(&raw).ok_or(SifError::IopNotReady)
    }

    fn find_mod_by_name(target: &[u8]) -> Result<SmodModInfo, SifError> {
        let mut cur = read_mod_info(0x800)?;
        let mut name_buf = [0u8; 64];
        for _ in 0..256 {
            if cur.name != 0 && sif_get_other_data(cur.name, &mut name_buf).is_ok() {
                if name_buf.len() >= target.len() && &name_buf[..target.len()] == target {
                    return Ok(cur);
                }
            }
            if cur.next == 0 {
                break;
            }
            cur = read_mod_info(cur.next)?;
        }
        Err(SifError::IopNotReady)
    }

    fn find_exp_lib_tail() -> Result<u32, SifError> {
        let head = read_mod_info(0x800)?;
        if head.next == 0 {
            return Err(SifError::IopNotReady);
        }
        let loadcore = read_mod_info(head.next)?;
        let core_end = loadcore.text_start.wrapping_add(loadcore.text_size);
        let mut scan = [0u8; 512];
        sif_get_other_data(core_end.wrapping_sub(512), &mut scan)?;

        let mut get_internal_fn = 0u32;
        let mut i = 0usize;
        while i + 36 <= scan.len() {
            let prev = u32::from_le_bytes([scan[i], scan[i + 1], scan[i + 2], scan[i + 3]]);
            if prev == 0x830 && &scan[i + 12..i + 20] == b"loadcore" {
                get_internal_fn =
                    u32::from_le_bytes([scan[i + 32], scan[i + 33], scan[i + 34], scan[i + 35]]);
                break;
            }
            i += 4;
        }
        if get_internal_fn == 0 {
            return Err(SifError::IopNotReady);
        }

        let mut insns = [0u8; 8];
        sif_get_other_data(get_internal_fn, &mut insns)?;
        let w0 = u32::from_le_bytes([insns[0], insns[1], insns[2], insns[3]]);
        let w1 = u32::from_le_bytes([insns[4], insns[5], insns[6], insns[7]]);
        let list_addr = decode_lui_addiu_v0(w0, w1).ok_or(SifError::IopNotReady)?;

        let mut list_raw = [0u8; 8];
        sif_get_other_data(list_addr, &mut list_raw)?;
        let tail = u32::from_le_bytes([list_raw[0], list_raw[1], list_raw[2], list_raw[3]]);
        if tail == 0 {
            Err(SifError::IopNotReady)
        } else {
            Ok(tail)
        }
    }

    fn find_modload_exports() -> Result<(u32, u32), SifError> {
        let mut cur = find_exp_lib_tail()?;
        let mut lib_buf = [0u8; 160];
        for _ in 0..256 {
            sif_get_other_data(cur, &mut lib_buf)?;
            if &lib_buf[12..19] == b"modload" {
                let mut count = 0usize;
                while 20 + (count + 1) * 4 <= lib_buf.len() {
                    let o = 20 + count * 4;
                    let ptr = u32::from_le_bytes([
                        lib_buf[o],
                        lib_buf[o + 1],
                        lib_buf[o + 2],
                        lib_buf[o + 3],
                    ]);
                    if ptr == 0 {
                        break;
                    }
                    count += 1;
                }
                if count < 16 {
                    return Err(SifError::IopNotReady);
                }
                let start_mod = u32::from_le_bytes([
                    lib_buf[52],
                    lib_buf[53],
                    lib_buf[54],
                    lib_buf[55],
                ]);
                let load_buf = u32::from_le_bytes([
                    lib_buf[60],
                    lib_buf[61],
                    lib_buf[62],
                    lib_buf[63],
                ]);
                return Ok((start_mod, load_buf));
            }
            cur = u32::from_le_bytes([lib_buf[0], lib_buf[1], lib_buf[2], lib_buf[3]]);
            if cur == 0 {
                break;
            }
        }
        Err(SifError::IopNotReady)
    }

    /// Patches `rom0:LOADFILE` on IOP once per IOP boot epoch so `LF_F_MOD_BUF_LOAD (6)` works
    /// on all stock PlayStation 2 BIOS ROMs and PCSX2.
    pub fn patch_enable_lmb() -> Result<(), SifError> {
        let epoch = iop_reboot_count();
        let ep_uc = to_uncached_addr(SBV_LMB_EPOCH.get() as usize) as *mut u32;
        if unsafe { core::ptr::read_volatile(ep_uc) } == epoch {
            return Ok(());
        }

        let (p_start_module, p_load_module_buffer) = find_modload_exports()?;
        let loadfile_info = find_mod_by_name(b"LoadModuleByEE")?;
        if loadfile_info.text_size < 0x4C4 + 128 {
            return Err(SifError::IopNotReady);
        }

        let lf_rpc_dispatch = loadfile_info.text_start.wrapping_add(0x4C4);
        let mut raw_disp = [0u8; 40];
        sif_get_other_data(lf_rpc_dispatch, &mut raw_disp)?;
        let mut words = [0u32; 10];
        for (idx, w) in words.iter_mut().enumerate() {
            let o = idx * 4;
            *w = u32::from_le_bytes([raw_disp[o], raw_disp[o + 1], raw_disp[o + 2], raw_disp[o + 3]]);
        }

        if let Some(lf_jump_table_end) = inspect_loadfile_dispatch(&words) {
            let patch_addr = alloc_iop_heap(128)?;
            if patch_addr == 0 {
                return Err(SifError::IopNotReady);
            }
            let code = build_lmb_patch(patch_addr, p_load_module_buffer, p_start_module);
            let patch_uc = to_uncached_addr(LMB_PATCH_BUF.get() as usize) as *mut u32;
            for (i, &word) in code.iter().enumerate() {
                unsafe { write_volatile(patch_uc.add(i), word) };
            }
            dma_to_iop_sync(LMB_PATCH_BUF.get().cast(), patch_addr, 128)?;

            smem_write_word(lf_jump_table_end, patch_addr)?;
            smem_write_word(lf_rpc_dispatch.wrapping_add(4), 0x2C82_0007)?;
        }

        unsafe { write_volatile(ep_uc, epoch) };
        Ok(())
    }
}
