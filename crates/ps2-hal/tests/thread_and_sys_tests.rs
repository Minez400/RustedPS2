use core::mem::{align_of, offset_of, size_of};
use ps2_hal::syscall::{
    EeThreadAttr, EeThreadStatus, NR_CHANGE_THREAD_PRIORITY, NR_CREATE_THREAD, NR_DELETE_THREAD,
    NR_EXIT_DELETE_THREAD, NR_EXIT_THREAD, NR_GET_THREAD_ID, NR_MACHINE_TYPE, NR_POLL_SEMA,
    NR_REFER_THREAD_STATUS, NR_ROTATE_THREAD_READY_QUEUE, NR_SLEEP_THREAD, NR_START_THREAD,
    NR_TERMINATE_THREAD, NR_WAKEUP_THREAD, THS_DORMANT, THS_READY, THS_RUN, THS_SUSPEND, THS_WAIT,
};
use ps2_hal::system::{EeCpuInfo, RomMachineKind, RomRegion, RomVersion};
use ps2_hal::thread::{Ps2Mutex, ThreadStack};
use ps2_hal::timer::{
    HwTimer, TimerChannel, TimerClock, T0_COMP, T0_COUNT, T0_HOLD, T0_MODE, T1_COUNT, T2_COUNT,
    T2_HOLD,
};

#[test]
fn ee_thread_attr_and_status_abi_match_ps2sdk() {
    assert_eq!(size_of::<EeThreadAttr>(), 36);
    assert_eq!(offset_of!(EeThreadAttr, status), 0x00);
    assert_eq!(offset_of!(EeThreadAttr, func), 0x04);
    assert_eq!(offset_of!(EeThreadAttr, stack), 0x08);
    assert_eq!(offset_of!(EeThreadAttr, stack_size), 0x0C);
    assert_eq!(offset_of!(EeThreadAttr, gp_reg), 0x10);
    assert_eq!(offset_of!(EeThreadAttr, initial_priority), 0x14);
    assert_eq!(offset_of!(EeThreadAttr, current_priority), 0x18);
    assert_eq!(offset_of!(EeThreadAttr, attr), 0x1C);
    assert_eq!(offset_of!(EeThreadAttr, option), 0x20);

    assert_eq!(size_of::<EeThreadStatus>(), 0x30);
    assert_eq!(offset_of!(EeThreadStatus, wait_type), 0x24);
    assert_eq!(offset_of!(EeThreadStatus, wait_id), 0x28);
    assert_eq!(offset_of!(EeThreadStatus, wakeup_count), 0x2C);

    assert_eq!(THS_RUN, 0x01);
    assert_eq!(THS_READY, 0x02);
    assert_eq!(THS_WAIT, 0x04);
    assert_eq!(THS_SUSPEND, 0x08);
    assert_eq!(THS_DORMANT, 0x10);

    assert_eq!(NR_CREATE_THREAD, 0x20);
    assert_eq!(NR_DELETE_THREAD, 0x21);
    assert_eq!(NR_START_THREAD, 0x22);
    assert_eq!(NR_EXIT_THREAD, 0x23);
    assert_eq!(NR_EXIT_DELETE_THREAD, 0x24);
    assert_eq!(NR_TERMINATE_THREAD, 0x25);
    assert_eq!(NR_CHANGE_THREAD_PRIORITY, 0x29);
    assert_eq!(NR_ROTATE_THREAD_READY_QUEUE, 0x2B);
    assert_eq!(NR_GET_THREAD_ID, 0x2F);
    assert_eq!(NR_REFER_THREAD_STATUS, 0x30);
    assert_eq!(NR_SLEEP_THREAD, 0x32);
    assert_eq!(NR_WAKEUP_THREAD, 0x33);
    assert_eq!(NR_POLL_SEMA, 0x45);
    assert_eq!(NR_MACHINE_TYPE, 0x7E);
}

#[test]
fn thread_stack_is_16_byte_aligned_and_mutex_works_on_host() {
    assert!(align_of::<ThreadStack<4096>>() >= 16);
    let mut stack = ThreadStack::<4096>::new();
    assert_eq!(stack.len(), 4096);
    assert_eq!(stack.as_mut_ptr() as usize % 16, 0);

    let mutex = Ps2Mutex::new(41u32);
    {
        let mut guard = mutex.lock();
        *guard += 1;
        assert!(mutex.try_lock().is_none(), "locked mutex must reject recursive try_lock");
    }
    assert_eq!(*mutex.lock(), 42);
}

#[test]
fn timer_channel_addresses_match_ps2sdk_spec() {
    assert_eq!(TimerChannel::Timer0.count_addr(), T0_COUNT);
    assert_eq!(TimerChannel::Timer0.mode_addr(), T0_MODE);
    assert_eq!(TimerChannel::Timer0.comp_addr(), T0_COMP);
    assert_eq!(TimerChannel::Timer0.hold_addr(), Some(T0_HOLD));

    assert_eq!(TimerChannel::Timer1.count_addr(), T1_COUNT);
    assert_eq!(TimerChannel::Timer2.count_addr(), T2_COUNT);
    assert_eq!(TimerChannel::Timer2.hold_addr(), T2_HOLD);
    assert_eq!(TimerChannel::Timer2.hold_addr(), None);
}

#[test]
fn hw_timer_supports_pause_resume_reset_and_16bit_wraparound() {
    let mut timer = HwTimer::new(TimerClock::BusClkDiv256);
    assert!(timer.playing());
    timer.feed_counter16(65_448);
    timer.feed_counter16(200); // +288 ticks across 16-bit wrap (65536 - 65448 + 200)
    assert_eq!(timer.ticks(), 288);
    assert_eq!(timer.micros(), 500);

    timer.feed_counter16(488); // +288 more -> 576 ticks = 1000 us
    assert_eq!(timer.ticks(), 576);
    assert_eq!(timer.micros(), 1_000);
    assert!((timer.millis() - 1.0).abs() < 1e-4);

    // Pause freezes elapsed ticks while counter advances
    timer.pause();
    assert!(!timer.playing());
    timer.feed_counter16(5_000);
    assert_eq!(timer.ticks(), 576);

    // Resume re-anchors without jumping by the paused duration
    timer.resume();
    assert!(timer.playing());
    timer.feed_counter16(5_000); // anchor
    timer.feed_counter16(5_576); // +576
    assert_eq!(timer.ticks(), 1_152);
    assert_eq!(timer.micros(), 2_000);

    timer.reset();
    assert_eq!(timer.ticks(), 0);
    assert_eq!(timer.micros(), 0);
}

#[test]
fn ee_cpu_info_decodes_r5900_prid_and_romver() {
    let info = EeCpuInfo::decode_prid(0x0000_2E20);
    assert_eq!(info.implementation, 0x2E);
    assert_eq!(info.revision_major, 2);
    assert_eq!(info.revision_minor, 0);
    assert!(info.is_r5900());

    let rom = RomVersion::parse(b"0160EC20010704").expect("valid ROMVER");
    assert_eq!(rom.version_digits(), (1, 60));
    assert_eq!(rom.region(), RomRegion::Europe);
    assert_eq!(rom.machine_kind(), RomMachineKind::Cex);
    assert_eq!(&rom.date_bytes(), b"20010704");
}
