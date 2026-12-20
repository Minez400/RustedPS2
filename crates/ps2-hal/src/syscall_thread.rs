//! EE Kernel Thread, Extended Semaphore, and System syscalls (`ps2sdk/ee/kernel/include/syscallnr.h`).

pub const NR_RESET_EE: i32 = 0x01;
pub const NR_CREATE_THREAD: i32 = 0x20;
pub const NR_DELETE_THREAD: i32 = 0x21;
pub const NR_START_THREAD: i32 = 0x22;
pub const NR_EXIT_THREAD: i32 = 0x23;
pub const NR_EXIT_DELETE_THREAD: i32 = 0x24;
pub const NR_TERMINATE_THREAD: i32 = 0x25;
pub const NR_ITERMINATE_THREAD: i32 = -0x26;
pub const NR_DISABLE_DISPATCH_THREAD: i32 = 0x27;
pub const NR_ENABLE_DISPATCH_THREAD: i32 = 0x28;
pub const NR_CHANGE_THREAD_PRIORITY: i32 = 0x29;
pub const NR_ICHANGE_THREAD_PRIORITY: i32 = -0x2A;
pub const NR_ROTATE_THREAD_READY_QUEUE: i32 = 0x2B;
pub const NR_IROTATE_THREAD_READY_QUEUE: i32 = -0x2C;
pub const NR_RELEASE_WAIT_THREAD: i32 = 0x2D;
pub const NR_IRELEASE_WAIT_THREAD: i32 = -0x2E;
pub const NR_GET_THREAD_ID: i32 = 0x2F;
pub const NR_REFER_THREAD_STATUS: i32 = 0x30;
pub const NR_IREFER_THREAD_STATUS: i32 = -0x31;
pub const NR_SLEEP_THREAD: i32 = 0x32;
pub const NR_WAKEUP_THREAD: i32 = 0x33;
pub const NR_IWAKEUP_THREAD: i32 = -0x34;
pub const NR_CANCEL_WAKEUP_THREAD: i32 = 0x35;
pub const NR_SUSPEND_THREAD: i32 = 0x37;
pub const NR_ISUSPEND_THREAD: i32 = -0x38;
pub const NR_RESUME_THREAD: i32 = 0x39;
pub const NR_IRESUME_THREAD: i32 = -0x3A;
pub const NR_POLL_SEMA: i32 = 0x45;
pub const NR_IPOLL_SEMA: i32 = -0x46;
pub const NR_REFER_SEMA_STATUS: i32 = 0x47;
pub const NR_GET_COP0: i32 = 0x63;
pub const NR_MACHINE_TYPE: i32 = 0x7E;

/// EE Thread scheduler states (`THS_*` in `kernel.h`).
pub const THS_RUN: i32 = 0x01;
pub const THS_READY: i32 = 0x02;
pub const THS_WAIT: i32 = 0x04;
pub const THS_SUSPEND: i32 = 0x08;
pub const THS_WAITSUSPEND: i32 = 0x0C;
pub const THS_DORMANT: i32 = 0x10;

/// EE Thread wait reasons (`TSW_*` in `kernel.h`).
pub const TSW_NONE: u32 = 0;
pub const TSW_SLEEP: u32 = 1;
pub const TSW_SEMA: u32 = 2;

/// EE Kernel thread creation descriptor (`t_ee_thread` in `kernel.h`, exact 36-byte ABI).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EeThreadAttr {
    pub status: i32,           // 0x00
    pub func: u32,             // 0x04
    pub stack: u32,            // 0x08
    pub stack_size: i32,       // 0x0C
    pub gp_reg: u32,           // 0x10
    pub initial_priority: i32, // 0x14
    pub current_priority: i32, // 0x18
    pub attr: u32,             // 0x1C
    pub option: u32,           // 0x20
}

/// EE Kernel thread status record (`t_ee_thread_status` in `kernel.h`, exact `0x30` = 48-byte ABI).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EeThreadStatus {
    pub status: i32,           // 0x00
    pub func: u32,             // 0x04
    pub stack: u32,            // 0x08
    pub stack_size: i32,       // 0x0C
    pub gp_reg: u32,           // 0x10
    pub initial_priority: i32, // 0x14
    pub current_priority: i32, // 0x18
    pub attr: u32,             // 0x1C
    pub option: u32,           // 0x20
    pub wait_type: u32,        // 0x24
    pub wait_id: u32,          // 0x28
    pub wakeup_count: u32,     // 0x2C
}

#[cfg(target_arch = "mips")]
core::arch::global_asm!(
    r#"
    .section .text, "ax", @progbits
    .set push
    .set noreorder

    .globl _ps2_sys_reset_ee
    .ent _ps2_sys_reset_ee
_ps2_sys_reset_ee:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x01
    .end _ps2_sys_reset_ee

    .globl _ps2_sys_create_thread
    .ent _ps2_sys_create_thread
_ps2_sys_create_thread:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x20
    .end _ps2_sys_create_thread

    .globl _ps2_sys_delete_thread
    .ent _ps2_sys_delete_thread
_ps2_sys_delete_thread:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x21
    .end _ps2_sys_delete_thread

    .globl _ps2_sys_start_thread
    .ent _ps2_sys_start_thread
_ps2_sys_start_thread:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x22
    .end _ps2_sys_start_thread

    .globl _ps2_sys_exit_thread
    .ent _ps2_sys_exit_thread
_ps2_sys_exit_thread:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x23
    .end _ps2_sys_exit_thread

    .globl _ps2_sys_exit_delete_thread
    .ent _ps2_sys_exit_delete_thread
_ps2_sys_exit_delete_thread:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x24
    .end _ps2_sys_exit_delete_thread

    .globl _ps2_sys_terminate_thread
    .ent _ps2_sys_terminate_thread
_ps2_sys_terminate_thread:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x25
    .end _ps2_sys_terminate_thread

    .globl _ps2_sys_change_thread_priority
    .ent _ps2_sys_change_thread_priority
_ps2_sys_change_thread_priority:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x29
    .end _ps2_sys_change_thread_priority

    .globl _ps2_sys_rotate_thread_ready_queue
    .ent _ps2_sys_rotate_thread_ready_queue
_ps2_sys_rotate_thread_ready_queue:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x2B
    .end _ps2_sys_rotate_thread_ready_queue

    .globl _ps2_sys_release_wait_thread
    .ent _ps2_sys_release_wait_thread
_ps2_sys_release_wait_thread:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x2D
    .end _ps2_sys_release_wait_thread

    .globl _ps2_sys_get_thread_id
    .ent _ps2_sys_get_thread_id
_ps2_sys_get_thread_id:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x2F
    .end _ps2_sys_get_thread_id

    .globl _ps2_sys_refer_thread_status
    .ent _ps2_sys_refer_thread_status
_ps2_sys_refer_thread_status:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x30
    .end _ps2_sys_refer_thread_status

    .globl _ps2_sys_sleep_thread
    .ent _ps2_sys_sleep_thread
_ps2_sys_sleep_thread:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x32
    .end _ps2_sys_sleep_thread

    .globl _ps2_sys_wakeup_thread
    .ent _ps2_sys_wakeup_thread
_ps2_sys_wakeup_thread:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x33
    .end _ps2_sys_wakeup_thread

    .globl _ps2_sys_iwakeup_thread
    .ent _ps2_sys_iwakeup_thread
_ps2_sys_iwakeup_thread:
    j       _ps2_raw_syscall
    addiu   $3, $0, -0x34
    .end _ps2_sys_iwakeup_thread

    .globl _ps2_sys_suspend_thread
    .ent _ps2_sys_suspend_thread
_ps2_sys_suspend_thread:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x37
    .end _ps2_sys_suspend_thread

    .globl _ps2_sys_resume_thread
    .ent _ps2_sys_resume_thread
_ps2_sys_resume_thread:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x39
    .end _ps2_sys_resume_thread

    .globl _ps2_sys_poll_sema
    .ent _ps2_sys_poll_sema
_ps2_sys_poll_sema:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x45
    .end _ps2_sys_poll_sema

    .globl _ps2_sys_refer_sema_status
    .ent _ps2_sys_refer_sema_status
_ps2_sys_refer_sema_status:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x47
    .end _ps2_sys_refer_sema_status

    .globl _ps2_sys_machine_type
    .ent _ps2_sys_machine_type
_ps2_sys_machine_type:
    j       _ps2_raw_syscall
    addiu   $3, $0, 0x7E
    .end _ps2_sys_machine_type
    .set pop
    "#
);

#[cfg(target_arch = "mips")]
unsafe extern "C" {
    fn _ps2_sys_reset_ee(init_bits: u32);
    fn _ps2_sys_create_thread(attr: *mut EeThreadAttr) -> i32;
    fn _ps2_sys_delete_thread(thread_id: i32) -> i32;
    fn _ps2_sys_start_thread(thread_id: i32, arg: u32) -> i32;
    fn _ps2_sys_exit_thread() -> !;
    fn _ps2_sys_exit_delete_thread() -> !;
    fn _ps2_sys_terminate_thread(thread_id: i32) -> i32;
    fn _ps2_sys_change_thread_priority(thread_id: i32, priority: i32) -> i32;
    fn _ps2_sys_rotate_thread_ready_queue(priority: i32) -> i32;
    fn _ps2_sys_release_wait_thread(thread_id: i32) -> i32;
    fn _ps2_sys_get_thread_id() -> i32;
    fn _ps2_sys_refer_thread_status(thread_id: i32, info: *mut EeThreadStatus) -> i32;
    fn _ps2_sys_sleep_thread() -> i32;
    fn _ps2_sys_wakeup_thread(thread_id: i32) -> i32;
    fn _ps2_sys_iwakeup_thread(thread_id: i32) -> i32;
    fn _ps2_sys_suspend_thread(thread_id: i32) -> i32;
    fn _ps2_sys_resume_thread(thread_id: i32) -> i32;
    fn _ps2_sys_poll_sema(sema_id: i32) -> i32;
    fn _ps2_sys_refer_sema_status(sema_id: i32, info: *mut crate::syscall::EeSemaAttr) -> i32;
    fn _ps2_sys_machine_type() -> i32;
}

#[inline]
pub fn reset_ee(init_bits: u32) {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_reset_ee(init_bits);
    }
    #[cfg(not(target_arch = "mips"))]
    let _ = init_bits;
}

/// # Safety
/// `attr` must reference valid 16-byte-aligned stack and valid entry function address + `$gp`.
#[inline]
pub unsafe fn create_thread(attr: &mut EeThreadAttr) -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_create_thread(attr as *mut EeThreadAttr)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = attr;
        1
    }
}

#[inline]
pub fn delete_thread(thread_id: i32) -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_delete_thread(thread_id)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = thread_id;
        0
    }
}

/// # Safety
/// `thread_id` must have been created by `create_thread`.
#[inline]
pub unsafe fn start_thread(thread_id: i32, arg: u32) -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_start_thread(thread_id, arg)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = (thread_id, arg);
        0
    }
}

#[inline]
pub fn exit_thread() -> ! {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_exit_thread()
    }
    #[cfg(not(target_arch = "mips"))]
    panic!("exit_thread is only valid on PS2 EE targets")
}

#[inline]
pub fn exit_delete_thread() -> ! {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_exit_delete_thread()
    }
    #[cfg(not(target_arch = "mips"))]
    panic!("exit_delete_thread is only valid on PS2 EE targets")
}

#[inline]
pub fn terminate_thread(thread_id: i32) -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_terminate_thread(thread_id)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = thread_id;
        0
    }
}

#[inline]
pub fn change_thread_priority(thread_id: i32, priority: i32) -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_change_thread_priority(thread_id, priority)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = (thread_id, priority);
        0
    }
}

#[inline]
pub fn rotate_thread_ready_queue(priority: i32) -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_rotate_thread_ready_queue(priority)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = priority;
        0
    }
}

#[inline]
pub fn release_wait_thread(thread_id: i32) -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_release_wait_thread(thread_id)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = thread_id;
        0
    }
}

#[inline]
pub fn get_thread_id() -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_get_thread_id()
    }
    #[cfg(not(target_arch = "mips"))]
    {
        0
    }
}

/// Queries thread execution status via BIOS `ReferThreadStatus`.
#[inline]
pub fn refer_thread_status(thread_id: i32, info: &mut EeThreadStatus) -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_refer_thread_status(thread_id, info as *mut EeThreadStatus)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = (thread_id, info);
        0
    }
}

#[inline]
pub fn sleep_thread() -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_sleep_thread()
    }
    #[cfg(not(target_arch = "mips"))]
    {
        0
    }
}

#[inline]
pub fn wakeup_thread(thread_id: i32) -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_wakeup_thread(thread_id)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = thread_id;
        0
    }
}

/// # Safety
/// Must be called from an interrupt/DMAC handler.
#[inline]
pub unsafe fn wake_thread_from_isr(thread_id: i32) -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_iwakeup_thread(thread_id)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = thread_id;
        0
    }
}

#[inline]
pub fn suspend_thread(thread_id: i32) -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_suspend_thread(thread_id)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = thread_id;
        0
    }
}

/// Resumes a suspended thread via BIOS syscall `ResumeThread`.
#[inline]
pub fn resume_thread(thread_id: i32) -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_resume_thread(thread_id)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = thread_id;
        0
    }
}

#[inline]
pub fn poll_sema(sema_id: i32) -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_poll_sema(sema_id)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = sema_id;
        1
    }
}

#[inline]
pub fn refer_sema_status(sema_id: i32, info: &mut crate::syscall::EeSemaAttr) -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_refer_sema_status(sema_id, info as *mut crate::syscall::EeSemaAttr)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = (sema_id, info);
        0
    }
}

#[inline]
pub fn machine_type() -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        _ps2_sys_machine_type()
    }
    #[cfg(not(target_arch = "mips"))]
    {
        0
    }
}
