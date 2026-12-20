use ps2_gs::tex_regs::{
    encode_alpha, encode_tex1, AlphaConfig, BlendMode, TexFilter,
};
use ps2_gs::vram_lru::VramBlockPool;

#[test]
fn vram_block_pool_allocates_coalesces_and_evicts_lru() {
    // 16384 total blocks; reserve 0..16000 as pinned display buffers -> 384 blocks usable.
    let mut pool = VramBlockPool::<16>::new_above(16_000).expect("valid pool range");
    assert_eq!(pool.free_blocks(), 384);

    let h_a = pool.alloc(100, 1, 1).expect("alloc A");
    let h_b = pool.alloc(100, 2, 2).expect("alloc B");
    let h_c = pool.alloc(100, 3, 3).expect("alloc C");
    assert_eq!(pool.free_blocks(), 84);

    // Explicitly free A and B in reverse order -> must coalesce into one contiguous 200-block free span!
    assert!(pool.free(h_a));
    assert!(pool.free(h_b));
    assert_eq!(pool.free_blocks(), 284);

    // Re-allocate a contiguous 180-block texture into the coalesced space
    let h_big = pool.alloc(180, 4, 4).expect("alloc big in coalesced region");
    assert_eq!(pool.free_blocks(), 104);

    // Touch h_big at frame 10 while h_c stays at frame 3 -> h_c is LRU!
    pool.touch(h_big, 10);
    let mut evicted_keys = [0u64; 4];
    let (h_evicted_new, evicted) = pool
        .alloc_or_evict_lru(180, 5, 11, |key| {
            evicted_keys[0] = key;
        })
        .expect("evicting LRU frees enough contiguous space");
    assert_eq!(evicted, 1);
    assert_eq!(pool.get(h_evicted_new).map(|a| a.blocks), Some(180));
    assert_eq!(evicted_keys[0], 3);
    assert!(pool.find_by_key(5).is_some());
    assert!(pool.find_by_key(3).is_none());
    let _ = h_c;
}

#[test]
fn tex1_and_alpha_encodings_match_ps2sdk_draw_headers() {
    assert_eq!(encode_tex1(TexFilter::Nearest), 0x01);
    assert_eq!(encode_tex1(TexFilter::Linear), 0x61);

    // Subtractive: (0 - Cs) * As + Cd => a=2, b=0, c=0, d=1
    let sub = AlphaConfig::SUBTRACTIVE;
    assert_eq!((sub.a, sub.b, sub.c, sub.d), (2, 0, 0, 1));
    assert_eq!(encode_alpha(BlendMode::Alpha.alpha_config()), encode_alpha(AlphaConfig::STANDARD_BLEND));
    assert_eq!(encode_alpha(BlendMode::Additive.alpha_config()), encode_alpha(AlphaConfig::ADDITIVE));
    assert_eq!(encode_alpha(BlendMode::Subtractive.alpha_config()), encode_alpha(AlphaConfig::SUBTRACTIVE));
}
