//! Phase 4 camera and VU1 hardware 3D extensions implemented on [`crate::app::Ps2App`].

use ps2_dma::chain::DmaChainBuilder;
use ps2_formats::Qword;
use ps2_hal::gif::GifTag;
use ps2_vu::vu1_shader3d::{
    build_lit_3d_vu1_program, Vu1LitConstants, Vu1LitVertex, Vu1Shader3dBatcher,
};

use crate::app::Ps2App;
use crate::camera_ctrl::CameraCtrl;

impl Ps2App {
    #[inline]
    pub fn set_view(&mut self, fov_deg: f32, near: f32, far: f32) {
        self.camera.set_view(fov_deg, near, far);
    }

    #[inline]
    pub fn orbit_camera(&mut self, yaw_rad: f32, pitch_rad: f32) {
        self.camera.orbit(yaw_rad, pitch_rad);
    }

    #[inline]
    pub fn turn_camera(&mut self, yaw_rad: f32, pitch_rad: f32) {
        self.camera.turn(yaw_rad, pitch_rad);
    }

    #[inline]
    pub fn pan_camera(&mut self, dx: f32, dy: f32) {
        self.camera.pan(dx, dy);
    }

    #[inline]
    pub fn dolly_camera(&mut self, dist: f32) {
        self.camera.dolly(dist);
    }

    /// Uploads our lit VU1 microprogram via `VIF1 MPG` (once) and executes a lit VU1 vertex batch.
    pub fn submit_vu1_lit_batch(
        &mut self,
        consts: &Vu1LitConstants,
        verts: &[Vu1LitVertex],
        prim_bits: u16,
    ) {
        // Flush pending GIF frame setup/clear and restore ZBUF1 (`ZMSK=0`) before VU1 kicks Path 1.
        self.prepare_3d_pass();
        if !self.pkt.is_empty() {
            #[cfg(target_arch = "mips")]
            {
                ps2_dma::sender::hw::send_gif_normal(self.pkt.finish_eop());
                ps2_dma::sender::hw::sync_all_graphics_dma();
            }
            self.pkt.clear();
        }
        if !self.lit_mpg_uploaded {
            let mut mpg_qwords = [Qword::ZERO; 144];
            let prog = build_lit_3d_vu1_program();
            let mpg_len = {
                let mut chain = DmaChainBuilder::new(&mut mpg_qwords);
                if prog.append_mpg_chain(&mut chain, 0).is_err() || chain.finish_end().is_err() {
                    return;
                }
                chain.qword_len()
            };
            #[cfg(target_arch = "mips")]
            {
                ps2_dma::sender::hw::send_vif1_chain(&mpg_qwords[..mpg_len]);
                ps2_dma::sender::hw::sync_all_graphics_dma();
            }
            #[cfg(not(target_arch = "mips"))]
            let _ = mpg_len;
            self.lit_mpg_uploaded = true;
        }

        let mut draw_qwords = [Qword::ZERO; 256];
        let batcher = Vu1Shader3dBatcher::new();
        let gif_lo = GifTag::new(0, true, true, prim_bits, ps2_hal::gif::GifMode::Packed, 3, 0)
            .as_qword()
            .lo();

        if let Ok(draw_slice) = batcher.build_draw_chain(&mut draw_qwords, consts, verts, gif_lo) {
            #[cfg(target_arch = "mips")]
            {
                ps2_dma::sender::hw::send_vif1_chain(draw_slice);
                // Wait before `draw_qwords` leaves the stack so DMAC Ch1 never reads freed stack memory.
                ps2_dma::sender::hw::sync_all_graphics_dma();
            }
            #[cfg(not(target_arch = "mips"))]
            let _ = draw_slice;
        }
    }
}
