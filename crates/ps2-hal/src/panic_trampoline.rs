//! PlayStation 2 EE hardware crash/panic trampoline (`SetVTLBRefillHandler`, `SetVCommonHandler`,
//! DMAC Bus Error `DMAC(15)`, and dedicated 16 KB emergency stack switching).
//!
//! Keeps all low-level MIPS `global_asm!` and static crash buffers inside `ps2-hal` so higher-level
//! crates (including the `ps2` user facade) remain `#![forbid(unsafe_code)]`.

use core::cell::UnsafeCell;
use core::panic::PanicInfo;

#[cfg(target_arch = "mips")]
use crate::critical::CriticalCell;
use crate::critical::halt_forever;
use crate::panic_ctx::{try_enter_panic, PanicKind, PanicSnapshot};

/// Emergency screen renderer callback registered by the runtime (`ps2_engine::panic_screen`).
pub type PanicRenderer = fn(&PanicSnapshot) -> !;

#[cfg(target_arch = "mips")]
const PANIC_STACK_BYTES: usize = 16 * 1024;

struct SnapCell(UnsafeCell<PanicSnapshot>);
unsafe impl Sync for SnapCell {}

#[cfg_attr(target_arch = "mips", used)]
#[cfg_attr(target_arch = "mips", unsafe(export_name = "_ps2_panic_snapshot_buf"))]
static PANIC_SNAPSHOT_BUF: SnapCell = SnapCell(UnsafeCell::new(PanicSnapshot::empty()));

#[cfg(target_arch = "mips")]
#[repr(C, align(16))]
struct PanicStackBuf([u8; PANIC_STACK_BYTES]);

#[cfg(target_arch = "mips")]
struct StackCell(UnsafeCell<PanicStackBuf>);
#[cfg(target_arch = "mips")]
unsafe impl Sync for StackCell {}

#[cfg(target_arch = "mips")]
#[used]
#[unsafe(export_name = "_ps2_panic_stack")]
static PANIC_STACK: StackCell = StackCell(UnsafeCell::new(PanicStackBuf([0; PANIC_STACK_BYTES])));

#[cfg(target_arch = "mips")]
#[repr(transparent)]
struct Stage1GuardWord(UnsafeCell<u32>);
#[cfg(target_arch = "mips")]
unsafe impl Sync for Stage1GuardWord {}

/// Re-entrancy latch checked by `_ps2_exc_stage1_trampoline` in Kernel Mode (`EXL=1`) before
/// touching `_ps2_panic_snapshot_buf`, preventing a recursive double-fault from clobbering the
/// first crash snapshot.
#[cfg(target_arch = "mips")]
#[used]
#[unsafe(export_name = "_ps2_exc_stage1_entered")]
static EXC_STAGE1_ENTERED: Stage1GuardWord = Stage1GuardWord(UnsafeCell::new(0));

#[cfg(target_arch = "mips")]
#[inline(always)]
fn mark_stage1_entered() {
    // Safety: Volatile store to a static `u32` word read in Kernel Mode by `_ps2_exc_stage1_trampoline`.
    unsafe {
        core::ptr::write_volatile(EXC_STAGE1_ENTERED.0.get(), 1);
    }
}

#[cfg(target_arch = "mips")]
static HANDLERS_INSTALLED: CriticalCell<bool> = CriticalCell::new(false);

#[cfg(target_arch = "mips")]
static CACHED_EE_RAM_BYTES: CriticalCell<u32> = CriticalCell::new(32 * 1024 * 1024);

#[cfg(target_arch = "mips")]
static REGISTERED_RENDERER: CriticalCell<Option<PanicRenderer>> = CriticalCell::new(None);

#[cfg(target_arch = "mips")]
fn mark_installed_once() -> bool {
    HANDLERS_INSTALLED.with(|installed| {
        if *installed {
            false
        } else {
            *installed = true;
            true
        }
    })
}

#[cfg(target_arch = "mips")]
fn invoke_renderer(snap: &PanicSnapshot) -> ! {
    if let Some(renderer) = REGISTERED_RENDERER.get() {
        renderer(snap)
    }
    halt_forever()
}

#[cfg(target_arch = "mips")]
core::arch::global_asm!(
    r#"
    .section .text, "ax", @progbits
    .set push
    .set noreorder
    .set noat

    # Stage-1 EE Level-1 CPU Exception Trampoline (runs in Kernel Mode, EXL=1).
    # Uses ONLY $k0/$k1 to check recursive double-fault latch `_ps2_exc_stage1_entered`,
    # preserve faulting GPRs + COP0 state into `_ps2_panic_snapshot_buf`, switch $sp to the
    # dedicated 16 KB `_ps2_panic_stack`, reload `_gp`, and transition cleanly back to User
    # Mode (EXL=0, EIE=0) via `sync.p; eret` into `_ps2_exc_stage2_entry`.
    .globl _ps2_exc_stage1_trampoline
    .ent _ps2_exc_stage1_trampoline
_ps2_exc_stage1_trampoline:
    lui     $k0, %hi(_ps2_exc_stage1_entered)
    addiu   $k0, $k0, %lo(_ps2_exc_stage1_entered)
    lw      $k1, 0($k0)
    bne     $k1, $0, 1f
    nop
    addiu   $k1, $0, 1
    sw      $k1, 0($k0)

    lui     $k0, %hi(_ps2_panic_snapshot_buf)
    addiu   $k0, $k0, %lo(_ps2_panic_snapshot_buf)
    sw      $0,    0($k0)
    sw      $1,    4($k0)
    sw      $2,    8($k0)
    sw      $3,   12($k0)
    sw      $4,   16($k0)
    sw      $5,   20($k0)
    sw      $6,   24($k0)
    sw      $7,   28($k0)
    sw      $8,   32($k0)
    sw      $9,   36($k0)
    sw      $10,  40($k0)
    sw      $11,  44($k0)
    sw      $12,  48($k0)
    sw      $13,  52($k0)
    sw      $14,  56($k0)
    sw      $15,  60($k0)
    sw      $16,  64($k0)
    sw      $17,  68($k0)
    sw      $18,  72($k0)
    sw      $19,  76($k0)
    sw      $20,  80($k0)
    sw      $21,  84($k0)
    sw      $22,  88($k0)
    sw      $23,  92($k0)
    sw      $24,  96($k0)
    sw      $25, 100($k0)
    sw      $28, 112($k0)
    sw      $29, 116($k0)
    sw      $30, 120($k0)
    sw      $31, 124($k0)
    mfc0    $k1, $13
    sw      $k1, 128($k0)
    mfc0    $k1, $12
    sw      $k1, 132($k0)
    mfc0    $k1, $14
    sw      $k1, 136($k0)
    mfc0    $k1, $8
    sw      $k1, 140($k0)

    lui     $sp, %hi(_ps2_panic_stack)
    addiu   $sp, $sp, %lo(_ps2_panic_stack)
    addiu   $sp, $sp, 16368
    lui     $gp, %hi(_gp)
    addiu   $gp, $gp, %lo(_gp)

    mfc0    $k1, $12
    lui     $k0, 0xFFFE
    ori     $k0, $k0, 0xFFE3
    and     $k1, $k1, $k0
    ori     $k1, $k1, 0x0012
    mtc0    $k1, $12
    lui     $k0, %hi(_ps2_exc_stage2_entry)
    addiu   $k0, $k0, %lo(_ps2_exc_stage2_entry)
    mtc0    $k0, $14
    .word   0x0000040F
    .word   0x42000018
    nop
1:
    # Recursive double-fault while already panicking: mask EIE and spin safely in Kernel Mode.
    mfc0    $k1, $12
    lui     $k0, 0xFFFE
    ori     $k0, $k0, 0xFFFF
    and     $k1, $k1, $k0
    mtc0    $k1, $12
    .word   0x0000040F
2:
    nop
    nop
    b       2b
    nop
    .end _ps2_exc_stage1_trampoline

    # User-mode stack switch helper (preserving $a0 = *const PanicSnapshot) before rendering.
    .globl _ps2_panic_switch_stack_and_render
    .ent _ps2_panic_switch_stack_and_render
_ps2_panic_switch_stack_and_render:
    lui     $sp, %hi(_ps2_panic_stack)
    addiu   $sp, $sp, %lo(_ps2_panic_stack)
    addiu   $sp, $sp, 16368
    lui     $gp, %hi(_gp)
    addiu   $gp, $gp, %lo(_gp)
    j       _ps2_panic_render_trampoline
    nop
    .end _ps2_panic_switch_stack_and_render

    # Kernel/ISR -> User Mode transition via `sync.p; eret` for `dmac_bus_err_isr`, preserving
    # `$a0` (*const PanicSnapshot) so all BIOS syscalls (`SetGsCrt`/`FlushCache`) run in User Mode.
    .globl _ps2_panic_eret_user_and_render
    .ent _ps2_panic_eret_user_and_render
_ps2_panic_eret_user_and_render:
    lui     $sp, %hi(_ps2_panic_stack)
    addiu   $sp, $sp, %lo(_ps2_panic_stack)
    addiu   $sp, $sp, 16368
    lui     $gp, %hi(_gp)
    addiu   $gp, $gp, %lo(_gp)
    mfc0    $k1, $12
    lui     $k0, 0xFFFE
    ori     $k0, $k0, 0xFFE3
    and     $k1, $k1, $k0
    ori     $k1, $k1, 0x0012
    mtc0    $k1, $12
    lui     $k0, %hi(_ps2_panic_render_trampoline)
    addiu   $k0, $k0, %lo(_ps2_panic_render_trampoline)
    mtc0    $k0, $14
    .word   0x0000040F
    .word   0x42000018
    nop
    .end _ps2_panic_eret_user_and_render
    .set pop
    "#
);

#[cfg(target_arch = "mips")]
unsafe extern "C" {
    fn _ps2_exc_stage1_trampoline();
    fn _ps2_panic_switch_stack_and_render(snap: *const PanicSnapshot) -> !;
    fn _ps2_panic_eret_user_and_render(snap: *const PanicSnapshot) -> !;
}

#[cfg(target_arch = "mips")]
#[unsafe(no_mangle)]
pub extern "C" fn _ps2_panic_render_trampoline(snap: *const PanicSnapshot) -> ! {
    // Safety: `snap` points to static `PANIC_SNAPSHOT_BUF` after single-entry panic gate.
    invoke_renderer(unsafe { &*snap })
}

#[cfg(target_arch = "mips")]
#[unsafe(no_mangle)]
pub extern "C" fn _ps2_exc_stage2_entry() -> ! {
    if !try_enter_panic() {
        halt_forever();
    }
    // Safety: single-entry panic gate guarantees exclusive access to `PANIC_SNAPSHOT_BUF`.
    let snap = unsafe { &mut *PANIC_SNAPSHOT_BUF.0.get() };
    snap.kind = PanicKind::CpuException;
    snap.exc_code = ((snap.cause >> 2) & 0x1F) as u8;
    invoke_renderer(snap)
}

#[cfg(target_arch = "mips")]
unsafe extern "C" fn dmac_bus_err_isr(_cause: i32) -> i32 {
    let ram_bytes = CACHED_EE_RAM_BYTES.get();
    let dmac_snap = crate::dmac::hw::snapshot_bus_error(ram_bytes);

    // Quiesce ALL 10 DMAC channels + clear BEIS before leaving ISR so the fault cannot re-fire.
    crate::dmac::hw::quiesce_all_channels();

    if !try_enter_panic() {
        halt_forever();
    }
    mark_stage1_entered();

    // Safety: single-entry panic gate guarantees exclusive access to `PANIC_SNAPSHOT_BUF`.
    let snap = unsafe { &mut *PANIC_SNAPSHOT_BUF.0.get() };
    snap.clear_in_place();
    snap.kind = PanicKind::DmacBusError;
    snap.d_stat = dmac_snap.d_stat;
    snap.d_ctrl = dmac_snap.d_ctrl;
    snap.fault_ch_idx = dmac_snap.fault_ch_idx;
    snap.fault_ch_chcr = dmac_snap.fault_ch_chcr;
    snap.fault_ch_madr = dmac_snap.fault_ch_madr;
    snap.fault_ch_tadr = dmac_snap.fault_ch_tadr;
    snap.fault_ch_qwc = dmac_snap.fault_ch_qwc;
    snap.set_msg("Illegal DMA access detected by EE DMAC controller (BEIS).");

    // Exit BIOS INT1 Kernel mode cleanly into User Mode on `PANIC_STACK` before calling `SetGsCrt`.
    unsafe { _ps2_panic_eret_user_and_render(snap as *const PanicSnapshot) }
}

#[cfg(target_arch = "mips")]
#[inline(always)]
fn read_caller_regs() -> (u32, u32, u32) {
    let sp: u32;
    let ra: u32;
    let gp: u32;
    unsafe {
        core::arch::asm!(
            ".set push",
            ".set noat",
            "move {0}, $29",
            "move {1}, $31",
            "move {2}, $28",
            ".set pop",
            out(reg) sp,
            out(reg) ra,
            out(reg) gp,
            options(nomem, nostack)
        );
    }
    (sp, ra, gp)
}

/// Installs PS2 EE CPU exception vectors (`SetVTLBRefillHandler` / `SetVCommonHandler`)
/// and the EE DMAC Bus Error (`DMAC(15)`) interrupt handler. Safe and idempotent.
pub fn install_crash_handlers(renderer: PanicRenderer) {
    #[cfg(not(target_arch = "mips"))]
    let _ = renderer;

    #[cfg(target_arch = "mips")]
    {
        REGISTERED_RENDERER.set(Some(renderer));
        if !mark_installed_once() {
            return;
        }
        use crate::syscall::{
            add_dmac_handler, get_memory_size, set_vcommon_handler, set_vtlb_refill_handler,
            DMAC_BUS_ERR,
        };

        let _ = PANIC_STACK.0.get();
        CACHED_EE_RAM_BYTES.set(get_memory_size() as u32);
        let handler_addr = _ps2_exc_stage1_trampoline as *const () as usize;
        unsafe {
            // Level-1 TLB Refill vectors (Mod, Load/IFetch, Store)
            for cause in [1i32, 2, 3] {
                set_vtlb_refill_handler(cause, handler_addr);
            }
            // Level-1 Common exception vectors (never touch 0 = Int or 8 = Syscall)
            for cause in [1i32, 2, 3, 4, 5, 6, 7, 9, 10, 11, 12, 13] {
                set_vcommon_handler(cause, handler_addr);
            }
            let _ = add_dmac_handler(DMAC_BUS_ERR, dmac_bus_err_isr, 0);
        }
    }
}

/// Captures caller registers (on MIPS), populates the static `PanicSnapshot`, switches to the
/// dedicated 16 KB emergency stack, and invokes `renderer`.
#[inline(never)]
pub fn enter_rust_panic(info: &PanicInfo<'_>, renderer: PanicRenderer) -> ! {
    #[cfg(target_arch = "mips")]
    let (caller_sp, caller_ra, caller_gp) = read_caller_regs();

    if !try_enter_panic() {
        halt_forever();
    }
    #[cfg(target_arch = "mips")]
    {
        REGISTERED_RENDERER.set(Some(renderer));
        mark_stage1_entered();
    }
    // Safety: `try_enter_panic()` guarantees exclusive single-entry access to `PANIC_SNAPSHOT_BUF`.
    let snap = unsafe { &mut *PANIC_SNAPSHOT_BUF.0.get() };
    snap.clear_in_place();
    snap.kind = PanicKind::RustPanic;
    if let Some(loc) = info.location() {
        snap.set_file(loc.file());
        snap.line = loc.line();
        snap.col = loc.column();
    }
    snap.write_msg_fmt(format_args!("{}", info.message()));
    #[cfg(target_arch = "mips")]
    {
        snap.gprs[28] = caller_gp;
        snap.gprs[29] = caller_sp;
        snap.gprs[31] = caller_ra;
        unsafe { _ps2_panic_switch_stack_and_render(snap as *const PanicSnapshot) }
    }
    #[cfg(not(target_arch = "mips"))]
    {
        renderer(snap)
    }
}

/// Captures a fatal application error snapshot and invokes `renderer` on the emergency stack.
#[inline(never)]
pub fn enter_fatal_error(origin: &str, detail: &str, renderer: PanicRenderer) -> ! {
    #[cfg(target_arch = "mips")]
    let (caller_sp, caller_ra, caller_gp) = read_caller_regs();

    if !try_enter_panic() {
        halt_forever();
    }
    #[cfg(target_arch = "mips")]
    {
        REGISTERED_RENDERER.set(Some(renderer));
        mark_stage1_entered();
    }
    // Safety: `try_enter_panic()` guarantees exclusive single-entry access to `PANIC_SNAPSHOT_BUF`.
    let snap = unsafe { &mut *PANIC_SNAPSHOT_BUF.0.get() };
    snap.clear_in_place();
    snap.kind = PanicKind::FatalError;
    snap.set_file(origin);
    snap.set_msg(detail);
    #[cfg(target_arch = "mips")]
    {
        snap.gprs[28] = caller_gp;
        snap.gprs[29] = caller_sp;
        snap.gprs[31] = caller_ra;
        unsafe { _ps2_panic_switch_stack_and_render(snap as *const PanicSnapshot) }
    }
    #[cfg(not(target_arch = "mips"))]
    {
        renderer(snap)
    }
}
