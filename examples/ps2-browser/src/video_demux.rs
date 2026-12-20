//! Audio-first, zero-drop `R2VS` packet demuxer for smooth 15 FPS video + continuous SPU2 audio.

use crate::video_audio::VideoAudioEngine;

pub struct R2vsDemuxResult {
    /// `(offset, length)` of the single JPEG payload selected for decoding on this tick, if any.
    pub video_slice: Option<(usize, usize)>,
    /// Number of bytes consumed from the front of `rx_buf`.
    pub consumed: usize,
    /// Set when an explicit `kind == 0` EOF marker was reached.
    pub hit_eof: bool,
    /// Set when a malformed packet header exceeds the receive buffer capacity.
    pub overflow_err: bool,
}

/// Scans `rx_buf[..rx_len]` in two fast passes:
/// 1. Feeds EVERY complete PCM audio packet (`kind == 2`) immediately to SPU2 and marks it `0xFE`
///    so audio is never stalled behind queued JPEG frames.
/// 2. Advances `consumed` up to one complete video frame (`kind == 1`), skipping stale frames only
///    when `>= 4` video frames are backed up (>250 ms lag).
pub fn demux_r2vs_rx_buf(
    rx_buf: &mut [u8],
    rx_len: usize,
    max_rx_buf: usize,
    audio: &mut VideoAudioEngine,
) -> R2vsDemuxResult {
    let mut scan = 0usize;
    let mut queued_videos = 0usize;
    while rx_len.saturating_sub(scan) >= 8 {
        let kind = rx_buf[scan];
        let payload_len = u32::from_le_bytes([
            rx_buf[scan + 4],
            rx_buf[scan + 5],
            rx_buf[scan + 6],
            rx_buf[scan + 7],
        ]) as usize;
        if payload_len > max_rx_buf - 8 {
            return R2vsDemuxResult {
                video_slice: None,
                consumed: 0,
                hit_eof: true,
                overflow_err: true,
            };
        }
        if rx_len.saturating_sub(scan) < 8 + payload_len {
            break;
        }
        let p_start = scan + 8;
        let p_end = p_start + payload_len;
        if kind == 2 {
            audio.feed_pcm(&rx_buf[p_start..p_end]);
            rx_buf[scan] = 0xFE;
        } else if kind == 1 {
            queued_videos += 1;
        } else if kind == 0 {
            break;
        }
        scan = p_end;
    }

    let skip_excess = queued_videos.saturating_sub(3);
    let mut skipped = 0usize;
    let mut pos = 0usize;
    let mut video_slice: Option<(usize, usize)> = None;
    let mut hit_eof = false;

    while rx_len.saturating_sub(pos) >= 8 {
        let kind = rx_buf[pos];
        let payload_len = u32::from_le_bytes([
            rx_buf[pos + 4],
            rx_buf[pos + 5],
            rx_buf[pos + 6],
            rx_buf[pos + 7],
        ]) as usize;
        if rx_len.saturating_sub(pos) < 8 + payload_len {
            break;
        }
        let p_start = pos + 8;
        let p_end = p_start + payload_len;

        if kind == 0 {
            pos = p_end;
            hit_eof = true;
            break;
        } else if kind == 0xFE {
            pos = p_end;
        } else if kind == 1 {
            if skipped < skip_excess {
                skipped += 1;
                pos = p_end;
                continue;
            }
            if video_slice.is_none() {
                video_slice = Some((p_start, payload_len));
                pos = p_end;
            }
            break;
        } else {
            pos = p_end;
        }
    }

    R2vsDemuxResult {
        video_slice,
        consumed: pos,
        hit_eof,
        overflow_err: false,
    }
}
