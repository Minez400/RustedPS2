//! Zero-allocation `#![no_std]` 8-Layer Render Queue & Visibility System (`Layer 0..=7`).

use ps2_formats::Rgba32;

use crate::custom_font::{FontHandle, TextStyle};
use crate::mesh_loader::MeshHandle;
use crate::sprite::{NineSliceRect, SpriteParams};
use crate::texture::TextureHandle;

pub const MAX_LAYER_COUNT: usize = 8;
/// Shared byte arena for queued layer text payloads (shrinks each `LayerSlot` ~2.7x vs inline strings).
pub const LAYER_TEXT_ARENA_BYTES: usize = 2048;

/// Ordered PlayStation 2 render & entity layers (`0 = Background` .. `7 = Debug`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layer {
    Background = 0,
    World3d = 1,
    Actors = 2,
    Effects = 3,
    HudBack = 4,
    HudMid = 5,
    HudFront = 6,
    Debug = 7,
}

impl Layer {
    pub const ALL: [Self; MAX_LAYER_COUNT] = [
        Self::Background,
        Self::World3d,
        Self::Actors,
        Self::Effects,
        Self::HudBack,
        Self::HudMid,
        Self::HudFront,
        Self::Debug,
    ];

    #[inline]
    pub const fn from_u8(raw: u8) -> Self {
        match raw & 0x07 {
            0 => Self::Background,
            1 => Self::World3d,
            2 => Self::Actors,
            3 => Self::Effects,
            4 => Self::HudBack,
            5 => Self::HudMid,
            6 => Self::HudFront,
            _ => Self::Debug,
        }
    }

    #[inline]
    pub const fn bit(self) -> u8 {
        1u8 << (self as u8)
    }

    #[inline]
    pub const fn is_3d_pass(self) -> bool {
        matches!(self, Self::World3d | Self::Actors | Self::Effects)
    }

    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Background => "L0:Background",
            Self::World3d => "L1:World3D",
            Self::Actors => "L2:Actors",
            Self::Effects => "L3:Effects",
            Self::HudBack => "L4:HudBack",
            Self::HudMid => "L5:HudMid",
            Self::HudFront => "L6:HudFront",
            Self::Debug => "L7:Debug",
        }
    }
}

#[derive(Clone, Copy)]
pub enum LayerCmd {
    Empty,
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: Rgba32,
    },
    RectOutline {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        thickness: f32,
        color: Rgba32,
    },
    GradientRect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        top: Rgba32,
        bottom: Rgba32,
    },
    Line {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        color: Rgba32,
    },
    Panel {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        bg: Rgba32,
        border: Rgba32,
    },
    ProgressBar {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        ratio: f32,
        bg: Rgba32,
        fill: Rgba32,
    },
    Sprite {
        tex: TextureHandle,
        params: SpriteParams,
    },
    NineSlice {
        tex: TextureHandle,
        rect: NineSliceRect,
    },
    Text {
        font: FontHandle,
        x: f32,
        y: f32,
        style: TextStyle,
        text_off: u16,
        text_len: u16,
    },
    Mesh {
        handle: MeshHandle,
        tex: Option<TextureHandle>,
        pos: [f32; 3],
        rot: [f32; 3],
        scale: f32,
        tint: Rgba32,
    },
    WorldLayer(u8),
    Debug3d,
    DebugOverlay,
}

#[derive(Clone, Copy)]
pub struct LayerSlot {
    pub layer: Layer,
    pub cmd: LayerCmd,
}

impl LayerSlot {
    const EMPTY: Self = Self {
        layer: Layer::Background,
        cmd: LayerCmd::Empty,
    };
}

/// Fixed-capacity layer draw-command queue flushing cleanly in strict `0 -> 7` order.
pub struct LayerQueue<const MAX: usize = 96> {
    slots: [LayerSlot; MAX],
    text_arena: [u8; LAYER_TEXT_ARENA_BYTES],
    text_len: usize,
    count: usize,
    dropped_count: usize,
    active_layer: Layer,
    visibility_mask: u8,
}

impl<const MAX: usize> LayerQueue<MAX> {
    pub const fn new() -> Self {
        Self {
            slots: [LayerSlot::EMPTY; MAX],
            text_arena: [0; LAYER_TEXT_ARENA_BYTES],
            text_len: 0,
            count: 0,
            dropped_count: 0,
            active_layer: Layer::HudFront,
            visibility_mask: 0xFF,
        }
    }

    /// Safe in-place initialization of `LayerQueue<MAX>` directly into a `MaybeUninit<Self>` slot.
    pub fn init_in_place_slot(dst: &mut core::mem::MaybeUninit<Self>) -> &mut Self {
        // Safety: `init_in_place` writes every field of `LayerQueue<MAX>`.
        unsafe {
            Self::init_in_place(dst.as_mut_ptr());
            dst.assume_init_mut()
        }
    }

    /// Initializes `LayerQueue<MAX>` directly in-place at `dst` without allocating a stack temporary.
    ///
    /// # Safety
    /// `dst` must be valid, properly aligned, and writable for `size_of::<Self>()` bytes.
    pub unsafe fn init_in_place(dst: *mut Self) {
        let mut i = 0;
        while i < MAX {
            unsafe { core::ptr::addr_of_mut!((*dst).slots[i]).write(LayerSlot::EMPTY) };
            i += 1;
        }
        unsafe {
            core::ptr::addr_of_mut!((*dst).text_arena)
                .cast::<u8>()
                .write_bytes(0, LAYER_TEXT_ARENA_BYTES);
            core::ptr::addr_of_mut!((*dst).text_len).write(0);
            core::ptr::addr_of_mut!((*dst).count).write(0);
            core::ptr::addr_of_mut!((*dst).dropped_count).write(0);
            core::ptr::addr_of_mut!((*dst).active_layer).write(Layer::HudFront);
            core::ptr::addr_of_mut!((*dst).visibility_mask).write(0xFF);
        }
    }

    #[inline]
    pub fn clear(&mut self) {
        self.count = 0;
        self.text_len = 0;
        self.dropped_count = 0;
    }

    /// Enqueues a text draw command storing UTF-8 bytes in the shared `text_arena`.
    pub fn push_text(
        &mut self,
        layer: Layer,
        font: FontHandle,
        x: f32,
        y: f32,
        style: TextStyle,
        msg: &str,
    ) -> bool {
        if self.count >= MAX {
            self.dropped_count = self.dropped_count.saturating_add(1);
            return false;
        }
        let avail = LAYER_TEXT_ARENA_BYTES.saturating_sub(self.text_len);
        let bytes = msg.as_bytes();
        let mut take = bytes.len().min(avail).min(96);
        while take > 0 && !msg.is_char_boundary(take) {
            take -= 1;
        }
        let off = self.text_len;
        self.text_arena[off..off + take].copy_from_slice(&bytes[..take]);
        self.text_len += take;
        self.slots[self.count] = LayerSlot {
            layer,
            cmd: LayerCmd::Text {
                font,
                x,
                y,
                style,
                text_off: off as u16,
                text_len: take as u16,
            },
        };
        self.count += 1;
        true
    }

    /// Returns the UTF-8 string slice stored in `text_arena` for a [`LayerCmd::Text`].
    #[inline]
    pub fn text_slice(&self, off: u16, len: u16) -> &str {
        let start = off as usize;
        let end = start.saturating_add(len as usize).min(self.text_len);
        if start <= end {
            core::str::from_utf8(&self.text_arena[start..end]).unwrap_or("")
        } else {
            ""
        }
    }

    #[inline]
    pub const fn len(&self) -> usize {
        self.count
    }

    #[inline]
    pub const fn capacity(&self) -> usize {
        MAX
    }

    #[inline]
    pub const fn remaining(&self) -> usize {
        MAX - self.count
    }

    #[inline]
    pub const fn dropped_count(&self) -> usize {
        self.dropped_count
    }

    #[inline]
    pub const fn slot_ref(&self, idx: usize) -> Option<&LayerSlot> {
        if idx < self.count {
            Some(&self.slots[idx])
        } else {
            None
        }
    }

    #[inline]
    pub const fn slot_layer(&self, idx: usize) -> Option<Layer> {
        if idx < self.count {
            Some(self.slots[idx].layer)
        } else {
            None
        }
    }

    #[inline]
    pub const fn slot(&self, idx: usize) -> Option<LayerSlot> {
        if idx < self.count {
            Some(self.slots[idx])
        } else {
            None
        }
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }

    #[inline]
    pub const fn active_layer(&self) -> Layer {
        self.active_layer
    }

    #[inline]
    pub fn set_active_layer(&mut self, layer: Layer) {
        self.active_layer = layer;
    }

    #[inline]
    pub const fn visibility_mask(&self) -> u8 {
        self.visibility_mask
    }

    #[inline]
    pub const fn is_visible(&self, layer: Layer) -> bool {
        (self.visibility_mask & layer.bit()) != 0
    }

    #[inline]
    pub fn set_visible(&mut self, layer: Layer, visible: bool) {
        if visible {
            self.visibility_mask |= layer.bit();
        } else {
            self.visibility_mask &= !layer.bit();
        }
    }

    /// Enqueues a draw command on `layer` (returns `false` and increments `dropped_count` if full).
    pub fn push(&mut self, layer: Layer, cmd: LayerCmd) -> bool {
        if self.count >= MAX {
            self.dropped_count = self.dropped_count.saturating_add(1);
            return false;
        }
        self.slots[self.count] = LayerSlot { layer, cmd };
        self.count += 1;
        true
    }

    /// Visits every visible queued command in ascending hardware layer order (`0 -> 7`)
    /// while preserving original submission order inside each layer.
    pub fn for_each_sorted_visible(&self, mut f: impl FnMut(Layer, &LayerCmd)) {
        for layer in Layer::ALL {
            if !self.is_visible(layer) {
                continue;
            }
            let mut i = 0;
            while i < self.count {
                if self.slots[i].layer == layer {
                    f(layer, &self.slots[i].cmd);
                }
                i += 1;
            }
        }
    }
}

impl<const MAX: usize> Default for LayerQueue<MAX> {
    fn default() -> Self {
        Self::new()
    }
}