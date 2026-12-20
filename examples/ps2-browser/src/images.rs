//! Reusable 6-slot `PSMCT16` GS VRAM web texture pool + dedicated `512x256` Cinema Video slot.

use ps2::api::{try_create_rgb5551_texture, try_update_rgb5551_texture};
use ps2::prelude::*;
use ps2::raw::engine::html::MAX_HTML_IMAGES;
use ps2::raw::engine::image_decode::{
    decode_image_auto, decode_jpeg_with_max_dim, decode_png_to_gs_rgba_with_scratch,
    downsample_rgba_into_stride, fit_dimensions, pack_rgba_to_psmct16_dithered, ImageDecodeError,
};
use ps2::raw::formats::Align16;

pub use crate::images_render::{draw_document_images, pump_next_page_image, rows_for_image_height};

const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// 6 reusable pinned `PSMCT16` web image slots (48 pages) + 1 dedicated `512x256` Cinema
/// Video slot (32 pages) = 80 GS VRAM pages total (fits cleanly inside the 92 free pages!).
const VRAM_SLOTS: [(&str, u16, u16); 6] = [
    ("web_img_hi0", 256, 256),
    ("web_img_hi1", 256, 256),
    ("web_img_lo0", 128, 128),
    ("web_img_lo1", 128, 128),
    ("web_img_lo2", 128, 128),
    ("web_img_lo3", 128, 128),
];

/// Zero-initialized `.bss` scratch buffers (~7.6 MB of 32 MB EE RAM, 0 bytes in ELF file).
struct DecodeScratch {
    rgba: Align16<[u8; 1024 * 1024 * 4 + 1024]>,
    jpeg_coeffs: [i16; 1_572_864],
    png_idat: [u8; 262_144],
    upload_rgba: [u8; 256 * 256 * 4],
    upload_16: Align16<[u8; 256 * 256 * 2]>,
}

static IMAGE_SCRATCH: StaticCell<DecodeScratch> = StaticCell::new(DecodeScratch {
    rgba: Align16::new([0u8; 1024 * 1024 * 4 + 1024]),
    jpeg_coeffs: [0i16; 1_572_864],
    png_idat: [0u8; 262_144],
    upload_rgba: [0u8; 256 * 256 * 4],
    upload_16: Align16::new([0u8; 256 * 256 * 2]),
});

#[inline]
fn with_scratch<R>(f: impl FnOnce(&mut DecodeScratch) -> R) -> R {
    IMAGE_SCRATCH.with(f)
}

#[derive(Clone, Copy, Debug)]
pub enum ImageStatus {
    Empty,
    Loaded {
        tex: TextureHandle,
        tex_w: u16,
        tex_h: u16,
    },
    Failed(&'static str),
}

pub struct ImagePool {
    pub owner_tab_slot: Option<usize>,
    vram_handles: [Option<TextureHandle>; 6],
    video_handle: Option<TextureHandle>,
    slot_used: [bool; 6],
    pub entries: [ImageStatus; MAX_HTML_IMAGES],
    pub next_to_load: usize,
    pub total_in_page: usize,
}

impl ImagePool {
    pub const fn new() -> Self {
        Self {
            owner_tab_slot: None,
            vram_handles: [None; 6],
            video_handle: None,
            slot_used: [false; 6],
            entries: [ImageStatus::Empty; MAX_HTML_IMAGES],
            next_to_load: 0,
            total_in_page: 0,
        }
    }

    pub fn release_if_owner(&mut self, tab_slot: usize) {
        if self.owner_tab_slot == Some(tab_slot) {
            self.owner_tab_slot = None;
            self.slot_used = [false; 6];
            self.entries = [ImageStatus::Empty; MAX_HTML_IMAGES];
            self.next_to_load = 0;
            self.total_in_page = 0;
        }
    }

    pub fn begin_tab_load(&mut self, tab_slot: usize, image_count: usize) {
        self.owner_tab_slot = Some(tab_slot);
        self.slot_used = [false; 6];
        self.entries = [ImageStatus::Empty; MAX_HTML_IMAGES];
        self.next_to_load = 0;
        self.total_in_page = image_count.min(MAX_HTML_IMAGES);
    }

    #[inline]
    pub fn is_busy_for(&self, tab_slot: usize) -> bool {
        self.owner_tab_slot == Some(tab_slot)
            && self.next_to_load < self.total_in_page
            && self.slot_used.iter().any(|&u| !u)
    }

    pub fn loaded_count(&self, tab_slot: usize) -> usize {
        if self.owner_tab_slot != Some(tab_slot) {
            return 0;
        }
        self.entries
            .iter()
            .filter(|e| matches!(e, ImageStatus::Loaded { .. }))
            .count()
    }

    fn pick_free_slot(&self, orig_w: u16, orig_h: u16) -> Option<usize> {
        let order: [usize; 6] = if orig_w <= 128 && orig_h <= 128 {
            [2, 3, 4, 5, 0, 1]
        } else {
            [0, 1, 2, 3, 4, 5]
        };
        order.into_iter().find(|&idx| !self.slot_used[idx])
    }

    fn ensure_vram_handle(&mut self, slot_idx: usize) -> Result<TextureHandle, &'static str> {
        if let Some(h) = self.vram_handles[slot_idx] {
            return Ok(h);
        }
        let (name, w, h) = VRAM_SLOTS[slot_idx];
        let handle = try_create_rgb5551_texture(name, w, h).map_err(|_| "VRAM")?;
        self.vram_handles[slot_idx] = Some(handle);
        Ok(handle)
    }

    /// Lazily allocates a dedicated `512x256` `PSMCT16` GS VRAM slot for crisp 144p/180p/216p
    /// `R2VS` Cinema Video playback without evicting cached page thumbnails.
    pub fn borrow_video_slot(&mut self) -> Result<TextureHandle, &'static str> {
        if let Some(h) = self.video_handle {
            return Ok(h);
        }
        let handle = try_create_rgb5551_texture("yt_video_512x256", 512, 256).map_err(|_| "VRAM")?;
        self.video_handle = Some(handle);
        Ok(handle)
    }

    /// Decodes a `PNG`/`JPEG` (`SOF0`/`SOF1`/`SOF2` up to 4K)/`GIF`/`ICO`/`BMP`/`TGA` payload,
    /// aspect-fits + Bayer-dithers it to `PSMCT16`, uploads to GS VRAM, and records its handle.
    pub fn decode_and_upload(
        &mut self,
        img_idx: usize,
        raw_bytes: &[u8],
    ) -> Result<(u16, u16, u16, u16), &'static str> {
        if img_idx >= MAX_HTML_IMAGES {
            return Err("limite");
        }
        let meta = with_scratch(|s| {
            let rgba = s.rgba.get_mut();
            if raw_bytes.len() >= 8 && raw_bytes[0..8] == PNG_SIG {
                decode_png_to_gs_rgba_with_scratch(raw_bytes, &mut s.png_idat, rgba)
            } else if raw_bytes.len() >= 3
                && raw_bytes[0] == 0xFF
                && raw_bytes[1] == 0xD8
                && raw_bytes[2] == 0xFF
            {
                decode_jpeg_with_max_dim(raw_bytes, 512, &mut s.jpeg_coeffs, rgba)
            } else {
                decode_image_auto(raw_bytes, rgba)
            }
        })
        .map_err(|e| match e {
            ImageDecodeError::UnsupportedFormat => {
                if raw_bytes.len() >= 12
                    && &raw_bytes[0..4] == b"RIFF"
                    && &raw_bytes[8..12] == b"WEBP"
                {
                    "webp"
                } else {
                    "formato"
                }
            }
            ImageDecodeError::UnsupportedBpp => "bpp",
            ImageDecodeError::BufferTooSmall => "grande",
            ImageDecodeError::InvalidHeader => "corrompida",
        })?;

        let slot_idx = self.pick_free_slot(meta.width, meta.height).ok_or("6 max")?;
        let (_, slot_w, slot_h) = VRAM_SLOTS[slot_idx];
        let (fit_w, fit_h) = fit_dimensions(meta.width, meta.height, slot_w, slot_h);
        if fit_w == 0 || fit_h == 0 {
            return Err("vazia");
        }

        let tex = self.ensure_vram_handle(slot_idx)?;
        let rgba_len = usize::from(slot_w) * usize::from(slot_h) * 4;
        let u16_len = usize::from(slot_w) * usize::from(slot_h) * 2;
        let upload_ok = with_scratch(|s| {
            downsample_rgba_into_stride(
                s.rgba.get(),
                meta.width,
                meta.height,
                fit_w,
                fit_h,
                slot_w,
                &mut s.upload_rgba[..rgba_len],
            );
            pack_rgba_to_psmct16_dithered(
                &s.upload_rgba[..rgba_len],
                fit_w,
                fit_h,
                slot_w,
                &mut s.upload_16.get_mut()[..u16_len],
            );
            try_update_rgb5551_texture(tex, &s.upload_16.get()[..u16_len]).is_ok()
        });
        if !upload_ok {
            return Err("DMA");
        }

        self.slot_used[slot_idx] = true;
        self.entries[img_idx] = ImageStatus::Loaded {
            tex,
            tex_w: fit_w,
            tex_h: fit_h,
        };
        Ok((fit_w, fit_h, meta.width, meta.height))
    }
}
