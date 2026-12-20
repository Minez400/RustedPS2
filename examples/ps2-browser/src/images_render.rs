//! Progressive 1-image/frame network/local fetcher and viewport-clipped inline image renderer.

use ps2::draw::Draw;
use ps2::net::{resolve_relative_url, Http};
use ps2::prelude::*;

use crate::browser::{BrowserState, TabState};
use crate::browser_errors::build_proxied_url;
use crate::images::{ImagePool, ImageStatus};
use crate::ui::clip_prefix_utf8;
use crate::ui_layout::{HitTarget, CHROME_H, LINE_HEIGHT};

/// Computes document rows required to display an image of height `px_h` without overlapping text.
#[inline]
pub const fn rows_for_image_height(px_h: u16) -> u8 {
    let lh = LINE_HEIGHT as u32;
    let rows = (px_h as u32 + 10).div_ceil(lh);
    if rows < 1 {
        1
    } else if rows > 20 {
        20
    } else {
        rows as u8
    }
}

/// Fetches and uploads at most ONE queued image for `tab`, keeping the main UI responsive at 60 FPS.
/// Returns `true` if work was performed on this frame.
pub fn pump_next_page_image(
    pool: &mut ImagePool,
    tab: &mut TabState,
    tab_slot: usize,
    net_buf: &mut [u8],
    net_online: bool,
    proxy_base: &str,
) -> bool {
    if !pool.is_busy_for(tab_slot) {
        return false;
    }
    let img_idx = pool.next_to_load;
    pool.next_to_load += 1;
    if img_idx >= tab.doc.image_count {
        return false;
    }

    let mut base_copy = [0u8; 192];
    let base_len = if tab.doc.base_href_len > 0 {
        let bl = tab.doc.base_href_len as usize;
        base_copy[..bl].copy_from_slice(&tab.doc.base_href[..bl]);
        bl
    } else {
        let bl = tab.url_len;
        base_copy[..bl].copy_from_slice(&tab.url[..bl]);
        bl
    };
    let base_url = core::str::from_utf8(&base_copy[..base_len]).unwrap_or("");

    let mut src_copy = [0u8; 160];
    let slen = tab.doc.images[img_idx].src_len as usize;
    src_copy[..slen].copy_from_slice(&tab.doc.images[img_idx].src[..slen]);
    let src = core::str::from_utf8(&src_copy[..slen]).unwrap_or("");

    if src.starts_with("data:") {
        pool.entries[img_idx] = ImageStatus::Failed("data URI");
        return true;
    }
    let mut resolved_buf = [0u8; 256];
    let Some(img_url) = resolve_relative_url(base_url, src, &mut resolved_buf) else {
        pool.entries[img_idx] = ImageStatus::Failed("URL");
        return true;
    };

    let res = if starts_with_icase(img_url, "http://") || starts_with_icase(img_url, "https://") {
        if !net_online {
            Err("offline")
        } else {
            let mut proxied_buf = [0u8; 384];
            let fetch_u = build_proxied_url(proxy_base, img_url, &mut proxied_buf).unwrap_or(img_url);
            let img_resp = match Http::get(fetch_u, net_buf) {
                Err(_) if fetch_u != img_url => Http::get(img_url, net_buf),
                other => other,
            };
            match img_resp {
                Ok(r) if r.status == 200 && !r.body.is_empty() => {
                    pool.decode_and_upload(img_idx, r.body)
                }
                Ok(_) => Err("HTTP"),
                Err(_) => Err("rede"),
            }
        }
    } else if let Some(local_path) = strip_prefix_icase(img_url, "file://") {
        match read_local_image_bytes(local_path, net_buf) {
            Ok(n) if n > 0 => pool.decode_and_upload(img_idx, &net_buf[..n]),
            _ => Err("arquivo"),
        }
    } else {
        Err("esquema")
    };

    match res {
        Ok((_, fit_h, _, _)) => {
            tab.doc.set_image_row_span(img_idx, rows_for_image_height(fit_h));
        }
        Err(reason) => {
            pool.entries[img_idx] = ImageStatus::Failed(reason);
        }
    }
    true
}

/// Renders all inline images inside the document viewport with exact vertical scroll clipping.
pub fn draw_document_images(
    st: &BrowserState,
    hover: HitTarget,
    vp_x: f32,
    vp_y: f32,
    vp_w: f32,
    vp_h: f32,
) {
    let active_slot = st.active_slot();
    let tab = st.active();
    if tab.doc.image_count == 0 {
        return;
    }

    let light = st.light_page_theme;
    let content_top = vp_y + 20.0;
    let content_bottom = vp_y + vp_h;
    let pool_matches = st.images.owner_tab_slot == Some(active_slot);
    let border_col = if light { rgb(188, 200, 220) } else { rgb(56, 78, 114) };
    let ph_bg = if light { rgb(232, 238, 248) } else { rgb(24, 34, 54) };
    let ph_txt = if light { rgb(64, 82, 108) } else { rgb(176, 198, 226) };

    for img_idx in 0..tab.doc.image_count {
        let img = &tab.doc.images[img_idx];
        let rel_row = (img.line_idx as i32) - (tab.scroll as i32);
        let block_top = CHROME_H + 22.0 + (rel_row as f32) * LINE_HEIGHT;
        let link_active = img.link_idx.is_some_and(|lk| {
            let id = lk as usize;
            hover == HitTarget::DocLink(id) || id == tab.selected_link
        });

        let entry = if pool_matches {
            st.images.entries[img_idx]
        } else {
            ImageStatus::Empty
        };

        if let ImageStatus::Loaded { tex, tex_w, tex_h } = entry {
            let draw_w = f32::from(tex_w);
            let draw_h = f32::from(tex_h);
            let draw_top = block_top + 4.0;
            let draw_bottom = draw_top + draw_h;
            if draw_bottom <= content_top || draw_top >= content_bottom {
                continue;
            }
            let vis_top = draw_top.max(content_top);
            let vis_bottom = draw_bottom.min(content_bottom);
            let clip_top = (vis_top - draw_top).max(0.0) as u16;
            let clip_bot = ((draw_bottom - vis_bottom).max(0.0) + 0.999) as u16;
            let v0 = clip_top.min(tex_h);
            let v1 = tex_h.saturating_sub(clip_bot);
            if v1 <= v0 {
                continue;
            }
            let vis_h = f32::from(v1 - v0);
            let img_x = if tex_w >= 96 {
                vp_x + 16.0 + ((vp_w - 42.0 - draw_w) * 0.5).max(0.0)
            } else {
                vp_x + 18.0
            };

            let frame_col = if link_active { rgb(36, 136, 245) } else { border_col };
            let frame_t = if link_active { 2.0 } else { 1.0 };
            let fy0 = (vis_top - frame_t).max(content_top);
            let fy1 = (vis_top + vis_h + frame_t).min(content_bottom);
            if fy1 > fy0 {
                Draw::rect_outline(
                    img_x - frame_t,
                    fy0,
                    draw_w + frame_t * 2.0,
                    fy1 - fy0,
                    frame_t,
                    frame_col,
                );
            }
            draw_sprite_ex(
                tex,
                SpriteParams::at(img_x, vis_top)
                    .size(draw_w, vis_h)
                    .uv(0, v0, tex_w, v1),
            );
            continue;
        }

        if block_top >= content_top && block_top + LINE_HEIGHT <= content_bottom + 2.0 {
            let line = &tab.doc.lines[img.line_idx as usize];
            let label = clip_prefix_utf8(line.as_str(), 44);
            let reason = match entry {
                ImageStatus::Failed(r) => r,
                ImageStatus::Empty if pool_matches && img_idx >= st.images.next_to_load => "...",
                _ => "",
            };
            let extra = if reason.is_empty() { 0 } else { reason.len() + 3 };
            let pw = (((label.chars().count() + extra) as f32) * 6.0 + 16.0).min(vp_w - 46.0);
            let px = vp_x + 16.0;
            Draw::rect(px, block_top, pw, LINE_HEIGHT - 2.0, ph_bg);
            Draw::rect_outline(
                px,
                block_top,
                pw,
                LINE_HEIGHT - 2.0,
                1.0,
                if link_active { rgb(36, 136, 245) } else { border_col },
            );
            if reason.is_empty() {
                text!(px + 6.0, block_top + 3.0, ph_txt, "{}", label);
            } else {
                text!(px + 6.0, block_top + 3.0, ph_txt, "{} ({})", label, reason);
            }
        }
    }
}

fn read_local_image_bytes(path: &str, out: &mut [u8]) -> Result<usize, ()> {
    #[cfg(target_arch = "mips")]
    {
        use ps2::fs::{OpenFlags, VfsReadSeek};
        let mut f = ps2::fs::Fs::open(path, OpenFlags::RDONLY).map_err(|_| ())?;
        let mut got = 0usize;
        while got < out.len() {
            match f.read(&mut out[got..]) {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(_) => return Err(()),
            }
        }
        Ok(got)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = (path, out);
        Err(())
    }
}

fn starts_with_icase(s: &str, prefix: &str) -> bool {
    s.len() >= prefix.len() && s.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
}

fn strip_prefix_icase<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if starts_with_icase(s, prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}
