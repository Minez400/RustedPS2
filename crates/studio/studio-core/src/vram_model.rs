//! Real 4 MB PlayStation 2 GS VRAM budget simulator backed directly by `ps2_gs::vram::VramAllocator`.

use ps2_formats::PixelStorageMode;
use ps2_gs::vram::{
    VramAllocator, GS_VRAM_BLOCKS_PER_PAGE, GS_VRAM_BLOCK_BYTES, GS_VRAM_TOTAL_BLOCKS,
};

use crate::project::VramTextureEntry;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VramSegmentKind {
    Framebuffer0,
    Framebuffer1,
    ZBuffer,
    Texture,
    Clut,
    Free,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VramSegment {
    pub label: String,
    pub kind: VramSegmentKind,
    pub start_block: u16,
    pub blocks: u16,
    pub bytes: u32,
}

#[derive(Clone, Debug)]
pub struct VramBudgetReport {
    pub segments: Vec<VramSegment>,
    pub used_blocks: u16,
    pub total_blocks: u16,
    pub free_bytes: u32,
    pub overflow_count: usize,
}

/// Runs the exact runtime `VramAllocator` over the Studio's display config & cooked texture list.
pub fn simulate_vram_budget(
    width: u16,
    height: u16,
    fb_16bit: bool,
    textures: &[VramTextureEntry],
) -> VramBudgetReport {
    let mut alloc = VramAllocator::new();
    let mut segments = Vec::new();
    let mut overflow_count = 0usize;

    let fb_psm = if fb_16bit {
        PixelStorageMode::Psmct16s
    } else {
        PixelStorageMode::Psmct32
    };
    let zb_psm = if fb_16bit {
        PixelStorageMode::Psmz16s
    } else {
        PixelStorageMode::Psmz24
    };

    for (label, kind, psm) in [
        ("FB0 (Front)", VramSegmentKind::Framebuffer0, fb_psm),
        ("FB1 (Back)", VramSegmentKind::Framebuffer1, fb_psm),
        ("Z-Buffer", VramSegmentKind::ZBuffer, zb_psm),
    ] {
        if let Some(buf) = alloc.alloc_framebuffer(width, height, psm) {
            let blocks = buf.pages * GS_VRAM_BLOCKS_PER_PAGE;
            segments.push(VramSegment {
                label: label.into(),
                kind,
                start_block: buf.fbp * GS_VRAM_BLOCKS_PER_PAGE,
                blocks,
                bytes: (blocks as u32) * (GS_VRAM_BLOCK_BYTES as u32),
            });
        } else {
            overflow_count += 1;
        }
    }
    alloc.pin_current_watermark();

    for tex in textures {
        if let Some(t) = alloc.alloc_texture(tex.width, tex.height, tex.psm) {
            segments.push(VramSegment {
                label: tex.name.clone(),
                kind: VramSegmentKind::Texture,
                start_block: t.tbp,
                blocks: t.blocks,
                bytes: (t.blocks as u32) * (GS_VRAM_BLOCK_BYTES as u32),
            });
        } else {
            overflow_count += 1;
        }
        if tex.clut_entries > 0 {
            if let Some(c) = alloc.alloc_clut(tex.clut_entries, PixelStorageMode::Psmct32) {
                segments.push(VramSegment {
                    label: format!("{} (CLUT)", tex.name),
                    kind: VramSegmentKind::Clut,
                    start_block: c.tbp,
                    blocks: c.blocks,
                    bytes: (c.blocks as u32) * (GS_VRAM_BLOCK_BYTES as u32),
                });
            } else {
                overflow_count += 1;
            }
        }
    }

    let usage = alloc.usage();
    let free_blocks = GS_VRAM_TOTAL_BLOCKS.saturating_sub(usage.used_blocks);
    if free_blocks > 0 {
        segments.push(VramSegment {
            label: "Free VRAM".into(),
            kind: VramSegmentKind::Free,
            start_block: usage.used_blocks,
            blocks: free_blocks,
            bytes: usage.free_bytes,
        });
    }

    VramBudgetReport {
        segments,
        used_blocks: usage.used_blocks,
        total_blocks: usage.total_blocks,
        free_bytes: usage.free_bytes,
        overflow_count,
    }
}
