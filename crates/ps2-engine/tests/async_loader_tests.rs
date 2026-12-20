use ps2_engine::async_loader::{AsyncLoader, AsyncLoadError, LoadStatus};
use ps2_io::fileio::SliceReader;

#[test]
fn async_loader_queues_steps_tracks_progress_and_delivers_payload() {
    let mut loader = AsyncLoader::<4, 256>::new();

    let mut blob = [0u8; 80];
    for (i, b) in blob.iter_mut().enumerate() {
        *b = (i as u8).wrapping_mul(3).wrapping_add(7);
    }

    let id = loader
        .enqueue("assets/level1.bin", blob.len())
        .expect("enqueue succeeds");
    assert_eq!(loader.status(id), Some(LoadStatus::Pending));
    assert_eq!(loader.progress(id), 0.0);

    let mut src = SliceReader::new(&blob);

    // Step 1: transfer first 32 bytes
    let processed = loader
        .step_task(id, 32, |offset, dst| src.read_at(offset, dst))
        .expect("step 1 ok");
    assert_eq!(processed, 32);
    assert_eq!(
        loader.status(id),
        Some(LoadStatus::Loading {
            bytes_read: 32,
            total_bytes: 80,
        })
    );
    assert!((loader.progress(id) - 0.4).abs() < 1e-4);

    // Step 2: finish remaining 48 bytes
    let processed2 = loader
        .step_task(id, 64, |offset, dst| src.read_at(offset, dst))
        .expect("step 2 ok");
    assert_eq!(processed2, 48);
    assert!(loader.is_ready(id));
    assert_eq!(loader.bytes(id), Some(&blob[..]));

    // Releasing frees arena capacity
    loader.release(id);
    assert_eq!(loader.status(id), None);

    // Enqueue larger than remaining pool fails gracefully
    assert_eq!(
        loader.enqueue("assets/too_big.bin", 300),
        Err(AsyncLoadError::PoolExhausted)
    );
}
