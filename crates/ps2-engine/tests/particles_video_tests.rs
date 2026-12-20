use ps2_engine::particles::{ParticleEmitter, ParticleSpawnConfig};
use ps2_engine::video::{VideoPlayer, VideoState};
use ps2_formats::Rgba32;
use ps2_hal::mmio::SCRATCHPAD_SIZE;
use ps2_io::fileio::SliceReader;

#[test]
fn scratchpad_particle_emitter_fits_16kb_simulates_and_expires() {
    assert!(core::mem::size_of::<ParticleEmitter<256>>() <= SCRATCHPAD_SIZE);

    let mut emitter = ParticleEmitter::<256>::new(0x1234_5678);
    let cfg = ParticleSpawnConfig {
        origin: [0.0, 10.0, 0.0],
        vel_min: [-2.0, 5.0, 0.0],
        vel_max: [2.0, 8.0, 0.0],
        life_secs: 1.0,
        size_start: 8.0,
        size_end: 2.0,
        color_start: Rgba32::new(255, 200, 50, 255),
        color_end: Rgba32::new(255, 0, 0, 0),
    };
    let spawned = emitter.emit(16, &cfg);
    assert_eq!(spawned, 16);
    assert_eq!(emitter.active_count(), 16);

    emitter.step(0.5, [0.0, -9.8, 0.0]);
    assert_eq!(emitter.active_count(), 16);

    emitter.step(0.6, [0.0, -9.8, 0.0]);
    assert_eq!(emitter.active_count(), 0);
}

#[test]
fn mpeg_video_player_parses_stream_and_advances_frames() {
    // Sequence header (320x240, fps_code=4 => ~30fps) + picture start + seq end
    let mut fake_mpg = [0u8; 64];
    fake_mpg[0..8].copy_from_slice(&[0x00, 0x00, 0x01, 0xB3, 0x14, 0x00, 0xF0, 0x24]);
    fake_mpg[8..12].copy_from_slice(&[0x00, 0x00, 0x01, 0x00]);
    fake_mpg[12..16].copy_from_slice(&[0x00, 0x00, 0x01, 0xB7]);

    let reader = SliceReader::new(&fake_mpg);
    let mut player = VideoPlayer::new(reader).expect("init mpeg player");
    assert_eq!(player.dimensions(), (320, 240));
    assert_eq!(player.state(), VideoState::Stopped);

    player.play();
    assert_eq!(player.state(), VideoState::Playing);
    player.update(1.0 / 15.0);
    assert!(player.frame_index() >= 1);
    player.pause();
    assert_eq!(player.state(), VideoState::Paused);
}
