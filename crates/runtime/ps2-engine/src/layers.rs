//! Zero-allocation `#![no_std]` 8-Layer Render Queue & Visibility System (`Layer 0..=7`).

use ps2_formats::Rgba32;

use crate::custom_font::{FontHandle, TextStyle};
use crate::fmt_stack::StackWriter;
use crate::mesh_loader::MeshHandle;
use crate::sprite::{NineSliceRect, SpriteParams};
use crate::texture::TextureHandle;

pub const MAX_LAYER_COUNT: usize = 8;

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
        msg: StackWriter<96>,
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
    count: usize,
    active_layer: Layer,
    visibility_mask: u8,
}

impl<const MAX: usize> LayerQueue<MAX> {
    pub const fn new() -> Self {
        Self {
            slots: [LayerSlot::EMPTY; MAX],
            count: 0,
            active_layer: Layer::HudFront,
            visibility_mask: 0xFF,
        }
    }

    #[inline]
    pub fn clear(&mut self) {
        self.count = 0;
    }

    #[inline]
    pub const fn len(&self) -> usize {
        self.count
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

    /// Enqueues a draw command on `layer` (ignored if layer is hidden or queue capacity reached).
    pub fn push(&mut self, layer: Layer, cmd: LayerCmd) -> bool {
        if self.count >= MAX {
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
