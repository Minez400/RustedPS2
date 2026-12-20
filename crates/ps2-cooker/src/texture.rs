//! Offline PS2 texture cooker (`PNG`/`BMP`/`TGA`/`JPEG` -> `.ps2tex`):
//! Median-Cut CLUT quantization (`PSMT4` 16-color / `PSMT8` 256-color), GS alpha scaling (`0..0x80`),
//! and `PSMT8 -> PSMCT32` offline VRAM swizzling via `ps2-gs`.

use std::path::Path;

use ps2_formats::{PixelStorageMode, Ps2TexHeader};
use ps2_gs::swizzle::{log2_pow2, swizzle_psmt8_to_psmct32};
use ps2_gs::vram::VramAllocator;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureCookOptions {
    pub target_psm: PixelStorageMode,
    pub swizzle: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureTargetFormat {
    Fixed(PixelStorageMode),
    Auto,
}

impl Default for TextureCookOptions {
    fn default() -> Self {
        Self {
            target_psm: PixelStorageMode::Psmt8,
            swizzle: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CookedTexture {
    pub header: Ps2TexHeader,
    /// GS-scaled RGBA entries (`alpha` in `0..=0x80`), empty for `PSMCT32`.
    pub clut_rgba: Vec<[u8; 4]>,
    /// Final pixel payload (swizzled `PSMT8`, packed 2-px/byte `PSMT4`, or linear `PSMCT32`).
    pub pixel_data: Vec<u8>,
}

impl CookedTexture {
    /// Exact GS VRAM footprint in 256-byte blocks (texture + optional CLUT).
    pub fn vram_blocks_required(&self) -> u16 {
        let mut sim = VramAllocator::new();
        let tex_blocks = sim
            .alloc_texture(self.header.width, self.header.height, self.header.psm)
            .map(|a| a.blocks)
            .unwrap_or(0);
        let clut_blocks = if self.clut_rgba.is_empty() {
            0
        } else {
            sim.alloc_clut(self.clut_rgba.len() as u16, PixelStorageMode::Psmct32)
                .map(|a| a.blocks)
                .unwrap_or(0)
        };
        tex_blocks + clut_blocks
    }

    /// Serializes to 16-byte DMA-aligned `.ps2tex` binary:
    /// `[Ps2TexHeader (16B)] [CLUT RGBA32 (0 / 64 / 1024B)] [Pixel Data (padded to 16B)]`.
    pub fn to_bytes(&self) -> Vec<u8> {
        let clut_bytes = self.clut_rgba.len() * 4;
        let raw_len = Ps2TexHeader::SIZE + clut_bytes + self.pixel_data.len();
        let aligned_len = raw_len.next_multiple_of(16);
        let mut out = Vec::with_capacity(aligned_len);
        out.extend_from_slice(&self.header.to_le_bytes());
        for c in &self.clut_rgba {
            out.extend_from_slice(c);
        }
        out.extend_from_slice(&self.pixel_data);
        out.resize(aligned_len, 0);
        out
    }
}

/// Converts standard 8-bit alpha `[0..255]` into PlayStation 2 GS alpha `[0..0x80]`.
#[inline]
pub fn scale_alpha_for_gs(alpha: u8) -> u8 {
    (((alpha as u16) * 0x80 + 127) / 255).min(0x80) as u8
}

fn clut_len_for_psm(psm: PixelStorageMode) -> Result<usize, String> {
    match psm {
        PixelStorageMode::Psmt8 => Ok(256),
        PixelStorageMode::Psmt4 => Ok(16),
        PixelStorageMode::Psmct32 => Ok(0),
        other => Err(format!("unsupported texture cook format: {other:?}")),
    }
}

/// Pure-Rust Median-Cut palette quantizer over RGBA8 pixels.
/// Uses a `BinaryHeap` with cached bucket ranges + linear-time `select_nth_unstable_by_key` partitioning.
fn median_cut_palette(pixels: &[[u8; 4]], max_colors: usize) -> Vec<[u8; 4]> {
    use std::cmp::Ordering;
    use std::collections::BinaryHeap;

    struct Bucket {
        range: u8,
        axis: usize,
        start: usize,
        end: usize,
    }
    impl PartialEq for Bucket {
        fn eq(&self, other: &Self) -> bool {
            self.range == other.range && (self.end - self.start) == (other.end - other.start)
        }
    }
    impl Eq for Bucket {}
    impl PartialOrd for Bucket {
        fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
            Some(self.cmp(other))
        }
    }
    impl Ord for Bucket {
        fn cmp(&self, other: &Self) -> Ordering {
            self.range
                .cmp(&other.range)
                .then_with(|| (self.end - self.start).cmp(&(other.end - other.start)))
        }
    }

    let mut work = pixels.to_vec();
    let mut heap = BinaryHeap::with_capacity(max_colors);
    let mut finished: Vec<(usize, usize)> = Vec::with_capacity(max_colors);

    let (axis0, range0) = channel_range(&work);
    if work.len() > 1 && range0 > 0 {
        heap.push(Bucket {
            range: range0,
            axis: axis0,
            start: 0,
            end: work.len(),
        });
    } else {
        finished.push((0, work.len()));
    }

    while heap.len() + finished.len() < max_colors {
        let Some(b) = heap.pop() else {
            break;
        };
        let slice = &mut work[b.start..b.end];
        let mid_rel = slice.len() / 2;
        slice.select_nth_unstable_by_key(mid_rel, |c| c[b.axis]);
        let mid = b.start + mid_rel;

        for (s, e) in [(b.start, mid), (mid, b.end)] {
            let (ax, rg) = channel_range(&work[s..e]);
            if e - s > 1 && rg > 0 {
                heap.push(Bucket {
                    range: rg,
                    axis: ax,
                    start: s,
                    end: e,
                });
            } else {
                finished.push((s, e));
            }
        }
    }
    while let Some(b) = heap.pop() {
        finished.push((b.start, b.end));
    }

    let mut palette: Vec<[u8; 4]> = finished
        .into_iter()
        .map(|(s, e)| {
            let mut sums = [0u64; 4];
            for px in &work[s..e] {
                for ch in 0..4 {
                    sums[ch] += px[ch] as u64;
                }
            }
            let n = (e - s).max(1) as u64;
            let half = n / 2;
            [
                ((sums[0] + half) / n).min(255) as u8,
                ((sums[1] + half) / n).min(255) as u8,
                ((sums[2] + half) / n).min(255) as u8,
                scale_alpha_for_gs(((sums[3] + half) / n).min(255) as u8),
            ]
        })
        .collect();
    palette.resize(max_colors, [0, 0, 0, 0x80]);
    palette
}

fn channel_range(pixels: &[[u8; 4]]) -> (usize, u8) {
    let mut mins = [255u8; 4];
    let mut maxs = [0u8; 4];
    for px in pixels {
        for ch in 0..4 {
            if px[ch] < mins[ch] {
                mins[ch] = px[ch];
            }
            if px[ch] > maxs[ch] {
                maxs[ch] = px[ch];
            }
        }
    }
    let mut best_axis = 0;
    let mut best_range = 0;
    for ch in 0..4 {
        let r = maxs[ch].saturating_sub(mins[ch]);
        if r >= best_range {
            best_range = r;
            best_axis = ch;
        }
    }
    (best_axis, best_range)
}

#[inline]
fn nearest_palette_index(px: [u8; 4], palette: &[[u8; 4]]) -> u8 {
    let gs_a = scale_alpha_for_gs(px[3]);
    let mut best_idx = 0usize;
    let mut best_dist = u32::MAX;
    for (idx, c) in palette.iter().enumerate() {
        let dr = (px[0] as i32) - (c[0] as i32);
        let dg = (px[1] as i32) - (c[1] as i32);
        let db = (px[2] as i32) - (c[2] as i32);
        // Scale GS alpha [0..128] back to [0..256] so transparency matches RGB perceptual weight.
        let da = ((gs_a as i32) - (c[3] as i32)) * 2;
        let dist = (dr * dr + dg * dg + db * db + da * da) as u32;
        if dist < best_dist {
            best_dist = dist;
            best_idx = idx;
            if dist == 0 {
                break;
            }
        }
    }
    best_idx as u8
}

/// Cooks raw RGBA8 pixel data (`rgba.len() == width * height * 4`) into a DMA-ready `.ps2tex`.
pub fn cook_rgba_to_ps2tex(
    rgba: &[u8],
    width: u16,
    height: u16,
    opts: TextureCookOptions,
) -> Result<CookedTexture, String> {
    if log2_pow2(width).is_none() || log2_pow2(height).is_none() {
        return Err(format!(
            "GS texture dimensions must be powers of two in [1..=1024], got {width}x{height}"
        ));
    }
    let pixel_count = (width as usize) * (height as usize);
    if rgba.len() != pixel_count * 4 {
        return Err(format!(
            "expected {} RGBA bytes for {width}x{height}, got {}",
            pixel_count * 4,
            rgba.len()
        ));
    }

    let pixels: Vec<[u8; 4]> = rgba
        .as_chunks::<4>()
        .0
        .to_vec();

    let clut_size = clut_len_for_psm(opts.target_psm)?;
    match opts.target_psm {
        PixelStorageMode::Psmct32 => {
            let mut out = Vec::with_capacity(rgba.len());
            for px in &pixels {
                out.extend_from_slice(&[px[0], px[1], px[2], scale_alpha_for_gs(px[3])]);
            }
            Ok(CookedTexture {
                header: Ps2TexHeader::new(width, height, PixelStorageMode::Psmct32, false, 1),
                clut_rgba: Vec::new(),
                pixel_data: out,
            })
        }
        PixelStorageMode::Psmt8 => {
            let palette = median_cut_palette(&pixels, clut_size);
            let mut lut = std::collections::HashMap::with_capacity(512);
            let linear: Vec<u8> = pixels
                .iter()
                .map(|&px| {
                    let key = u32::from_le_bytes(px);
                    *lut.entry(key)
                        .or_insert_with(|| nearest_palette_index(px, &palette))
                })
                .collect();
            let can_swizzle = opts.swizzle && width >= 16 && height >= 16;
            let pixel_data = if can_swizzle {
                let mut swizzled = vec![0u8; linear.len()];
                if !swizzle_psmt8_to_psmct32(&linear, &mut swizzled, width as usize, height as usize) {
                    return Err(format!("PSMT8 swizzle failed for {width}x{height}"));
                }
                swizzled
            } else {
                linear
            };
            Ok(CookedTexture {
                header: Ps2TexHeader::new(width, height, PixelStorageMode::Psmt8, can_swizzle, 1),
                clut_rgba: palette,
                pixel_data,
            })
        }
        PixelStorageMode::Psmt4 => {
            let palette = median_cut_palette(&pixels, clut_size);
            let mut lut = std::collections::HashMap::with_capacity(64);
            let mut lookup = |px: [u8; 4]| -> u8 {
                let key = u32::from_le_bytes(px);
                *lut.entry(key)
                    .or_insert_with(|| nearest_palette_index(px, &palette))
                    & 0x0F
            };
            let mut packed = Vec::with_capacity(pixel_count.div_ceil(2));
            let (chunks, rem) = pixels.as_chunks::<2>();
            for pair in chunks {
                let lo = lookup(pair[0]);
                let hi = lookup(pair[1]);
                packed.push(lo | (hi << 4));
            }
            if let Some(&last) = rem.first() {
                packed.push(lookup(last));
            }
            Ok(CookedTexture {
                header: Ps2TexHeader::new(width, height, PixelStorageMode::Psmt4, false, 1),
                clut_rgba: palette,
                pixel_data: packed,
            })
        }
        other => Err(format!("unsupported texture format {other:?}")),
    }
}

/// Selects the most VRAM-efficient GS pixel format for an RGBA8 image (`Psmt4` <= 16 unique
/// colors, `Psmt8` <= 256 or standard sprites, `Psmct32` only when requested explicitly).
pub fn quantize_auto_format(rgba: &[u8]) -> PixelStorageMode {
    let mut seen: Vec<[u8; 4]> = Vec::with_capacity(17);
    for px in rgba.as_chunks::<4>().0 {
        let q = [px[0], px[1], px[2], px[3]];
        if !seen.contains(&q) {
            seen.push(q);
            if seen.len() > 16 {
                return PixelStorageMode::Psmt8;
            }
        }
    }
    PixelStorageMode::Psmt4
}

/// Cooks any `1..=1024` RGBA8 image (including non-power-of-two dimensions) into a padded
/// power-of-two `.ps2tex`, recording exact `(content_w, content_h)` inside `Ps2TexHeader`.
pub fn cook_rgba_to_ps2tex_npot(
    rgba: &[u8],
    width: u16,
    height: u16,
    opts: TextureCookOptions,
    format: TextureTargetFormat,
) -> Result<CookedTexture, String> {
    if width == 0 || height == 0 || width > 1024 || height > 1024 {
        return Err(format!(
            "PS2 texture dimensions must be in 1..=1024, got {width}x{height}"
        ));
    }
    let expected = (width as usize) * (height as usize) * 4;
    if rgba.len() != expected {
        return Err(format!(
            "expected {expected} RGBA bytes for {width}x{height}, got {}",
            rgba.len()
        ));
    }

    let padded_w = width.next_power_of_two().clamp(16, 1024);
    let padded_h = height.next_power_of_two().clamp(16, 1024);

    let mut cooked = if padded_w == width && padded_h == height {
        let target_psm = match format {
            TextureTargetFormat::Fixed(psm) => psm,
            TextureTargetFormat::Auto => quantize_auto_format(rgba),
        };
        cook_rgba_to_ps2tex(
            rgba,
            width,
            height,
            TextureCookOptions {
                target_psm,
                swizzle: opts.swizzle && target_psm == PixelStorageMode::Psmt8,
            },
        )?
    } else {
        let mut padded = vec![0u8; (padded_w as usize) * (padded_h as usize) * 4];
        let src_stride = (width as usize) * 4;
        let dst_stride = (padded_w as usize) * 4;
        // Edge-clamp padding prevents bilinear black-fringe bleed on PS2 GS and avoids injecting
        // synthetic `[0, 0, 0, 0]` transparent pixels into median-cut palette quantization.
        for row in 0..(padded_h as usize) {
            let src_row = row.min((height as usize) - 1);
            let s0 = src_row * src_stride;
            let d0 = row * dst_stride;
            padded[d0..d0 + src_stride].copy_from_slice(&rgba[s0..s0 + src_stride]);
            let last_px = &rgba[s0 + src_stride - 4..s0 + src_stride];
            for col in (width as usize)..(padded_w as usize) {
                let dp = d0 + col * 4;
                padded[dp..dp + 4].copy_from_slice(last_px);
            }
        }
        let target_psm = match format {
            TextureTargetFormat::Fixed(psm) => psm,
            TextureTargetFormat::Auto => quantize_auto_format(rgba),
        };
        cook_rgba_to_ps2tex(
            &padded,
            padded_w,
            padded_h,
            TextureCookOptions {
                target_psm,
                swizzle: opts.swizzle && target_psm == PixelStorageMode::Psmt8,
            },
        )?
    };

    if padded_w != width || padded_h != height {
        cooked.header.set_content_dimensions(width, height);
    }
    Ok(cooked)
}

/// Loads an image file (`PNG`, `BMP`, `TGA`, `JPEG`) — including NPOT dimensions — and cooks it to `.ps2tex`.
pub fn cook_image_file_to_ps2tex(
    path: &Path,
    opts: TextureCookOptions,
) -> Result<CookedTexture, String> {
    let img = image::open(path)
        .map_err(|e| format!("failed to decode image '{}': {e}", path.display()))?
        .to_rgba8();
    let (w, h) = img.dimensions();
    let w16 = u16::try_from(w).map_err(|_| format!("texture width {w} exceeds u16"))?;
    let h16 = u16::try_from(h).map_err(|_| format!("texture height {h} exceeds u16"))?;
    cook_rgba_to_ps2tex_npot(img.as_raw(), w16, h16, opts, TextureTargetFormat::Fixed(opts.target_psm))
}

/// Parses a serialized `.ps2tex` binary back into its structured header, CLUT, and pixel payload.
pub fn parse_ps2tex(bytes: &[u8]) -> Result<CookedTexture, String> {
    let header = Ps2TexHeader::from_le_bytes(bytes).map_err(|e| format!("invalid .ps2tex: {e:?}"))?;
    if header.width == 0 || header.height == 0 {
        return Err("invalid 0x0 .ps2tex dimensions".into());
    }
    let clut_entries = clut_len_for_psm(header.psm)?;
    let clut_bytes = clut_entries * 4;
    let pixel_count = (header.width as usize) * (header.height as usize);
    let pixel_bytes = match header.psm {
        PixelStorageMode::Psmct32 => pixel_count * 4,
        PixelStorageMode::Psmt8 => pixel_count,
        PixelStorageMode::Psmt4 => pixel_count.div_ceil(2),
        other => return Err(format!("unsupported format {other:?}")),
    };
    let payload_end = Ps2TexHeader::SIZE + clut_bytes + pixel_bytes;
    if bytes.len() < payload_end {
        return Err(format!(
            "truncated .ps2tex: expected at least {payload_end} bytes, found {}",
            bytes.len()
        ));
    }

    let clut_slice = &bytes[Ps2TexHeader::SIZE..Ps2TexHeader::SIZE + clut_bytes];
    let clut_rgba: Vec<[u8; 4]> = clut_slice.as_chunks::<4>().0.to_vec();
    let pixel_data = bytes[Ps2TexHeader::SIZE + clut_bytes..payload_end].to_vec();
    Ok(CookedTexture {
        header,
        clut_rgba,
        pixel_data,
    })
}
