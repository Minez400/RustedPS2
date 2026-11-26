//! PlayStation 2 GS VRAM texture cache (`PSMT4` / `PSMT8` swizzled / `PSMCT32`)
//! with deterministic handle deduplication, NPOT content bounds, and `CSM1` CLUT handling.

use ps2_formats::{fnv1a_64, Align16, FormatError, PixelStorageMode, Ps2TexHeader};
use ps2_gs::swizzle::log2_pow2;
use ps2_gs::tex_regs::{Tex0Config, TexFunction};
use ps2_gs::vram::VramAllocator;

#[cfg(target_arch = "mips")]
use crate::texture_dma::upload_to_gs_vram;
pub use crate::texture_dma::csm1_permute_clut_256;

/// Opaque handle to a texture uploaded to PS2 GS VRAM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureHandle(pub u16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureError {
    InvalidFormat,
    UnsupportedDimensions,
    CacheFull,
    OutOfVram,
    NotFound,
}

impl From<FormatError> for TextureError {
    fn from(_: FormatError) -> Self {
        Self::InvalidFormat
    }
}

/// Public metadata for a resident GS texture (including unpadded NPOT dimensions).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureInfo {
    pub padded_w: u16,
    pub padded_h: u16,
    pub content_w: u16,
    pub content_h: u16,
    pub tex0: u64,
    pub psm: PixelStorageMode,
    pub tbp: u16,
    pub cbp: u16,
    pub blocks: u16,
    pub pinned: bool,
}

#[derive(Clone, Copy, Debug)]
struct TextureSlot {
    hash: u64,
    info: TextureInfo,
    valid: bool,
}

impl TextureSlot {
    const EMPTY: Self = Self {
        hash: 0,
        info: TextureInfo {
            padded_w: 1,
            padded_h: 1,
            content_w: 1,
            content_h: 1,
            tex0: 0,
            psm: PixelStorageMode::Psmt8,
            tbp: 0,
            cbp: 0,
            blocks: 0,
            pinned: false,
        },
        valid: false,
    };
}

/// Descriptor captured prior to VRAM reset so `.rpak` textures reload into identical handle slots.
#[derive(Clone, Copy, Debug)]
pub struct TextureReloadEntry {
    pub slot_idx: usize,
    pub hash: u64,
    pub pinned: bool,
}

/// Fixed-capacity VRAM texture cache avoiding duplicate uploads and tracking pinned HUD slots.
pub struct TextureCache<const MAX: usize> {
    slots: [TextureSlot; MAX],
    fallback_tex0: u64,
    fallback_size: (u16, u16),
}

impl<const MAX: usize> TextureCache<MAX> {
    pub const fn new() -> Self {
        Self {
            slots: [TextureSlot::EMPTY; MAX],
            fallback_tex0: 0,
            fallback_size: (64, 64),
        }
    }

    pub fn set_fallback(&mut self, tex0: u64, w: u16, h: u16) {
        self.fallback_tex0 = tex0;
        self.fallback_size = (w, h);
    }

    #[inline]
    pub fn find_by_hash(&self, hash: u64) -> Option<TextureHandle> {
        let mut i = 0;
        while i < MAX {
            if self.slots[i].valid && self.slots[i].hash == hash {
                return Some(TextureHandle(i as u16));
            }
            i += 1;
        }
        None
    }

    #[inline]
    pub fn get(&self, handle: TextureHandle) -> Option<&TextureInfo> {
        let idx = handle.0 as usize;
        if idx < MAX && self.slots[idx].valid {
            Some(&self.slots[idx].info)
        } else {
            None
        }
    }

    /// Returns metadata for `handle`, falling back safely to the built-in tile texture if invalid.
    #[inline]
    pub fn resolve_or_fallback(&self, handle: TextureHandle) -> TextureInfo {
        if let Some(info) = self.get(handle) {
            return *info;
        }
        TextureInfo {
            padded_w: self.fallback_size.0,
            padded_h: self.fallback_size.1,
            content_w: self.fallback_size.0,
            content_h: self.fallback_size.1,
            tex0: self.fallback_tex0,
            psm: PixelStorageMode::Psmt8,
            tbp: 0,
            cbp: 0,
            blocks: 0,
            pinned: true,
        }
    }

    /// Evicts non-pinned (scene) texture slots cleanly when switching levels.
    pub fn clear_non_pinned(&mut self) {
        let mut i = 0;
        while i < MAX {
            if self.slots[i].valid && !self.slots[i].info.pinned {
                self.slots[i].valid = false;
            }
            i += 1;
        }
    }

    /// Invalidates all non-system slots when VRAM display buffers grow.
    pub fn clear_all(&mut self) {
        let mut i = 0;
        while i < MAX {
            self.slots[i].valid = false;
            i += 1;
        }
    }

    /// Captures active slots before a VRAM display reset so `.rpak`-backed textures reload in place.
    pub fn snapshot_active(&self, out: &mut [TextureReloadEntry; MAX]) -> usize {
        let mut count = 0usize;
        let mut i = 0usize;
        while i < MAX {
            if self.slots[i].valid {
                out[count] = TextureReloadEntry {
                    slot_idx: i,
                    hash: self.slots[i].hash,
                    pinned: self.slots[i].info.pinned,
                };
                count += 1;
            }
            i += 1;
        }
        count
    }

    /// Parses a cooked `.ps2tex` slice, allocates GS VRAM + CLUT, uploads via DMA PATH3 on PS2,
    /// and caches the resulting handle under `name_hash`.
    pub fn load_ps2tex_bytes(
        &mut self,
        name: &str,
        bytes: &[u8],
        pinned: bool,
        vram: &mut VramAllocator,
        clut_staging: &mut Align16<[u32; 256]>,
    ) -> Result<TextureHandle, TextureError> {
        let hash = fnv1a_64(name);
        if let Some(existing) = self.find_by_hash(hash) {
            return Ok(existing);
        }
        self.load_ps2tex_by_hash(hash, bytes, pinned, vram, clut_staging)
    }

    pub fn load_ps2tex_by_hash(
        &mut self,
        hash: u64,
        bytes: &[u8],
        pinned: bool,
        vram: &mut VramAllocator,
        clut_staging: &mut Align16<[u32; 256]>,
    ) -> Result<TextureHandle, TextureError> {
        if let Some(existing) = self.find_by_hash(hash) {
            return Ok(existing);
        }
        let free_slot = (0..MAX)
            .find(|&idx| !self.slots[idx].valid)
            .ok_or(TextureError::CacheFull)?;
        self.load_ps2tex_into_slot(free_slot, hash, bytes, pinned, vram, clut_staging)
    }

    pub fn load_ps2tex_into_slot(
        &mut self,
        slot_idx: usize,
        hash: u64,
        bytes: &[u8],
        pinned: bool,
        vram: &mut VramAllocator,
        clut_staging: &mut Align16<[u32; 256]>,
    ) -> Result<TextureHandle, TextureError> {
        if slot_idx >= MAX {
            return Err(TextureError::CacheFull);
        }
        let hdr = Ps2TexHeader::from_le_bytes(bytes)?;
        let tw = log2_pow2(hdr.width).ok_or(TextureError::UnsupportedDimensions)?;
        let th = log2_pow2(hdr.height).ok_or(TextureError::UnsupportedDimensions)?;

        let clut_entries: usize = match hdr.psm {
            PixelStorageMode::Psmt8 => 256,
            PixelStorageMode::Psmt4 => 16,
            PixelStorageMode::Psmct32 => 0,
            _ => return Err(TextureError::InvalidFormat),
        };
        let clut_bytes = clut_entries * 4;
        let pixel_count = (hdr.width as usize) * (hdr.height as usize);
        let pixel_bytes = match hdr.psm {
            PixelStorageMode::Psmct32 => pixel_count * 4,
            PixelStorageMode::Psmt8 => pixel_count,
            PixelStorageMode::Psmt4 => pixel_count / 2,
            _ => return Err(TextureError::InvalidFormat),
        };
        let payload_end = Ps2TexHeader::SIZE + clut_bytes + pixel_bytes;
        if bytes.len() < payload_end {
            return Err(TextureError::InvalidFormat);
        }

        let tex_alloc = vram
            .alloc_texture(hdr.width, hdr.height, hdr.psm)
            .ok_or(TextureError::OutOfVram)?;
        let clut_alloc = if clut_entries > 0 {
            Some(
                vram.alloc_clut(clut_entries as u16, PixelStorageMode::Psmct32)
                    .ok_or(TextureError::OutOfVram)?,
            )
        } else {
            None
        };

        let cbp = clut_alloc.map(|c| c.tbp).unwrap_or(0);
        let total_blocks = tex_alloc.blocks + clut_alloc.map(|c| c.blocks).unwrap_or(0);
        let (content_w, content_h) = hdr.content_dimensions();

        if clut_entries > 0 {
            let mut linear = [0u32; 256];
            let clut_raw = &bytes[Ps2TexHeader::SIZE..Ps2TexHeader::SIZE + clut_bytes];
            let mut i = 0;
            while i < clut_entries {
                let b = i * 4;
                linear[i] = u32::from_le_bytes([
                    clut_raw[b],
                    clut_raw[b + 1],
                    clut_raw[b + 2],
                    clut_raw[b + 3],
                ]);
                i += 1;
            }
            if clut_entries == 256 {
                csm1_permute_clut_256(&linear, clut_staging.get_mut());
            } else {
                clut_staging.get_mut()[..16].copy_from_slice(&linear[..16]);
            }
        }

        #[cfg(target_arch = "mips")]
        upload_to_gs_vram(
            &hdr,
            tex_alloc.tbp,
            tex_alloc.tbw,
            clut_entries,
            cbp,
            clut_staging,
            &bytes[Ps2TexHeader::SIZE + clut_bytes..payload_end],
        );
        let _ = clut_staging;

        let tex0 = Tex0Config {
            tbp0: tex_alloc.tbp,
            tbw: tex_alloc.tbw,
            psm: hdr.psm,
            tw,
            th,
            use_alpha: true,
            tfx: TexFunction::Modulate,
            cbp,
            cpsm: PixelStorageMode::Psmct32,
            csm2: false,
            csa: 0,
            cld: if clut_entries > 0 { 1 } else { 0 },
        }
        .encode();

        self.slots[slot_idx] = TextureSlot {
            hash,
            info: TextureInfo {
                padded_w: hdr.width,
                padded_h: hdr.height,
                content_w,
                content_h,
                tex0,
                psm: hdr.psm,
                tbp: tex_alloc.tbp,
                cbp,
                blocks: total_blocks,
                pinned,
            },
            valid: true,
        };

        Ok(TextureHandle(slot_idx as u16))
    }
}

impl<const MAX: usize> Default for TextureCache<MAX> {
    fn default() -> Self {
        Self::new()
    }
}
