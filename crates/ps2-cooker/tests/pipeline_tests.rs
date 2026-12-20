use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use hound::{SampleFormat, WavSpec, WavWriter};
use image::{Rgba, RgbaImage};
use ps2_cooker::pipeline::{cook_project_assets, PipelineOptions};
use ps2_cooker::rpak::read_rpak_entry;
use ps2_formats::{fnv1a_64, AssetKind};

fn make_temp_project(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("rustedps2_pipe_{tag}_{nanos}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("assets/sprites")).unwrap();
    dir
}

#[test]
fn incremental_asset_pipeline_cooks_packs_and_reuses_cache() {
    let proj = make_temp_project("cache");

    // 1. PNG NPOT 48x24
    let mut img = RgbaImage::new(48, 24);
    for px in img.pixels_mut() {
        *px = Rgba([32, 180, 240, 255]);
    }
    img.save(proj.join("assets/sprites/hero.png")).unwrap();

    // 2. WAV mono
    let spec = WavSpec {
        channels: 1,
        sample_rate: 22050,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    {
        let mut w = WavWriter::create(proj.join("assets/jump.wav"), spec).unwrap();
        for i in 0..140 {
            w.write_sample(((i * 120) % 10000) as i16).unwrap();
        }
        w.finalize().unwrap();
    }

    let rep1 = cook_project_assets(&proj, PipelineOptions::default()).expect("first cook");
    assert_eq!(rep1.cooked_count, 2);
    assert_eq!(rep1.reused_count, 0);
    assert_eq!(rep1.total_assets, 2);
    assert!(rep1.rpak_path.is_file());

    let rpak_bytes = fs::read(&rep1.rpak_path).unwrap();
    assert_eq!(rpak_bytes.len() % 2048, 0);
    let (e_tex, _) = read_rpak_entry(&rpak_bytes, fnv1a_64("sprites/hero.png")).unwrap();
    assert_eq!(e_tex.kind, AssetKind::Texture);
    let (e_snd, _) = read_rpak_entry(&rpak_bytes, fnv1a_64("jump.wav")).unwrap();
    assert_eq!(e_snd.kind, AssetKind::AudioVag);

    // 2a passada sem alteracao: cache hit 100%!
    let rep2 = cook_project_assets(&proj, PipelineOptions::default()).expect("second cook");
    assert_eq!(rep2.cooked_count, 0);
    assert_eq!(rep2.reused_count, 2);

    // Altera apenas jump.wav -> recozinha apenas 1 asset!
    let mut w = WavWriter::create(proj.join("assets/jump.wav"), spec).unwrap();
    for i in 0..200 {
        w.write_sample(((i * 220) % 10000) as i16).unwrap();
    }
    w.finalize().unwrap();

    let rep3 = cook_project_assets(&proj, PipelineOptions::default()).expect("incremental update");
    assert_eq!(rep3.cooked_count, 1);
    assert_eq!(rep3.reused_count, 1);

    let _ = fs::remove_dir_all(&proj);
}
