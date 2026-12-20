use ps2::sound::{AdpcmHeader, AdpcmStream, Music, Sfx, Sound, Stream, WavHeader, ADS_HEADER_SIZE};
use ps2_formats::MAGIC_VAGP;
use ps2_io::fileio::SliceReader;

const TEST_WAV: [u8; 44 + 192] = {
    let mut b = [0u8; 44 + 192];
    b[0] = b'R'; b[1] = b'I'; b[2] = b'F'; b[3] = b'F';
    b[8] = b'W'; b[9] = b'A'; b[10] = b'V'; b[11] = b'E';
    b[12] = b'f'; b[13] = b'm'; b[14] = b't'; b[15] = b' ';
    b[16] = 16; // fmt chunk size
    b[20] = 1;  // PCM
    b[22] = 2;  // stereo
    // 48000 Hz = 0x0000BB80 LE
    b[24] = 0x80; b[25] = 0xBB;
    b[34] = 16; // bits per sample
    b[36] = b'd'; b[37] = b'a'; b[38] = b't'; b[39] = b'a';
    b[40] = 192; // data_size
    b
};

const TEST_ADS: [u8; ADS_HEADER_SIZE + 64] = {
    let mut b = [0u8; ADS_HEADER_SIZE + 64];
    b[0] = b'S'; b[1] = b'S'; b[2] = b'h'; b[3] = b'd';
    b[4] = 24;   // header body size
    b[8] = 0x10; // PS2 4-bit ADPCM
    // 48000 Hz LE
    b[12] = 0x80; b[13] = 0xBB;
    b[16] = 2;   // stereo
    b[20] = 32;  // interleave = 32 bytes (2 ADPCM blocks per ch)
    b[32] = b'S'; b[33] = b'S'; b[34] = b'b'; b[35] = b'd';
    b[36] = 64;  // data_size = 2 * 32
    b
};

#[test]
fn ps2_sound_facade_handles_sfx_vag_and_wav_stream_on_host() {
    Sound::init().expect("host sound init ok");
    Sound::set_volume(85).expect("set volume ok");

    let mut vag = [0u8; 64];
    vag[0..4].copy_from_slice(&MAGIC_VAGP);
    vag[4..8].copy_from_slice(&3u32.to_be_bytes());
    vag[12..16].copy_from_slice(&16u32.to_be_bytes());
    vag[16..20].copy_from_slice(&48_000u32.to_be_bytes());

    let sfx = Sfx::load_vag_bytes(1, &vag).expect("parse vag");
    assert_eq!(sfx.meta().pitch, 0x1000);
    sfx.play(-1, 90, -25).expect("play sfx");
    sfx.free();

    let header = WavHeader {
        sample_rate: 48_000,
        bits_per_sample: 16,
        channels: 2,
        data_offset: 44,
        data_size: 48_000 * 4 * 2, // 2.0 seconds
    };
    let mut stream = Stream::<64>::from_wav_header(header, true);
    assert!((stream.duration_secs() - 2.0).abs() < 0.001);
    stream.seek_secs(1.0);
    assert!((stream.position_secs() - 1.0).abs() < 0.001);
    stream.play();
    assert!(stream.is_playing());
    stream.stop();
    assert!(!stream.is_playing());
}

#[test]
fn adpcm_stream_and_music_facade_work_for_wav_and_ads() {
    let hdr = AdpcmHeader::parse(&TEST_ADS).expect("parse ads header");
    assert_eq!(hdr.sample_rate, 48_000);
    assert_eq!(hdr.channels, 2);
    assert_eq!(hdr.interleave, 32);

    let mut reader = SliceReader::new(&TEST_ADS);
    let mut adpcm = AdpcmStream::<512>::from_header(hdr, false);
    adpcm.play();
    let pcm = adpcm
        .pull_next_pcm_chunk(&mut reader, 512)
        .expect("decode ads chunk");
    // 2 ADPCM blocks per channel * 28 samples * 2 ch * 2 bytes = 224 bytes
    assert_eq!(pcm.len(), 224);

    Music::play_wav_bytes(&TEST_WAV, true).expect("music play wav");
    assert!(Music::is_playing());
    Music::set_volume(0.6);
    assert!((Music::volume() - 0.6).abs() < 0.01);
    Music::pause();
    assert!(!Music::is_playing());
    Music::resume();
    assert!(Music::is_playing());
    Music::stop();
    assert!(!Music::is_playing());

    Music::play_adpcm_bytes(&TEST_ADS, false).expect("music play ads");
    assert!(Music::is_playing());
    assert!(Music::duration_secs() > 0.0);
    Music::stop();
}
