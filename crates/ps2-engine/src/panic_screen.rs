//! Standalone zero-heap, zero-`Ps2App` emergency PlayStation 2 Panic Screen (BSOD) formatter & GS renderer.
//!
//! Uses module-level static `Align16` buffers (safe under single-entry `DI` + `try_enter_panic()`) so
//! `render_emergency_panic_screen` consumes `< 1 KB` of `PANIC_STACK` even after a stack overflow,
//! DMAC Bus Error, or panic before `Ps2App::init()`.

use core::fmt::{Arguments, Write};

use ps2_formats::PixelStorageMode;
use ps2_gs::tex_regs::{
    encode_alpha, encode_clamp, encode_tex1, AlphaConfig, ClampMode, TexFilter,
};
use ps2_hal::gs_regs::{
    encode_frame, encode_scissor, encode_xyoffset, encode_zbuf, GsReg, GsTestConfig,
};
use ps2_hal::panic_ctx::{dmac_channel_name, exc_code_name, PanicKind, PanicSnapshot};

pub const PANIC_MAX_LINES: usize = 26;
pub const PANIC_MAX_COLS: usize = 76;

const ORIGIN_X: u16 = 2048 - 320;
const ORIGIN_Y: u16 = 2048 - 224;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanicLineTone {
    Alert,
    Heading,
    Body,
    Accent,
    Muted,
}

pub struct PanicReportLines {
    pub lines: [[u8; PANIC_MAX_COLS]; PANIC_MAX_LINES],
    pub lens: [u8; PANIC_MAX_LINES],
    pub tones: [PanicLineTone; PANIC_MAX_LINES],
    pub count: usize,
}

impl PanicReportLines {
    pub const fn empty() -> Self {
        Self {
            lines: [[0; PANIC_MAX_COLS]; PANIC_MAX_LINES],
            lens: [0; PANIC_MAX_LINES],
            tones: [PanicLineTone::Body; PANIC_MAX_LINES],
            count: 0,
        }
    }

    pub fn clear(&mut self) {
        self.count = 0;
    }

    #[inline]
    pub fn line_str(&self, idx: usize) -> &str {
        if idx >= self.count {
            return "";
        }
        let n = usize::from(self.lens[idx]).min(PANIC_MAX_COLS);
        core::str::from_utf8(&self.lines[idx][..n]).unwrap_or("")
    }

    fn push_fmt(&mut self, tone: PanicLineTone, args: Arguments<'_>) {
        if self.count >= PANIC_MAX_LINES {
            return;
        }
        let idx = self.count;
        let mut len = 0usize;
        let _ = Write::write_fmt(&mut LineBuf(&mut self.lines[idx], &mut len), args);
        self.lens[idx] = len as u8;
        self.tones[idx] = tone;
        self.count += 1;
    }

    fn push_blank(&mut self) {
        if self.count < PANIC_MAX_LINES {
            self.lens[self.count] = 0;
            self.tones[self.count] = PanicLineTone::Body;
            self.count += 1;
        }
    }

    fn push_wrapped(&mut self, tone: PanicLineTone, prefix: &str, text: &str, max_lines: usize) {
        if text.is_empty() {
            return;
        }
        let mut emitted = 0usize;
        for raw_line in text.split('\n') {
            let mut rest = raw_line.trim_end_matches('\r');
            if rest.is_empty() {
                continue;
            }
            while !rest.is_empty() && emitted < max_lines && self.count < PANIC_MAX_LINES {
                let pfx = if emitted == 0 { prefix } else { "  " };
                let avail = PANIC_MAX_COLS.saturating_sub(pfx.len()).max(8);
                let take = split_chunk_utf8(rest, avail);
                let (head, tail) = rest.split_at(take);
                self.push_fmt(tone, format_args!("{pfx}{}", head.trim()));
                rest = tail.trim_start();
                emitted += 1;
            }
            if emitted >= max_lines || self.count >= PANIC_MAX_LINES {
                break;
            }
        }
    }
}

struct LineBuf<'a>(&'a mut [u8], &'a mut usize);

impl Write for LineBuf<'_> {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let bytes = s.as_bytes();
        let avail = self.0.len().saturating_sub(*self.1);
        if avail == 0 {
            return Ok(());
        }
        let take = if bytes.len() <= avail {
            bytes.len()
        } else {
            let mut end = avail;
            while end > 0 && !s.is_char_boundary(end) {
                end -= 1;
            }
            end
        };
        self.0[*self.1..*self.1 + take].copy_from_slice(&bytes[..take]);
        *self.1 += take;
        Ok(())
    }
}

fn split_chunk_utf8(s: &str, max_bytes: usize) -> usize {
    if s.len() <= max_bytes {
        return s.len();
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    if let Some(sp) = s[..end].rfind(' ') {
        if sp >= end / 2 {
            return sp;
        }
    }
    end.max(1)
}

/// Returns the mandatory GS state setup register pairs for the standalone Panic Screen.
/// Explicitly masks Z-buffer writes (`ZMSK = true`) and enables `COLCLAMP = 1` so rendering works
/// reliably even after a cold GS reset (before `Ps2App::init()`) or mid-3D pass.
pub const fn panic_screen_setup_regs(tex0: u64) -> [(GsReg, u64); 12] {
    [
        (GsReg::Prmodecont, 1),
        (GsReg::Frame1, encode_frame(0, 10, PixelStorageMode::Psmct32, 0)),
        (GsReg::Zbuf1, encode_zbuf(0, PixelStorageMode::Psmz24, true)),
        (GsReg::Xyoffset1, encode_xyoffset(ORIGIN_X << 4, ORIGIN_Y << 4)),
        (GsReg::Scissor1, encode_scissor(0, 639, 0, 447)),
        (GsReg::Dthe, 0),
        (GsReg::Colclamp, 1),
        (GsReg::Test1, GsTestConfig::DEPTH_ALWAYS.encode()),
        (GsReg::Alpha1, encode_alpha(AlphaConfig::STANDARD_BLEND)),
        (GsReg::Tex0_1, tex0),
        (GsReg::Tex1_1, encode_tex1(TexFilter::Nearest)),
        (GsReg::Clamp1, encode_clamp(ClampMode::Clamp, ClampMode::Clamp)),
    ]
}

/// Populates `out` in place with bounded diagnostic lines (avoids a 2 KB return value on `PANIC_STACK`).
pub fn format_panic_report_into(snap: &PanicSnapshot, out: &mut PanicReportLines) {
    out.clear();
    out.push_fmt(PanicLineTone::Alert, format_args!("TIPO: {}", snap.kind.title()));

    match snap.kind {
        PanicKind::RustPanic => {
            if !snap.file_str().is_empty() {
                out.push_fmt(
                    PanicLineTone::Accent,
                    format_args!("LOCAL: {}:{}:{}", snap.file_str(), snap.line, snap.col),
                );
            }
            let msg = if snap.msg_str().is_empty() {
                "(sem mensagem)"
            } else {
                snap.msg_str()
            };
            out.push_wrapped(PanicLineTone::Body, "MSG: ", msg, 4);
        }
        PanicKind::CpuException => {
            out.push_fmt(
                PanicLineTone::Alert,
                format_args!("CAUSA: {} (EXCCODE={})", exc_code_name(snap.exc_code), snap.exc_code),
            );
            out.push_fmt(
                PanicLineTone::Accent,
                format_args!("EPC: 0x{:08X}   BADVADDR: 0x{:08X}", snap.epc, snap.badvaddr),
            );
            out.push_fmt(
                PanicLineTone::Body,
                format_args!("CAUSE: 0x{:08X}  STATUS: 0x{:08X}", snap.cause, snap.status),
            );
        }
        PanicKind::DmacBusError => {
            out.push_fmt(
                PanicLineTone::Alert,
                format_args!(
                    "CANAL: {} (CH={})   D_STAT: 0x{:08X}",
                    dmac_channel_name(snap.fault_ch_idx),
                    snap.fault_ch_idx,
                    snap.d_stat
                ),
            );
            out.push_fmt(
                PanicLineTone::Accent,
                format_args!(
                    "MADR: 0x{:08X}  TADR: 0x{:08X}  QWC: 0x{:04X}",
                    snap.fault_ch_madr,
                    snap.fault_ch_tadr,
                    snap.fault_ch_qwc & 0xFFFF
                ),
            );
            out.push_fmt(
                PanicLineTone::Body,
                format_args!("CHCR: 0x{:08X}  D_CTRL: 0x{:08X}", snap.fault_ch_chcr, snap.d_ctrl),
            );
            if !snap.msg_str().is_empty() {
                out.push_wrapped(PanicLineTone::Body, "DETALHE: ", snap.msg_str(), 2);
            }
        }
        PanicKind::FatalError => {
            if !snap.file_str().is_empty() {
                out.push_fmt(PanicLineTone::Accent, format_args!("ORIGEM: {}", snap.file_str()));
            }
            if !snap.msg_str().is_empty() {
                out.push_wrapped(PanicLineTone::Body, "ERRO: ", snap.msg_str(), 4);
            }
        }
    }

    out.push_blank();
    out.push_fmt(PanicLineTone::Heading, format_args!("REGISTRADORES EE (R5900):"));
    let g = &snap.gprs;
    out.push_fmt(
        PanicLineTone::Accent,
        format_args!("RA: {:08X}  SP: {:08X}  GP: {:08X}  FP: {:08X}", g[31], g[29], g[28], g[30]),
    );
    out.push_fmt(
        PanicLineTone::Body,
        format_args!("V0: {:08X}  V1: {:08X}  A0: {:08X}  A1: {:08X}", g[2], g[3], g[4], g[5]),
    );
    out.push_fmt(
        PanicLineTone::Body,
        format_args!("A2: {:08X}  A3: {:08X}  T0: {:08X}  T1: {:08X}", g[6], g[7], g[8], g[9]),
    );
    out.push_fmt(
        PanicLineTone::Body,
        format_args!("T2: {:08X}  T3: {:08X}  S0: {:08X}  S1: {:08X}", g[10], g[11], g[16], g[17]),
    );
    out.push_fmt(
        PanicLineTone::Body,
        format_args!("S2: {:08X}  S3: {:08X}  S4: {:08X}  S5: {:08X}", g[18], g[19], g[20], g[21]),
    );
    out.push_blank();
    out.push_fmt(
        PanicLineTone::Muted,
        format_args!("DICA: USE llvm-objdump / addr2line COM EPC OU RA PARA LOCALIZAR O ERRO."),
    );
    out.push_fmt(
        PanicLineTone::Muted,
        format_args!("REINICIE O CONSOLE OU PRESSIONE RESET NO EMULADOR."),
    );
}

/// Convenience wrapper for host tests returning a [`PanicReportLines`] by value.
pub fn format_panic_report(snap: &PanicSnapshot) -> PanicReportLines {
    let mut out = PanicReportLines::empty();
    format_panic_report_into(snap, &mut out);
    out
}

#[cfg(target_arch = "mips")]
mod mips_renderer {
    use ps2_dma::chain::DmaChainBuilder;
    use ps2_formats::{Align16, PixelStorageMode, Qword, Rgba32};
    use ps2_gs::tex_regs::{append_vram_upload_chain, Tex0Config, TexFunction, VramUploadDesc};
    use ps2_hal::critical::{CriticalCell, OnceStatic};
    use ps2_hal::gif::GifTag;
    use ps2_hal::gs_regs::{coord_to_gs_fixed4, encode_xyz2, GsPrimConfig, GsPrimType, GsReg};
    use ps2_hal::mmio::to_dma_phys_addr;
    use ps2_hal::panic_ctx::PanicSnapshot;

    use super::{
        format_panic_report_into, panic_screen_setup_regs, PanicLineTone, PanicReportLines,
        ORIGIN_X, ORIGIN_Y,
    };
    use crate::font::{
        char_uv_rect, glyph_slot_pixel, BUILTIN_GLYPH_COUNT, FONT_ATLAS_H, FONT_ATLAS_W,
        FONT_CELL_H, FONT_CELL_W, FONT_COLS,
    };
    use crate::ui::encode_uv;

    const ORIGIN_X_F: f32 = ORIGIN_X as f32;
    const ORIGIN_Y_F: f32 = ORIGIN_Y as f32;
    const FONT_TBP: u16 = 150 * 32; // Page 150 (above 640x448 PSMCT32 FB0 = 140 pages)
    const CLUT_CBP: u16 = 152 * 32; // Page 152

    struct PanicScratch {
        font_px: Align16<[u8; (FONT_ATLAS_W * FONT_ATLAS_H) / 2]>,
        clut: Align16<[u32; 16]>,
        up_buf: Align16<[Qword; 32]>,
        dma_hdr: Align16<[Qword; 8]>,
        gif_buf: Align16<[Qword; 256]>,
        report: PanicReportLines,
    }

    impl PanicScratch {
        const fn new() -> Self {
            Self {
                font_px: Align16::new([0; (FONT_ATLAS_W * FONT_ATLAS_H) / 2]),
                clut: Align16::new([0; 16]),
                up_buf: Align16::new([Qword::ZERO; 32]),
                dma_hdr: Align16::new([Qword::ZERO; 8]),
                gif_buf: Align16::new([Qword::ZERO; 256]),
                report: PanicReportLines::empty(),
            }
        }
    }

    static PANIC_RENDER_ENTERED: CriticalCell<bool> = CriticalCell::new(false);
    static PANIC_SCRATCH: OnceStatic<PanicScratch> = OnceStatic::new(PanicScratch::new());

    struct EmergencyBatch<'a> {
        buf: &'a mut [Qword; 256],
        dma_hdr: &'a mut [Qword; 8],
        len: usize,
    }

    impl EmergencyBatch<'_> {
        fn flush(&mut self) {
            if self.len == 0 {
                return;
            }
            let n = self.len;
            let mut ch = DmaChainBuilder::new(self.dma_hdr);
            let _ = ch.begin_cnt();
            let _ = ch.push_qword(GifTag::packed_ad(n as u16, true).as_qword());
            let _ = ch.end_cnt();
            let _ = ch.push_ref(to_dma_phys_addr(self.buf.as_ptr() as usize), n as u16, false);
            if let Ok(fin) = ch.finish_end() {
                ps2_dma::sender::hw::send_gif_chain(fin);
                ps2_dma::sender::hw::sync_all_graphics_dma();
            }
            self.len = 0;
        }

        fn ad(&mut self, reg: GsReg, val: u64) {
            if self.len >= self.buf.len() {
                self.flush();
            }
            self.buf[self.len] = Qword::from_u64_pair(val, reg as u64);
            self.len += 1;
        }

        fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, col: Rgba32) {
            if self.len + 4 > self.buf.len() {
                self.flush();
            }
            self.ad(GsReg::Prim, GsPrimConfig::flat(GsPrimType::Sprite).encode());
            self.ad(GsReg::Rgbaq, col.to_gs_rgbaq(1.0));
            self.ad(
                GsReg::Xyz2,
                encode_xyz2(coord_to_gs_fixed4(x, ORIGIN_X_F), coord_to_gs_fixed4(y, ORIGIN_Y_F), 0),
            );
            self.ad(
                GsReg::Xyz2,
                encode_xyz2(
                    coord_to_gs_fixed4(x + w, ORIGIN_X_F),
                    coord_to_gs_fixed4(y + h, ORIGIN_Y_F),
                    0,
                ),
            );
        }

        fn text(&mut self, mut x: f32, y: f32, scale: f32, col: Rgba32, s: &str) {
            let spr = GsPrimConfig {
                textured: true,
                use_uv: true,
                alpha_blend: true,
                ..GsPrimConfig::flat(GsPrimType::Sprite)
            }
            .encode();
            let cw = (FONT_CELL_W as f32) * scale;
            let ch = (FONT_CELL_H as f32) * scale;
            let adv = 7.0 * scale;
            // GS Modulate computes `(tex * vtx) >> 7`, so halving `0..=255` preserves exact RGB hues.
            let mod_col = Rgba32::new(col.r >> 1, col.g >> 1, col.b >> 1, col.a);
            for ch_val in s.chars() {
                if ch_val != ' ' {
                    if self.len + 6 > self.buf.len() {
                        self.flush();
                    }
                    let (u0, v0, u1, v1) = char_uv_rect(ch_val);
                    self.ad(GsReg::Prim, spr);
                    self.ad(GsReg::Rgbaq, mod_col.to_gs_rgbaq(1.0));
                    self.ad(GsReg::Uv, encode_uv(u0, v0));
                    self.ad(
                        GsReg::Xyz2,
                        encode_xyz2(
                            coord_to_gs_fixed4(x, ORIGIN_X_F),
                            coord_to_gs_fixed4(y, ORIGIN_Y_F),
                            0,
                        ),
                    );
                    self.ad(GsReg::Uv, encode_uv(u1, v1));
                    self.ad(
                        GsReg::Xyz2,
                        encode_xyz2(
                            coord_to_gs_fixed4(x + cw, ORIGIN_X_F),
                            coord_to_gs_fixed4(y + ch, ORIGIN_Y_F),
                            0,
                        ),
                    );
                }
                x += adv;
            }
        }
    }

    pub fn render(snap: &PanicSnapshot) -> ! {
        ps2_hal::syscall::disable_interrupts();
        if PANIC_RENDER_ENTERED.replace(true) {
            ps2_hal::critical::halt_forever();
        }
        let Some(scratch) = PANIC_SCRATCH.take() else {
            ps2_hal::critical::halt_forever();
        };
        // Quiesce ALL 10 EE DMAC channels (including faulting SIF0/SIF1/VIF0/IPU/SPR) BEFORE enabling DMAC.
        ps2_hal::dmac::hw::quiesce_all_channels();
        ps2_hal::dmac::hw::enable_dmac();
        ps2_hal::gs_priv::hw::init_ntsc_640x448();

        let font_px = scratch.font_px.get_mut();
        font_px.fill(0);
        let mut g = 0usize;
        while g < BUILTIN_GLYPH_COUNT {
            let cx = (g % FONT_COLS) * FONT_CELL_W;
            let cy = (g / FONT_COLS) * FONT_CELL_H;
            let mut r = 0usize;
            while r < 7 {
                let mut c = 0usize;
                while c < 5 {
                    if glyph_slot_pixel(g, c, r) {
                        let px = cx + c;
                        let py = cy + r;
                        font_px[(py * FONT_ATLAS_W + px) / 2] |= 1u8 << ((px & 1) * 4);
                    }
                    c += 1;
                }
                r += 1;
            }
            g += 1;
        }

        let clut = scratch.clut.get_mut();
        clut.fill(0);
        clut[1] = 0x80FF_FFFF;

        let up_buf = scratch.up_buf.get_mut();
        {
            let mut up = DmaChainBuilder::new(up_buf);
            let _ = append_vram_upload_chain(
                &mut up,
                VramUploadDesc {
                    dst_tbp: FONT_TBP,
                    dst_tbw: 2,
                    dst_psm: PixelStorageMode::Psmt4,
                    width: FONT_ATLAS_W as u16,
                    height: FONT_ATLAS_H as u16,
                    src_phys_addr: to_dma_phys_addr(font_px.as_ptr() as usize),
                    src_qwc: (font_px.len() / 16) as u32,
                },
            );
            let _ = append_vram_upload_chain(
                &mut up,
                VramUploadDesc {
                    dst_tbp: CLUT_CBP,
                    dst_tbw: 1,
                    dst_psm: PixelStorageMode::Psmct32,
                    width: 8,
                    height: 2,
                    src_phys_addr: to_dma_phys_addr(clut.as_ptr() as usize),
                    src_qwc: 4,
                },
            );
            if let Ok(fin) = up.finish_end() {
                ps2_dma::sender::hw::send_gif_chain(fin);
                ps2_dma::sender::hw::sync_all_graphics_dma();
            }
        }

        let tex0 = Tex0Config {
            tbp0: FONT_TBP,
            tbw: 2,
            psm: PixelStorageMode::Psmt4,
            tw: 7,
            th: 6,
            use_alpha: true,
            tfx: TexFunction::Modulate,
            cbp: CLUT_CBP,
            cpsm: PixelStorageMode::Psmct32,
            csm2: false,
            csa: 0,
            cld: 1,
        }
        .encode();

        let mut batch = EmergencyBatch {
            buf: scratch.gif_buf.get_mut(),
            dma_hdr: scratch.dma_hdr.get_mut(),
            len: 0,
        };
        for (reg, val) in panic_screen_setup_regs(tex0) {
            batch.ad(reg, val);
        }

        batch.rect(0.0, 0.0, 640.0, 448.0, Rgba32::new(18, 12, 22, 0x80));
        batch.rect(0.0, 0.0, 640.0, 46.0, Rgba32::new(172, 28, 44, 0x80));
        batch.rect(0.0, 46.0, 640.0, 2.0, Rgba32::new(255, 110, 110, 0x80));
        batch.rect(20.0, 60.0, 600.0, 368.0, Rgba32::new(28, 22, 36, 0x80));
        batch.rect(20.0, 60.0, 600.0, 2.0, Rgba32::new(190, 56, 72, 0x80));
        batch.rect(20.0, 426.0, 600.0, 2.0, Rgba32::new(190, 56, 72, 0x80));
        batch.text(
            24.0,
            15.0,
            2.0,
            Rgba32::new(255, 255, 255, 0x80),
            "RUSTEDPS2 PANIC SCREEN",
        );

        let report = &mut scratch.report;
        format_panic_report_into(snap, report);
        let mut y = 74.0f32;
        for i in 0..report.count {
            let line = report.line_str(i);
            if !line.is_empty() {
                let col = match report.tones[i] {
                    PanicLineTone::Alert => Rgba32::new(255, 108, 108, 0x80),
                    PanicLineTone::Heading => Rgba32::new(255, 212, 92, 0x80),
                    PanicLineTone::Accent => Rgba32::new(110, 224, 255, 0x80),
                    PanicLineTone::Body => Rgba32::new(236, 240, 248, 0x80),
                    PanicLineTone::Muted => Rgba32::new(160, 168, 186, 0x80),
                };
                batch.text(32.0, y, 1.0, col, line);
            }
            y += 14.0;
            if y > 410.0 {
                break;
            }
        }
        batch.flush();
        ps2_hal::critical::halt_forever()
    }
}

/// Resets PS2 GS + DMAC and renders the emergency Panic Screen directly to VRAM (`fbp=0`) without
/// borrowing `Ps2App` or `ENGINE`, then halts safely forever.
pub fn render_emergency_panic_screen(snap: &PanicSnapshot) -> ! {
    #[cfg(target_arch = "mips")]
    {
        mips_renderer::render(snap)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = format_panic_report(snap);
        ps2_hal::critical::halt_forever()
    }
}
