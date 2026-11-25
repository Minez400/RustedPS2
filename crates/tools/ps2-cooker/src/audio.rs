//! Pure-Rust Sony PlayStation 2 SPU2 4-bit ADPCM (`.vag`) encoder, decoder, and WAV loader.
//! Predictor filter coefficients verified against SPU/SPU2 hardware documentation:
//! `[(0, 0), (60, 0), (115, -52), (98, -55), (122, -60)]` (fixed-point `/ 64`).

use std::path::Path;

use ps2_formats::{MAGIC_VAGP, VAG_BLOCK_BYTES, VAG_HEADER_SIZE, VAG_SAMPLES_PER_BLOCK};

const SPU_FILTERS: [(i32, i32); 5] = [(0, 0), (60, 0), (115, -52), (98, -55), (122, -60)];

const FLAG_NORMAL: u8 = 0x00;
const FLAG_LOOP_REGION: u8 = 0x02;
const FLAG_LOOP_END: u8 = 0x03;
const FLAG_LOOP_START: u8 = 0x06;
const FLAG_END_SILENT: u8 = 0x07;

#[inline]
fn decode_sample(nibble: i32, shift: u8, f0: i32, f1: i32, old: i32, older: i32) -> i32 {
    let shift_clamped = shift.min(12) as i32;
    let delta = (nibble << 12) >> shift_clamped;
    let pred = (old * f0 + older * f1 + 32) >> 6;
    (delta + pred).clamp(-32768, 32767)
}

/// Closed-loop optimal search over all 5 SPU2 filters and 13 shifts (`0..=12`) for one 28-sample block.
fn encode_block(
    samples: &[i16; VAG_SAMPLES_PER_BLOCK],
    flags: u8,
    state_old: &mut i32,
    state_older: &mut i32,
) -> [u8; VAG_BLOCK_BYTES] {
    let mut best_err = u64::MAX;
    let mut best_filter = 0u8;
    let mut best_shift = 0u8;
    let mut best_nibbles = [0i32; VAG_SAMPLES_PER_BLOCK];
    let mut best_old = *state_old;
    let mut best_older = *state_older;

    for (filter_idx, &(f0, f1)) in SPU_FILTERS.iter().enumerate() {
        for shift in 0u8..=12u8 {
            let mut old = *state_old;
            let mut older = *state_older;
            let mut err: u64 = 0;
            let mut nibbles = [0i32; VAG_SAMPLES_PER_BLOCK];
            let step_scale = 1i32 << (12 - shift);

            for (i, &target) in samples.iter().enumerate() {
                let pred = (old * f0 + older * f1 + 32) >> 6;
                let diff = (target as i32) - pred;
                // Round to nearest 4-bit signed nibble [-8, 7]
                let rounded = if diff >= 0 {
                    (diff + (step_scale >> 1)) / step_scale
                } else {
                    (diff - (step_scale >> 1)) / step_scale
                };
                let nib = rounded.clamp(-8, 7);
                let recon = decode_sample(nib, shift, f0, f1, old, older);
                let delta_err = (target as i32 - recon) as i64;
                err = err.saturating_add((delta_err * delta_err) as u64);

                nibbles[i] = nib;
                older = old;
                old = recon;
                if err >= best_err {
                    break;
                }
            }

            if err < best_err {
                best_err = err;
                best_filter = filter_idx as u8;
                best_shift = shift;
                best_nibbles = nibbles;
                best_old = old;
                best_older = older;
            }
        }
    }

    *state_old = best_old;
    *state_older = best_older;

    let mut block = [0u8; VAG_BLOCK_BYTES];
    block[0] = (best_filter << 4) | (best_shift & 0x0F);
    block[1] = flags;
    for pair in 0..14 {
        let lo = (best_nibbles[pair * 2] & 0x0F) as u8;
        let hi = (best_nibbles[pair * 2 + 1] & 0x0F) as u8;
        block[2 + pair] = lo | (hi << 4);
    }
    block
}

/// Encodes mono 16-bit PCM samples into a complete PlayStation 2 `.vag` file (48-byte big-endian
/// `"VAGp"` header + 16-byte SPU2 ADPCM blocks).
pub fn encode_pcm16_to_vag(pcm: &[i16], sample_rate: u32, name: &str, looping: bool) -> Vec<u8> {
    let audio_blocks = pcm.len().div_ceil(VAG_SAMPLES_PER_BLOCK).max(1);
    let total_blocks = if looping { audio_blocks } else { audio_blocks + 1 };
    let data_size = (total_blocks * VAG_BLOCK_BYTES) as u32;

    let mut out = Vec::with_capacity(VAG_HEADER_SIZE + data_size as usize);
    // 48-byte big-endian Sony VAGp header
    out.extend_from_slice(&MAGIC_VAGP);
    out.extend_from_slice(&3u32.to_be_bytes()); // version 3
    out.extend_from_slice(&0u32.to_be_bytes()); // reserved
    out.extend_from_slice(&data_size.to_be_bytes());
    out.extend_from_slice(&sample_rate.to_be_bytes());
    out.extend_from_slice(&[0u8; 12]); // reserved
    let mut title = [0u8; 16];
    let name_bytes = name.as_bytes();
    let copy_len = name_bytes.len().min(15);
    title[..copy_len].copy_from_slice(&name_bytes[..copy_len]);
    out.extend_from_slice(&title);

    let mut old = 0i32;
    let mut older = 0i32;

    for blk_idx in 0..audio_blocks {
        let mut chunk = [0i16; VAG_SAMPLES_PER_BLOCK];
        let start = blk_idx * VAG_SAMPLES_PER_BLOCK;
        let end = (start + VAG_SAMPLES_PER_BLOCK).min(pcm.len());
        if start < end {
            chunk[..end - start].copy_from_slice(&pcm[start..end]);
        }

        let flags = if looping {
            if audio_blocks == 1 {
                FLAG_LOOP_START | 0x01
            } else if blk_idx == 0 {
                FLAG_LOOP_START
            } else if blk_idx + 1 == audio_blocks {
                FLAG_LOOP_END
            } else {
                FLAG_LOOP_REGION
            }
        } else {
            FLAG_NORMAL
        };

        let encoded = encode_block(&chunk, flags, &mut old, &mut older);
        out.extend_from_slice(&encoded);
    }

    if !looping {
        let mut end_block = [0u8; VAG_BLOCK_BYTES];
        end_block[1] = FLAG_END_SILENT;
        out.extend_from_slice(&end_block);
    }

    out
}

/// Decodes a PlayStation 2 `.vag` file back into `(sample_rate, mono_pcm16)` using exact SPU2 math.
pub fn decode_vag_to_pcm16(vag: &[u8]) -> Result<(u32, Vec<i16>), String> {
    if vag.len() < VAG_HEADER_SIZE || vag[0..4] != MAGIC_VAGP {
        return Err("invalid VAGp header".into());
    }
    let data_size = u32::from_be_bytes([vag[12], vag[13], vag[14], vag[15]]) as usize;
    let sample_rate = u32::from_be_bytes([vag[16], vag[17], vag[18], vag[19]]);
    let payload = vag
        .get(VAG_HEADER_SIZE..VAG_HEADER_SIZE + data_size)
        .ok_or_else(|| "truncated VAG payload".to_string())?;

    let mut pcm = Vec::with_capacity((payload.len() / VAG_BLOCK_BYTES) * VAG_SAMPLES_PER_BLOCK);
    let mut old = 0i32;
    let mut older = 0i32;

    for block in payload.as_chunks::<VAG_BLOCK_BYTES>().0 {
        let shift = block[0] & 0x0F;
        let filter_idx = ((block[0] >> 4) & 0x0F) as usize;
        let flags = block[1];
        if flags == FLAG_END_SILENT {
            break;
        }
        let (f0, f1) = SPU_FILTERS.get(filter_idx).copied().unwrap_or((0, 0));

        for &byte in &block[2..16] {
            for raw_nib in [byte & 0x0F, (byte >> 4) & 0x0F] {
                let signed_nib = if (raw_nib & 0x08) != 0 {
                    (raw_nib as i32) - 16
                } else {
                    raw_nib as i32
                };
                let sample = decode_sample(signed_nib, shift, f0, f1, old, older);
                pcm.push(sample as i16);
                older = old;
                old = sample;
            }
        }
    }

    Ok((sample_rate, pcm))
}

/// Loads a 16-bit PCM `.wav` file (auto-downmixing stereo to mono) and cooks it into `.vag`.
pub fn cook_wav_file_to_vag(path: &Path, looping: bool) -> Result<Vec<u8>, String> {
    let mut reader = hound::WavReader::open(path)
        .map_err(|e| format!("failed to open WAV '{}': {e}", path.display()))?;
    let spec = reader.spec();
    if spec.sample_format != hound::SampleFormat::Int || spec.bits_per_sample != 16 {
        return Err(format!(
            "WAV '{}' must be 16-bit signed PCM (found {:?} {}-bit)",
            path.display(),
            spec.sample_format,
            spec.bits_per_sample
        ));
    }

    let raw_samples: Vec<i16> = reader
        .samples::<i16>()
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("failed reading WAV samples: {e}"))?;

    let mono: Vec<i16> = if spec.channels <= 1 {
        raw_samples
    } else {
        let ch = spec.channels as usize;
        raw_samples
            .chunks_exact(ch)
            .map(|frame| {
                let sum: i32 = frame.iter().map(|&s| s as i32).sum();
                (sum / (ch as i32)) as i16
            })
            .collect()
    };

    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("SOUND");
    Ok(encode_pcm16_to_vag(&mono, spec.sample_rate, stem, looping))
}
