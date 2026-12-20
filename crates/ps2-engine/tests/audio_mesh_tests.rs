use ps2_cooker::audio::encode_pcm16_to_vag;
use ps2_cooker::mesh::{cook_raw_mesh_to_ps2mesh, RawMeshInput, RawVertex};
use ps2_cooker::rpak::{pack_rpak, RpakInput};
use ps2_engine::app::{AppConfig, Ps2App};
use ps2_formats::AssetKind;

#[test]
fn spu2_sound_bank_and_ps2mesh_loader_work_from_mounted_rpak() {
    let pcm = [1000i16; 280];
    let vag = encode_pcm16_to_vag(&pcm, 22050, "sfx", false);

    let mesh_bytes = cook_raw_mesh_to_ps2mesh(
        &RawMeshInput {
            vertices: vec![
                RawVertex { pos: [-1.0, -1.0, 0.0], normal: [0.0, 0.0, 1.0], uv: [0.0, 0.0] },
                RawVertex { pos: [1.0, -1.0, 0.0], normal: [0.0, 0.0, 1.0], uv: [1.0, 0.0] },
                RawVertex { pos: [0.0, 1.0, 0.0], normal: [0.0, 0.0, 1.0], uv: [0.5, 1.0] },
            ],
            indices: vec![0, 1, 2],
        },
        0,
    )
    .unwrap()
    .to_bytes();

    let archive = pack_rpak(&[
        RpakInput { virtual_path: "jump.wav".into(), kind: AssetKind::AudioVag, data: vag },
        RpakInput { virtual_path: "ship.glb".into(), kind: AssetKind::Mesh, data: mesh_bytes },
    ])
    .unwrap();
    let static_rpak: &'static [u8] = Box::leak(archive.into_boxed_slice());

    let mut app = Ps2App::init(AppConfig::default().mount_embedded_rpak(static_rpak));
    let spu2_before = app.memory_stats().spu2_free_bytes;

    let sfx = app.load_sound("jump.wav").expect("load vag sfx");
    let spu2_after = app.memory_stats().spu2_free_bytes;
    assert!(spu2_after < spu2_before);
    assert!(app.play_sound(sfx, 0.9, 0.0));

    let mesh = app.load_mesh("ship.glb").expect("load mesh");
    let meta = app.mesh_metadata(mesh).expect("mesh metadata available");
    assert_eq!(meta.vertex_count, 3);
    assert!(meta.pos_scale > 0.0);
    app.begin_frame();
    app.draw_mesh(mesh, [0.0, 0.0, 0.0], [0.0, 0.5, 0.0], 1.0);
    app.end_frame();
}

#[test]
fn spu2_core0_voice_allocation_and_sound_bank_release_stay_in_bounds() {
    use ps2_engine::audio::SoundBank;
    use ps2_io::spu2::Spu2Manager;

    let mut spu2 = Spu2Manager::new();
    let mut voices = Vec::new();
    for _ in 0..24 {
        let v = spu2.acquire_core0_voice().expect("core0 voice");
        assert_eq!(v.core, 0);
        assert!(v.voice < 24);
        voices.push(v);
    }
    assert!(spu2.acquire_core0_voice().is_err());
    for v in voices {
        spu2.release_voice(v);
    }

    let pcm = [900i16; 140];
    let vag = encode_pcm16_to_vag(&pcm, 22050, "hit", false);
    let mut bank: SoundBank<8> = SoundBank::new();
    let h = bank.load_vag_bytes(1, &vag, &mut spu2).expect("load vag");
    assert!(bank.trigger(h, &mut spu2, 1.0, 0.0));
    // Re-acquiring 23 more voices fills Core 0 because the triggered sound holds 1 voice
    let mut rest = Vec::new();
    for _ in 0..23 {
        rest.push(spu2.acquire_core0_voice().expect("remaining core0 voice"));
    }
    assert!(spu2.acquire_core0_voice().is_err());

    // Clearing the bank with release must free the voice held by the triggered sound
    bank.clear_and_release(&mut spu2);
    let freed = spu2.acquire_core0_voice().expect("voice released by clear_and_release");
    assert_eq!(freed.core, 0);
}
