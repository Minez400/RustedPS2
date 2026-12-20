use ps2::particles::{ParticleEmitter, ParticleSpawnConfig};
use ps2::video::{VideoPlayer, VideoState};
use ps2_io::fileio::SliceReader;

#[test]
fn ps2_facade_exposes_phase7_particles_and_video() {
    let mut em = ParticleEmitter::<64>::new(1);
    assert_eq!(em.active_count(), 0);
    assert_eq!(em.emit(4, &ParticleSpawnConfig::default()), 4);

    let seq = [0x00, 0x00, 0x01, 0xB3, 0x14, 0x00, 0xF0, 0x24];
    let player = VideoPlayer::new(SliceReader::new(&seq)).expect("video header");
    assert_eq!(player.state(), VideoState::Stopped);
}
