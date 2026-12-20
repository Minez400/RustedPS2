//! Scratchpad-resident zero-allocation particle system (`ps2::particles`).

pub use ps2_engine::particles::{Particle, ParticleEmitter, ParticleSpawnConfig};

#[cfg(target_arch = "mips")]
pub use ps2_engine::particles::init_scratchpad_emitter;
