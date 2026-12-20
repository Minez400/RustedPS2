use ps2_engine::audio_stream::{AudioStream, WavHeader};
use ps2_io::fileio::SliceReader;

fn make_test_wav(sample_rate: u32, bits: u16, channels: u16, pcm: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let byte_rate = sample_rate * u32::from(channels) * u32::from(bits / 8);
    let block_align = channels * (bits / 8);
    let riff_size = 36 + pcm.len() as u32;
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    out.extend_from_slice(pcm);
    out
}

#[test]
fn wav_parser_and_streaming_audio_state_loop_and_chunk_cleanly() {
    let pcm: Vec<u8> = (0..64u8).collect();
    let wav = make_test_wav(44_100, 16, 2, &pcm);

    let info = WavHeader::parse(&wav).expect("valid PCM WAV");
    assert_eq!(info.sample_rate, 44_100);
    assert_eq!(info.bits_per_sample, 16);
    assert_eq!(info.channels, 2);
    assert_eq!(info.data_offset, 44);
    assert_eq!(info.data_size, 64);

    let mut reader = SliceReader::new(&wav);
    let mut stream = AudioStream::<32>::from_wav_header(info, true);
    assert!(!stream.is_playing());
    stream.play();
    assert!(stream.is_playing());

    // Stream first 24 bytes, then 32 (less than 40 left -> 32), then wrap across EOF to loop!
    let c1 = stream.pull_next_chunk(&mut reader, 24).expect("chunk 1");
    assert_eq!(c1, &pcm[0..24]);

    let c2 = stream.pull_next_chunk(&mut reader, 32).expect("chunk 2");
    assert_eq!(c2, &pcm[24..56]);

    let c3 = stream.pull_next_chunk(&mut reader, 16).expect("chunk 3 tail");
    assert_eq!(c3, &pcm[56..64]);

    // Next pull loops seamlessly back to byte 0!
    let c4 = stream.pull_next_chunk(&mut reader, 16).expect("chunk 4 looped");
    assert_eq!(c4, &pcm[0..16]);

    stream.pause();
    assert!(stream.pull_next_chunk(&mut reader, 16).unwrap().is_empty());

    // Frame alignment: requesting 7 bytes on 16-bit stereo (4B/frame) must return 4 bytes, never split a sample.
    stream.stop();
    stream.play();
    let aligned = stream.pull_next_chunk(&mut reader, 7).expect("aligned chunk");
    assert_eq!(aligned.len(), 4);
    assert_eq!(aligned, &pcm[0..4]);

    // Unsupported 24-bit WAV must be rejected by PS2 audsrv streaming parser.
    let wav24 = make_test_wav(44_100, 24, 2, &[0u8; 24]);
    assert!(WavHeader::parse(&wav24).is_err());
}
