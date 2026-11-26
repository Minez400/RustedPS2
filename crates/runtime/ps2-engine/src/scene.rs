//! Pyrite64-inspired `SceneManager` for deferred, leak-free PS2 level transitions.
//!
//! Scene transitions are queued during `update()` and flushed safely between frames,
//! clearing `World` entities and resetting transient scene VRAM/SPU2 watermarks cleanly.

use ps2_formats::fnv1a_64;

/// Deterministic 64-bit scene identifier computed via compile-time FNV-1a hash.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneId(pub u64);

impl SceneId {
    #[inline]
    pub const fn from_name(name: &str) -> Self {
        Self(fnv1a_64(name))
    }

    #[inline]
    pub const fn from_hash(hash: u64) -> Self {
        Self(hash)
    }

    #[inline]
    pub const fn hash(self) -> u64 {
        self.0
    }
}

/// Manages active scene identity and deferred safe transitions between frames.
#[derive(Clone, Copy, Debug)]
pub struct SceneManager {
    current: SceneId,
    pending: Option<SceneId>,
}

impl SceneManager {
    #[inline]
    pub const fn new(initial: SceneId) -> Self {
        Self {
            current: initial,
            pending: None,
        }
    }

    #[inline]
    pub const fn current(&self) -> SceneId {
        self.current
    }

    #[inline]
    pub const fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    /// Requests a scene transition executed safely at the start of the next frame.
    #[inline]
    pub fn request_switch(&mut self, next: SceneId) {
        self.pending = Some(next);
    }

    /// Consumes a queued transition and advances `current`.
    #[inline]
    pub fn take_pending_transition(&mut self) -> Option<SceneId> {
        let next = self.pending.take()?;
        self.current = next;
        Some(next)
    }
}
