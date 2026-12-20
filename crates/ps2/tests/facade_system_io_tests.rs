use ps2::fs::{AsyncLoader, Fs, MountPoint, OpenFlags, RpakStreamIndex, SeekFrom, SliceReader};
use ps2::system::{IopManager, Ps2Mutex, Semaphore, System, ThreadStack, Timer, TimerClock};

#[test]
fn ps2_facade_exposes_phase1_system_timer_thread_iop_and_fs_apis() {
    assert!(System::ram_bytes() >= 32 * 1024 * 1024);
    assert!(System::cpu_info().is_r5900());
    assert_eq!(OpenFlags::RDONLY.bits(), 1);
    assert_eq!(SeekFrom::Set(8).to_whence_and_offset(), (0, 8));

    let mut path = [0u8; 64];
    let cd = Fs::format_path(MountPoint::Cdrom0, "assets/pack.rpak", &mut path).unwrap();
    assert_eq!(cd, "cdrom0:\\ASSETS\\PACK.RPAK;1");

    let mut timer = Timer::new(TimerClock::BusClkDiv256);
    timer.feed_counter16(10);
    timer.feed_counter16(586);
    assert_eq!(timer.micros(), 1_000);

    let stack = ThreadStack::<2048>::new();
    assert_eq!(stack.len(), 2048);

    let sem = Semaphore::new(1, 1).expect("sema");
    assert!(sem.poll());
    assert!(!sem.poll());
    assert!(sem.signal());

    let mtx = Ps2Mutex::new(10u32);
    *mtx.lock() += 5;
    assert_eq!(*mtx.lock(), 15);

    let mut iop = IopManager::new();
    iop.record_module_loaded("fileio", 0);
    assert!(iop.is_module_loaded("fileio"));

    let mut loader = AsyncLoader::<2, 64>::new();
    let id = loader.enqueue("hero.bin", 4).unwrap();
    let src = [1u8, 2, 3, 4];
    let mut reader = SliceReader::new(&src);
    loader
        .step_task(id, 4, |off, dst| reader.read_at(off, dst))
        .unwrap();
    assert_eq!(loader.bytes(id), Some(&src[..]));
    let _ = core::mem::size_of::<RpakStreamIndex<4>>();
}
