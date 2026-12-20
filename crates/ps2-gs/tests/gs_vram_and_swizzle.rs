use ps2_formats::PixelStorageMode;
use ps2_gs::render::{DrawItem, DrawQueue, GsDoubleBuffer, MaterialKey};
use ps2_gs::swizzle::{log2_pow2, swizzle_psmt8_to_psmct32, unswizzle_psmct32_to_psmt8};
use ps2_gs::tex_regs::{
    encode_alpha, encode_bitbltbuf, encode_clamp, encode_trxdir, encode_trxpos, encode_trxreg,
    AlphaConfig, ClampMode, Tex0Config, TexFunction,
};
use ps2_gs::vram::{VramAllocator, GS_VRAM_BYTES, GS_VRAM_TOTAL_BLOCKS, GS_VRAM_TOTAL_PAGES};

#[test]
fn vram_allocator_enforces_exact_4mb_budget_and_pinned_framebuffers() {
    assert_eq!(GS_VRAM_BYTES, 4 * 1024 * 1024);
    assert_eq!(GS_VRAM_TOTAL_PAGES, 512);
    assert_eq!(GS_VRAM_TOTAL_BLOCKS, 16_384);

    let mut vram = VramAllocator::new();
    // 640x448 PSMCT32 = 10 x 14 = 140 pages each
    let fb0 = vram
        .alloc_framebuffer(640, 448, PixelStorageMode::Psmct32)
        .expect("fb0");
    let fb1 = vram
        .alloc_framebuffer(640, 448, PixelStorageMode::Psmct32)
        .expect("fb1");
    let zb = vram
        .alloc_zbuffer(640, 448, PixelStorageMode::Psmz24)
        .expect("zb");
    assert_eq!(fb0.fbp, 0);
    assert_eq!(fb1.fbp, 140);
    assert_eq!(zb.fbp, 280);
    assert_eq!(vram.used_pages(), 420);

    // Pin persistent framebuffers/zbuffer before scene texture allocations
    vram.pin_current_watermark();

    let tex = vram
        .alloc_texture(64, 64, PixelStorageMode::Psmt8)
        .expect("64x64 PSMT8 texture");
    assert_eq!(tex.tbp, 420 * 32);
    // 64x64 PSMT8 = 4096 bytes = 16 blocks
    assert_eq!(tex.blocks, 16);

    let clut = vram
        .alloc_clut(256, PixelStorageMode::Psmct32)
        .expect("256-entry CLUT");
    assert_eq!(clut.blocks, 4); // 256 * 4 = 1024 bytes = 4 blocks

    // Resetting scene textures reclaims tex + clut while preserving fb0/fb1/zb!
    vram.reset_textures();
    assert_eq!(vram.used_pages(), 420);

    // Attempting to allocate another 640x448 PSMCT32 framebuffer (> 92 remaining pages) must fail cleanly
    assert!(vram
        .alloc_framebuffer(640, 448, PixelStorageMode::Psmct32)
        .is_none());
}

#[test]
fn gs_texture_and_blend_registers_match_verified_ps2sdk_bitshifts() {
    // BITBLTBUF: DBP=0x100 (bits 32..45), DBW=1 (bits 48..53), DPSM=PSMCT32(0) (bits 56..61)
    assert_eq!(
        encode_bitbltbuf(0, 0, PixelStorageMode::Psmct32, 0x100, 1, PixelStorageMode::Psmct32),
        (0x100u64 << 32) | (1u64 << 48)
    );
    assert_eq!(encode_trxpos(0, 0, 0, 0, 0), 0);
    // TRXREG: RRW[0..11], RRH[32..43]
    assert_eq!(encode_trxreg(64, 64), 64u64 | (64u64 << 32));
    assert_eq!(encode_trxdir(0), 0);

    // TEX0_1: TBP0[0..13], TBW[14..19], PSM[20..25], TW[26..29], TH[30..33], TCC[34], TFX[35..36], CBP[37..50], CLD[61..63]
    let tex0 = Tex0Config {
        tbp0: 0x3480,
        tbw: 1,
        psm: PixelStorageMode::Psmt8,
        tw: log2_pow2(64).expect("pow2"),
        th: log2_pow2(64).expect("pow2"),
        use_alpha: true,
        tfx: TexFunction::Modulate,
        cbp: 0x3490,
        cpsm: PixelStorageMode::Psmct32,
        csm2: false,
        csa: 0,
        cld: 1,
    };
    let expected_tex0: u64 = 0x3480u64
        | (1u64 << 14)
        | ((PixelStorageMode::Psmt8 as u64) << 20)
        | (6u64 << 26)
        | (6u64 << 30)
        | (1u64 << 34)
        | (0x3490u64 << 37)
        | (1u64 << 61);
    assert_eq!(tex0.encode(), expected_tex0);

    // CLAMP_1: Repeat S (0), Clamp T (1 << 2)
    assert_eq!(encode_clamp(ClampMode::Repeat, ClampMode::Clamp), 1 << 2);

    // ALPHA_1: standard alpha blend (Cs - Cd) * As + Cd => A=0, B=1, C=0, D=1, FIX=0x80
    assert_eq!(
        encode_alpha(AlphaConfig::STANDARD_BLEND),
        (1u64 << 2) | (1u64 << 6) | (0x80u64 << 32)
    );
}

#[test]
fn psmt8_to_psmct32_swizzle_is_lossless_bijection() {
    let width = 64usize;
    let height = 64usize;
    let mut input = [0u8; 64 * 64];
    for (i, px) in input.iter_mut().enumerate() {
        *px = ((i * 37 + 13) & 0xFF) as u8;
    }
    let mut swizzled = [0u8; 64 * 64];
    let mut restored = [0u8; 64 * 64];

    assert!(swizzle_psmt8_to_psmct32(&input, &mut swizzled, width, height));
    assert_ne!(input, swizzled, "swizzling must rearrange linear pixels into GS blocks");
    assert!(unswizzle_psmct32_to_psmt8(&swizzled, &mut restored, width, height));
    assert_eq!(input, restored);
}

#[test]
fn double_buffer_swaps_and_draw_queue_sorts_by_material_key() {
    let mut db = GsDoubleBuffer::new(0, 140, 10, PixelStorageMode::Psmct32);
    assert_eq!(db.draw_fbp(), 0);
    assert_eq!(db.display_fbp(), 140);
    db.swap();
    assert_eq!(db.draw_fbp(), 140);
    assert_eq!(db.display_fbp(), 0);

    let mut queue = DrawQueue::<8>::new();
    let k_high = MaterialKey::new(2, 0x2000, 0x3000, false);
    let k_low = MaterialKey::new(1, 0x1000, 0x3000, false);
    let k_trans = MaterialKey::new(1, 0x1000, 0x3000, true);
    queue.push(DrawItem::new(k_trans, 10)).expect("ok");
    queue.push(DrawItem::new(k_high, 20)).expect("ok");
    queue.push(DrawItem::new(k_low, 30)).expect("ok");

    queue.sort_by_material();
    let sorted = queue.items();
    // Opaque items sort before transparent items, grouped by VU/TBP/CBP
    assert_eq!(sorted[0].mesh_id, 30);
    assert_eq!(sorted[1].mesh_id, 20);
    assert_eq!(sorted[2].mesh_id, 10);
}

#[test]
fn psmt8_and_psmt4_force_even_tbw_and_reconfigure_protects_pinned_system_textures() {
    use ps2_hal::gs_priv::FramebufferDepth;

    let mut vram = VramAllocator::new();
    let t8 = vram
        .alloc_texture(64, 128, PixelStorageMode::Psmt8)
        .expect("64x128 PSMT8");
    assert_eq!(t8.tbw, 2, "GS requires even TBW >= 2 for PSMT8");
    let t4 = vram
        .alloc_texture(64, 128, PixelStorageMode::Psmt4)
        .expect("64x128 PSMT4");
    assert_eq!(t4.tbw, 2, "GS requires even TBW >= 2 for PSMT4");

    // Simulate Ps2App: display buffers + pinned built-in font/cube textures
    let mut app_vram = VramAllocator::new();
    let _ = app_vram
        .reconfigure_display(320, 224, FramebufferDepth::Bit16)
        .expect("320x224 16-bit");
    let _sys = app_vram
        .alloc_texture(128, 64, PixelStorageMode::Psmt8)
        .expect("sys font");
    app_vram.pin_current_watermark();

    // Growing from 320x224 to 640x448 overlaps pinned system textures -> must invalidate!
    let grown = app_vram
        .reconfigure_display(640, 448, FramebufferDepth::Bit32)
        .expect("grow to 640x448 32-bit");
    assert!(grown.textures_invalidated);

    // Re-pin system textures at 640x448 32-bit; shrinking to 16-bit with NO user textures reclaims VRAM
    let _sys2 = app_vram
        .alloc_texture(128, 64, PixelStorageMode::Psmt8)
        .expect("sys font");
    app_vram.pin_current_watermark();
    let free_32 = app_vram.usage().free_bytes;
    let shrunk = app_vram
        .reconfigure_display(640, 448, FramebufferDepth::Bit16)
        .expect("shrink to 16-bit");
    assert!(shrunk.textures_invalidated);
    assert!(app_vram.usage().free_bytes > free_32 + 1_500_000);

    // With a user texture allocated above pinned watermark, non-compacting shrink preserves it,
    // and compacting shrink reclaims the gap cleanly.
    let _sys3 = app_vram
        .alloc_texture(128, 64, PixelStorageMode::Psmt8)
        .expect("sys font");
    app_vram.pin_current_watermark();
    let _user = app_vram
        .alloc_texture(128, 128, PixelStorageMode::Psmt8)
        .expect("user tex");
    let keep = app_vram
        .reconfigure_display(320, 224, FramebufferDepth::Bit16)
        .expect("non-compacting shrink");
    assert!(!keep.textures_invalidated);
    let compact = app_vram
        .reconfigure_display_compacting(320, 224, FramebufferDepth::Bit16)
        .expect("compacting shrink");
    assert!(compact.textures_invalidated);
}
