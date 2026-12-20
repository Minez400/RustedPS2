use ps2_cooker::audio::{decode_vag_to_pcm16, encode_pcm16_to_vag};
use ps2_formats::{MAGIC_VAGP, VAG_BLOCK_BYTES, VAG_HEADER_SIZE};

#[test]
fn encodes_and_decodes_sony_spu2_vag_adpcm_with_high_snr_and_valid_header() {
    // Generate 440 Hz sine wave at 22050 Hz (10 blocks = 280 samples)
    let sample_rate = 22_050u32;
    let total_samples = 280usize;
    let pcm: Vec<i16> = (0..total_samples)
        .map(|i| {
            let t = (i as f32) / (sample_rate as f32);
            ((t * 440.0 * core::f32::consts::TAU).sin() * 20_000.0) as i16
        })
        .collect();

    let vag = encode_pcm16_to_vag(&pcm, sample_rate, "TEST_SINE", false);
    assert_eq!(&vag[0..4], &MAGIC_VAGP);
    // Big-endian sample rate at offset 0x10..0x14
    assert_eq!(u32::from_be_bytes([vag[16], vag[17], vag[18], vag[19]]), sample_rate);
    // 10 audio blocks + 1 silent end terminator block = 11 blocks (176 bytes payload)
    assert_eq!(vag.len(), VAG_HEADER_SIZE + 11 * VAG_BLOCK_BYTES);

    // Decode back using SPU2 5-filter predictor equations and verify SNR > 25 dB!
    let (decoded_rate, decoded_pcm) = decode_vag_to_pcm16(&vag).expect("decode valid vag");
    assert_eq!(decoded_rate, sample_rate);
    assert!(decoded_pcm.len() >= total_samples);

    let mut sig_energy = 0.0f64;
    let mut err_energy = 0.0f64;
    for i in 0..total_samples {
        let s = pcm[i] as f64;
        let e = s - (decoded_pcm[i] as f64);
        sig_energy += s * s;
        err_energy += e * e;
    }
    let snr_db = 10.0 * (sig_energy / err_energy.max(1.0)).log10();
    assert!(snr_db > 25.0, "expected ADPCM SNR > 25 dB, got {snr_db:.2} dB");
}

#[test]
fn looping_vag_sets_spu2_loop_start_and_loop_end_flags() {
    let pcm = vec![1000i16; 56]; // 2 blocks
    let vag = encode_pcm16_to_vag(&pcm, 44_100, "LOOP_SFX", true);
    let block0_flags = vag[VAG_HEADER_SIZE + 1];
    let block1_flags = vag[VAG_HEADER_SIZE + VAG_BLOCK_BYTES + 1];
    assert_eq!(block0_flags, 0x06, "first block in looping VAG sets loop-start + loop-region");
    assert_eq!(block1_flags, 0x03, "last block in looping VAG sets loop-end + loop-region");
}
