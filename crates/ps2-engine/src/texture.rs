//! PlayStation 2 GS VRAM texture cache (`PSMT4` / `PSMT8` swizzled / `PSMCT32`)
//! with generational handles, deterministic deduplication, NPOT content bounds, and `CSM1` CLUT handling.

use ps2_formats::{fnv1a_64, Align16, FormatError, PixelStorageMode, Ps2TexHeader};
use ps2_gs::swizzle::log2_pow2;
use ps2_gs::tex_regs::{Tex0Config, TexFunction};
use ps2_gs::vram::VramAllocator;

#[cfg(target_arch = "mips")]
use crate::texture_dma::{upload_region_to_gs_vram, upload_to_gs_vram};
pub use crate::texture_dma::csm1_permute_clut_256;

#[inline]
const fn next_gen(g: u16) -> u16 {
    let n = g.wrapping_add(1);
    if n == 0 { 1 } else { n }
}

/// Generational handle to a texture uploaded to PS2 GS VRAM (rejects stale/evicted slots).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TextureHandle {
    index: u16,
    generation: u16,
}

impl TextureHandle {
    /// Sentinel handle guaranteed never to match any uploaded texture slot.
    pub const INVALID: Self = Self {
        index: u16::MAX,
        generation: 0,
    };

    #[inline]
    pub const fn from_raw_parts(index: u16, generation: u16) -> Self {
        Self { index, generation }
    }

    #[inline]
    pub const fn index(self) -> usize {
        self.index as usize
    }

    #[inline]
    pub const fn generation(self) -> u16 {
        self.generation
    }

    #[inline]
    pub const fn is_valid(self) -> bool {
        self.index != u16::MAX && self.generation != 0
    }
}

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
    generation: u16,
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
        generation: 1,
        valid: false,
    };
}

/// Descriptor captured prior to VRAM reset so `.rpak` textures reload into identical handle slots.
#[derive(Clone, Copy, Debug)]
pub struct TextureReloadEntry {
    pub slot_idx: usize,
    pub generation: u16,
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

    /// Safe in-place initialization directly into a `MaybeUninit<Self>` slot (off EE stack).
    pub fn init_in_place_slot(dst: &mut core::mem::MaybeUninit<Self>) -> &mut Self {
        // Safety: `init_in_place` writes every field of `TextureCache<MAX>`.
        unsafe {
            Self::init_in_place(dst.as_mut_ptr());
            dst.assume_init_mut()
        }
    }

    /// Initializes `TextureCache<MAX>` directly in-place at `dst`.
    ///
    /// # Safety
    /// `dst` must be valid, properly aligned, and writable for `size_of::<Self>()` bytes.
    pub unsafe fn init_in_place(dst: *mut Self) {
        let mut i = 0;
        while i < MAX {
            unsafe { core::ptr::addr_of_mut!((*dst).slots[i]).write(TextureSlot::EMPTY) };
            i += 1;
        }
        unsafe {
            core::ptr::addr_of_mut!((*dst).fallback_tex0).write(0);
            core::ptr::addr_of_mut!((*dst).fallback_size).write((64, 64));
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
                return Some(TextureHandle::from_raw_parts(i as u16, self.slots[i].generation));
            }
            i += 1;
        }
        None
    }

    #[inline]
    pub fn get(&self, handle: TextureHandle) -> Option<&TextureInfo> {
        let idx = handle.index();
        if idx < MAX && self.slots[idx].valid && self.slots[idx].generation == handle.generation() {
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

    /// Releases a single cache slot and bumps its generation so stale handles are rejected.
    /// Note: linear VRAM blocks are reclaimed via `Ps2App::compact_vram()` or `reset_scene_vram()`.
    pub fn unload(&mut self, handle: TextureHandle) -> bool {
        let idx = handle.index();
        if idx < MAX && self.slots[idx].valid && self.slots[idx].generation == handle.generation() {
            self.slots[idx].valid = false;
            self.slots[idx].generation = next_gen(self.slots[idx].generation);
            true
        } else {
            false
        }
    }

    /// Evicts non-pinned (scene) texture slots cleanly when switching levels (bumping generations).
    pub fn clear_non_pinned(&mut self) {
        let mut i = 0;
        while i < MAX {
            if self.slots[i].valid && !self.slots[i].info.pinned {
                self.slots[i].valid = false;
                self.slots[i].generation = next_gen(self.slots[i].generation);
            }
            i += 1;
        }
    }

    /// Invalidates all non-system slots when VRAM display buffers grow (bumping generations).
    pub fn clear_all(&mut self) {
        let mut i = 0;
        while i < MAX {
            if self.slots[i].valid {
                self.slots[i].valid = false;
                self.slots[i].generation = next_gen(self.slots[i].generation);
            }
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
                    generation: self.slots[i].generation,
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
        self.load_ps2tex_by_hash_staged(hash, bytes, pinned, vram, clut_staging, None)
    }

    pub fn load_ps2tex_by_hash_staged(
        &mut self,
        hash: u64,
        bytes: &[u8],
        pinned: bool,
        vram: &mut VramAllocator,
        clut_staging: &mut Align16<[u32; 256]>,
        pixel_bounce: Option<&mut [u8]>,
    ) -> Result<TextureHandle, TextureError> {
        if let Some(existing) = self.find_by_hash(hash) {
            return Ok(existing);
        }
        let free_slot = (0..MAX)
            .find(|&idx| !self.slots[idx].valid)
            .ok_or(TextureError::CacheFull)?;
        self.load_ps2tex_into_slot_ex(
            free_slot,
            None,
            hash,
            bytes,
            pinned,
            vram,
            clut_staging,
            pixel_bounce,
        )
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
        self.load_ps2tex_into_slot_ex(slot_idx, None, hash, bytes, pinned, vram, clut_staging, None)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn load_ps2tex_into_slot_ex(
        &mut self,
        slot_idx: usize,
        preserve_gen: Option<u16>,
        hash: u64,
        bytes: &[u8],
        pinned: bool,
        vram: &mut VramAllocator,
        clut_staging: &mut Align16<[u32; 256]>,
        pixel_bounce: Option<&mut [u8]>,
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
            PixelStorageMode::Psmt4 => pixel_count.div_ceil(2),
            _ => return Err(TextureError::InvalidFormat),
        };
        let payload_end = Ps2TexHeader::SIZE + clut_bytes + pixel_bytes;
        if bytes.len() < payload_end {
            return Err(TextureError::InvalidFormat);
        }

        // Snapshot cursor so a failed CLUT allocation never leaks `tex_alloc` blocks.
        let saved_cursor = vram.cursor_blocks();
        let tex_alloc = vram
            .alloc_texture(hdr.width, hdr.height, hdr.psm)
            .ok_or(TextureError::OutOfVram)?;
        let clut_alloc = if clut_entries > 0 {
            match vram.alloc_clut(clut_entries as u16, PixelStorageMode::Psmct32) {
                Some(c) => Some(c),
                None => {
                    vram.restore_cursor(saved_cursor);
                    return Err(TextureError::OutOfVram);
                }
            }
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
        {
            if let Some(bounce) = pixel_bounce {
                upload_to_gs_vram(
                    &hdr,
                    tex_alloc.tbp,
                    tex_alloc.tbw,
                    clut_entries,
                    cbp,
                    clut_staging,
                    bounce,
                    &bytes[Ps2TexHeader::SIZE + clut_bytes..payload_end],
                );
            } else {
                let mut stack_bounce = Align16::new([0u8; 1024]);
                upload_to_gs_vram(
                    &hdr,
                    tex_alloc.tbp,
                    tex_alloc.tbw,
                    clut_entries,
                    cbp,
                    clut_staging,
                    stack_bounce.get_mut(),
                    &bytes[Ps2TexHeader::SIZE + clut_bytes..payload_end],
                );
            }
        }
        #[cfg(not(target_arch = "mips"))]
        let _ = (clut_staging, pixel_bounce);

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

        let generation = preserve_gen.unwrap_or(self.slots[slot_idx].generation);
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
            generation,
            valid: true,
        };

        Ok(TextureHandle::from_raw_parts(slot_idx as u16, generation))
    }

    /// Allocates a mutable `PSMCT32` VRAM texture slot suitable for streaming CPU-rendered RGBA buffers.
    pub fn alloc_dynamic_rgba(
        &mut self,
        name: &str,
        width: u16,
        height: u16,
        pinned: bool,
        vram: &mut VramAllocator,
    ) -> Result<TextureHandle, TextureError> {
        self.alloc_dynamic_with_psm(name, width, height, PixelStorageMode::Psmct32, pinned, vram)
    }

    /// Allocates a mutable `PSMCT16` (RGBA5551) VRAM texture slot using half the GS VRAM of `PSMCT32`.
    pub fn alloc_dynamic_rgb5551(
        &mut self,
        name: &str,
        width: u16,
        height: u16,
        pinned: bool,
        vram: &mut VramAllocator,
    ) -> Result<TextureHandle, TextureError> {
        self.alloc_dynamic_with_psm(name, width, height, PixelStorageMode::Psmct16, pinned, vram)
    }

    /// Atomically validates `rgba_pixels`, allocates (or reuses) a `PSMCT32` VRAM slot, and uploads pixels.
    /// Rolls back VRAM and slot state if validation fails so no VRAM is leaked on bad inputs.
    #[allow(clippy::too_many_arguments)]
    pub fn alloc_and_upload_dynamic_rgba(
        &mut self,
        name: &str,
        width: u16,
        height: u16,
        pinned: bool,
        rgba_pixels: &[u8],
        vram: &mut VramAllocator,
        pixel_bounce: Option<&mut [u8]>,
    ) -> Result<TextureHandle, TextureError> {
        let expected_bytes = (width as usize)
            .checked_mul(height as usize)
            .and_then(|px| px.checked_mul(4))
            .ok_or(TextureError::UnsupportedDimensions)?;
        if rgba_pixels.len() < expected_bytes {
            return Err(TextureError::InvalidFormat);
        }
        let saved_cursor = vram.cursor_blocks();
        let existed = self.find_by_hash(fnv1a_64(name)).is_some();
        let handle = self.alloc_dynamic_rgba(name, width, height, pinned, vram)?;
        if let Err(err) = self.update_dynamic_rgba_staged(handle, rgba_pixels, pixel_bounce) {
            if !existed {
                let _ = self.unload(handle);
                vram.restore_cursor(saved_cursor);
            }
            return Err(err);
        }
        Ok(handle)
    }

    fn alloc_dynamic_with_psm(
        &mut self,
        name: &str,
        width: u16,
        height: u16,
        psm: PixelStorageMode,
        pinned: bool,
        vram: &mut VramAllocator,
    ) -> Result<TextureHandle, TextureError> {
        if width == 0 || height == 0 || width > 1024 || height > 1024 {
            return Err(TextureError::UnsupportedDimensions);
        }
        let hash = fnv1a_64(name);
        if let Some(existing) = self.find_by_hash(hash) {
            if let Some(info) = self.get(existing) {
                if info.psm == psm && info.content_w == width && info.content_h == height {
                    return Ok(existing);
                }
            }
            return Err(TextureError::InvalidFormat);
        }
        let padded_w = width.next_power_of_two().max(16);
        let padded_h = height.next_power_of_two().max(16);
        let tw = log2_pow2(padded_w).ok_or(TextureError::UnsupportedDimensions)?;
        let th = log2_pow2(padded_h).ok_or(TextureError::UnsupportedDimensions)?;

        let slot_idx = (0..MAX)
            .find(|&idx| !self.slots[idx].valid)
            .ok_or(TextureError::CacheFull)?;
        let tex_alloc = vram
            .alloc_texture(padded_w, padded_h, psm)
            .ok_or(TextureError::OutOfVram)?;

        let tex0 = Tex0Config {
            tbp0: tex_alloc.tbp,
            tbw: tex_alloc.tbw,
            psm,
            tw,
            th,
            use_alpha: true,
            tfx: TexFunction::Modulate,
            cbp: 0,
            cpsm: PixelStorageMode::Psmct32,
            csm2: false,
            csa: 0,
            cld: 0,
        }
        .encode();

        let generation = self.slots[slot_idx].generation;
        self.slots[slot_idx] = TextureSlot {
            hash,
            info: TextureInfo {
                padded_w,
                padded_h,
                content_w: width,
                content_h: height,
                tex0,
                psm,
                tbp: tex_alloc.tbp,
                cbp: 0,
                blocks: tex_alloc.blocks,
                pinned,
            },
            generation,
            valid: true,
        };

        Ok(TextureHandle::from_raw_parts(slot_idx as u16, generation))
    }

    /// Streams updated `PSMCT32` pixels into an existing VRAM texture (bouncing unaligned slices safely).
    pub fn update_dynamic_rgba(
        &self,
        handle: TextureHandle,
        rgba_pixels: &[u8],
    ) -> Result<(), TextureError> {
        self.update_dynamic_pixels(handle, PixelStorageMode::Psmct32, 4, rgba_pixels, None)
    }

    /// Streams updated `PSMCT32` pixels using a caller-owned 16B-aligned bounce buffer (zero stack cost).
    pub fn update_dynamic_rgba_staged(
        &self,
        handle: TextureHandle,
        rgba_pixels: &[u8],
        pixel_bounce: Option<&mut [u8]>,
    ) -> Result<(), TextureError> {
        self.update_dynamic_pixels(handle, PixelStorageMode::Psmct32, 4, rgba_pixels, pixel_bounce)
    }

    /// Streams updated `PSMCT16` (RGBA5551 little-endian `u16`) pixels into an existing VRAM texture.
    pub fn update_dynamic_rgb5551(
        &self,
        handle: TextureHandle,
        rgb5551_pixels: &[u8],
    ) -> Result<(), TextureError> {
        self.update_dynamic_pixels(handle, PixelStorageMode::Psmct16, 2, rgb5551_pixels, None)
    }

    /// Streams updated `PSMCT16` pixels using a caller-owned 16B-aligned bounce buffer.
    pub fn update_dynamic_rgb5551_staged(
        &self,
        handle: TextureHandle,
        rgb5551_pixels: &[u8],
        pixel_bounce: Option<&mut [u8]>,
    ) -> Result<(), TextureError> {
        self.update_dynamic_pixels(
            handle,
            PixelStorageMode::Psmct16,
            2,
            rgb5551_pixels,
            pixel_bounce,
        )
    }

    fn update_dynamic_pixels(
        &self,
        handle: TextureHandle,
        expected_psm: PixelStorageMode,
        bpp: usize,
        pixels: &[u8],
        pixel_bounce: Option<&mut [u8]>,
    ) -> Result<(), TextureError> {
        let info = self.get(handle).ok_or(TextureError::NotFound)?;
        if info.psm != expected_psm {
            return Err(TextureError::InvalidFormat);
        }
        let expected_bytes = (info.content_w as usize) * (info.content_h as usize) * bpp;
        if pixels.len() < expected_bytes {
            return Err(TextureError::InvalidFormat);
        }
        #[cfg(target_arch = "mips")]
        {
            let tbw = ((info.padded_w / 64).max(1)) as u8;
            upload_region_to_gs_vram(
                info.tbp,
                tbw,
                expected_psm,
                info.content_w,
                info.content_h,
                &pixels[..expected_bytes],
                pixel_bounce,
            );
        }
        #[cfg(not(target_arch = "mips"))]
        let _ = (info, expected_bytes, pixel_bounce);
        Ok(())
    }
}

impl<const MAX: usize> Default for TextureCache<MAX> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alloc_dynamic_rgba_sets_pow2_vram_and_content_bounds() {
        let mut cache: TextureCache<8> = TextureCache::new();
        let mut vram = VramAllocator::new();
        let tex = cache
            .alloc_dynamic_rgba("ray_fb", 160, 112, true, &mut vram)
            .expect("valid dynamic RGBA dimensions");
        let info = cache.get(tex).expect("slot populated");
        assert_eq!(info.content_w, 160);
        assert_eq!(info.content_h, 112);
        assert_eq!(info.padded_w, 256);
        assert_eq!(info.padded_h, 128);
        assert_eq!(info.psm, PixelStorageMode::Psmct32);
        assert!(info.pinned);
    }

    #[test]
    fn alloc_and_update_dynamic_rgba_validate_bounds_and_reuse() {
        let mut cache: TextureCache<8> = TextureCache::new();
        let mut vram = VramAllocator::new();
        assert_eq!(
            cache.alloc_dynamic_rgba("zero", 0, 4, false, &mut vram),
            Err(TextureError::UnsupportedDimensions)
        );
        assert_eq!(
            cache.alloc_dynamic_rgba("huge", 1025, 4, false, &mut vram),
            Err(TextureError::UnsupportedDimensions)
        );
        // Odd pixel counts (e.g. runtime BMP/TGA) and unaligned buffers work via staged DMA bounce.
        let odd = cache
            .alloc_dynamic_rgba("odd_5x3", 5, 3, false, &mut vram)
            .expect("odd dimensions supported");
        let unaligned_buf = [0x80u8; 5 * 3 * 4 + 3];
        assert!(cache.update_dynamic_rgba(odd, &unaligned_buf[1..]).is_ok());

        let tex = cache
            .alloc_dynamic_rgba("ok_4x4", 4, 4, true, &mut vram)
            .expect("valid 4x4 texture");
        assert_eq!(cache.alloc_dynamic_rgba("ok_4x4", 4, 4, true, &mut vram), Ok(tex));
        assert_eq!(
            cache.alloc_dynamic_rgba("ok_4x4", 8, 4, true, &mut vram),
            Err(TextureError::InvalidFormat)
        );

        let aligned = Align16::new([0x80u8; 4 * 4 * 4]);
        assert!(cache.update_dynamic_rgba(tex, aligned.get()).is_ok());
        assert_eq!(
            cache.update_dynamic_rgba(tex, &aligned.get()[..32]),
            Err(TextureError::InvalidFormat)
        );
    }

    #[test]
    fn generational_texture_handle_rejects_stale_slot_reuse() {
        let mut cache: TextureCache<4> = TextureCache::new();
        let mut vram = VramAllocator::new();
        let old = cache.alloc_dynamic_rgba("tex_a", 16, 16, false, &mut vram).unwrap();
        assert!(cache.get(old).is_some());
        cache.clear_non_pinned();
        assert!(cache.get(old).is_none());
        let reused = cache.alloc_dynamic_rgba("tex_b", 32, 32, false, &mut vram).unwrap();
        assert_eq!(reused.index(), old.index());
        assert_ne!(reused.generation(), old.generation());
        assert!(cache.get(old).is_none());
        assert_eq!(cache.get(reused).unwrap().content_w, 32);
    }
}
