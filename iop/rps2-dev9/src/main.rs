#![no_std]
#![no_main]
#![cfg_attr(target_arch = "mips", feature(asm_experimental_arch))]

//! RustedPS2 DEV9 / SPEED Expansion Bay Driver (`rps2-dev9.irx`).
//!
//! Pure-Rust `#![no_std]` foundation driver for the PlayStation 2 Expansion Bay:
//! - Detects the SPEED ASIC revision & capabilities (`SMAP` Ethernet, `ATA` HDD).
//! - Multiplexes hardware IRQ 13 across up to 8 registered sub-drivers via interrupt bitmasks.
//! - Implements the 93C46 serial EEPROM bit-bang reader for factory Ethernet MAC extraction.
//! - Exports the resident `rps2dev9` (v1.00) library for RustedPS2's native SMAP and ATA IRXs.

use core::ffi::c_void;
use core::panic::PanicInfo;
use core::ptr;

use ps2_iop::abi::IopExportTable;
use ps2_iop::hw::{
    delay_nops, irq, mmio_read16, mmio_read8, mmio_write16, mmio_write8, speed, DEV9_CTRL_BASE,
    DEV9_REG_POWER, DEV9_REG_REV, EXP_BAY_BASE,
};
use ps2_iop::sync::{IopBorrowCell, IrqCell};
use ps2_iop::{version_bcd, ModuleStatus};

ps2_iop::iop_module!(b"rps2_dev9\0", 1, 0);
ps2_iop::use_loadcore!();
ps2_iop::use_intrman!();
ps2_iop::use_thbase!();
ps2_iop::use_stdio!();

const MAX_IRQ_SLOTS: usize = 8;

/// Sub-driver interrupt callback signature invoked on matching SPEED IRQ bits.
pub type Dev9IrqCb = extern "C" fn(active_bits: u16) -> i32;

#[derive(Clone, Copy)]
struct IrqSlot {
    mask: u16,
    cb: Option<Dev9IrqCb>,
}

impl IrqSlot {
    const EMPTY: Self = Self { mask: 0, cb: None };
}

struct Dev9State {
    hw_rev: u16,
    caps: u16,
    intr_mask: u16,
    slots: [IrqSlot; MAX_IRQ_SLOTS],
}

static DEV9_STATE: IrqCell<Dev9State> = IrqCell::new(Dev9State {
    hw_rev: 0,
    caps: 0,
    intr_mask: 0,
    slots: [IrqSlot::EMPTY; MAX_IRQ_SLOTS],
});

static EEPROM_LOCK: IopBorrowCell<()> = IopBorrowCell::new(());

#[inline]
fn eeprom_delay() {
    #[cfg(target_arch = "mips")]
    unsafe {
        if intrman::query_intr_context() == 0 {
            let _ = thbase::delay_thread(1);
        } else {
            // Real MIPS I NOP loop (~1.3 us @ 36.864 MHz); never dead-code-eliminated.
            delay_nops(48);
        }
    }
    #[cfg(not(target_arch = "mips"))]
    delay_nops(4);
}

/// Bit-bangs one 16-bit word from the SPEED onboard 93C46 serial EEPROM (`word_addr` in `0..64`).
fn read_eeprom_word_hw(word_addr: u8) -> u16 {
    // Serialize concurrent callers without masking hardware IRQs during microsecond delays.
    let _guard = loop {
        if let Some(g) = EEPROM_LOCK.try_borrow_mut::<intrman::IrqCtrl>() {
            break g;
        }
        eeprom_delay();
    };

    let dir_reg = EXP_BAY_BASE + speed::PIO_DIR;
    let data_reg = EXP_BAY_BASE + speed::PIO_DATA;
    let out_pins =
        speed::PIO_EEPROM_CS | speed::PIO_EEPROM_CLK | speed::PIO_EEPROM_DIN | speed::PIO_LED;

    unsafe {
        // Preserve existing HDD/network LED bit while toggling EEPROM pins.
        let led = mmio_read8(data_reg) & speed::PIO_LED;
        mmio_write8(dir_reg, out_pins);
        mmio_write8(data_reg, led);
        eeprom_delay();

        // Start bit (1) + READ opcode (10) + 6-bit word address = 9 bits MSB first.
        let cmd: u16 = (0b110 << 6) | u16::from(word_addr & 0x3F);
        mmio_write8(data_reg, led | speed::PIO_EEPROM_CS);
        eeprom_delay();

        for bit in (0..9).rev() {
            let din = if ((cmd >> bit) & 1) != 0 {
                speed::PIO_EEPROM_DIN
            } else {
                0
            };
            mmio_write8(data_reg, led | speed::PIO_EEPROM_CS | din);
            eeprom_delay();
            mmio_write8(data_reg, led | speed::PIO_EEPROM_CS | speed::PIO_EEPROM_CLK | din);
            eeprom_delay();
        }

        // Read and discard the 93C46 trailing dummy '0' bit while CLK is still high, then drop CLK.
        let _dummy = mmio_read8(data_reg);
        eeprom_delay();
        mmio_write8(data_reg, led | speed::PIO_EEPROM_CS);
        eeprom_delay();

        let mut value = 0u16;
        for _ in 0..16 {
            mmio_write8(data_reg, led | speed::PIO_EEPROM_CS | speed::PIO_EEPROM_CLK);
            eeprom_delay();
            let sample = mmio_read8(data_reg);
            value <<= 1;
            if (sample & speed::PIO_EEPROM_DOUT) != 0 {
                value |= 1;
            }
            mmio_write8(data_reg, led | speed::PIO_EEPROM_CS);
            eeprom_delay();
        }

        mmio_write8(data_reg, led);
        mmio_write8(dir_reg, speed::PIO_LED);
        eeprom_delay();
        value
    }
}

extern "C" fn dev9_irq_handler(_arg: *mut c_void) -> i32 {
    // Snapshot pending bits and matching callbacks without holding `&mut Dev9State` across
    // external callbacks (which may call `dev9_enable_irq_mask`/`dev9_disable_irq_mask`).
    let mut dispatch = [(0u16, None::<Dev9IrqCb>); MAX_IRQ_SLOTS];
    let mut count = 0usize;

    DEV9_STATE.with::<intrman::IrqCtrl, _>(|st| {
        let stat = unsafe { mmio_read16(EXP_BAY_BASE + speed::INTR_STAT) };
        let pending = stat & st.intr_mask;
        if pending == 0 {
            return;
        }
        let mut claimed = 0u16;
        for slot in &st.slots {
            let hit = pending & slot.mask;
            if hit != 0 {
                if let Some(cb) = slot.cb {
                    claimed |= hit;
                    dispatch[count] = (hit, Some(cb));
                    count += 1;
                }
            }
        }
        // Mask any asserted SPEED IRQ bits that have no registered handler to prevent an IRQ storm.
        let unhandled = pending & !claimed;
        if unhandled != 0 {
            st.intr_mask &= !unhandled;
            unsafe {
                mmio_write16(EXP_BAY_BASE + speed::INTR_MASK, st.intr_mask);
            }
        }
    });

    for &(hit, cb) in &dispatch[..count] {
        if let Some(f) = cb {
            let _ = f(hit);
        }
    }
    1
}

extern "C" fn export_noop() -> i32 {
    0
}

extern "C" fn dev9_get_hw_rev() -> u16 {
    DEV9_STATE.with::<intrman::IrqCtrl, _>(|st| st.hw_rev)
}

extern "C" fn dev9_get_caps() -> u16 {
    DEV9_STATE.with::<intrman::IrqCtrl, _>(|st| st.caps)
}

extern "C" fn dev9_register_irq(mask: u16, cb: Dev9IrqCb) -> i32 {
    if mask == 0 {
        return -1;
    }
    DEV9_STATE.with::<intrman::IrqCtrl, _>(|st| {
        for (i, slot) in st.slots.iter_mut().enumerate() {
            if slot.cb.is_none() {
                slot.mask = mask;
                slot.cb = Some(cb);
                return i as i32;
            }
        }
        -1
    })
}

extern "C" fn dev9_enable_irq_mask(mask: u16) {
    DEV9_STATE.with::<intrman::IrqCtrl, _>(|st| {
        st.intr_mask |= mask;
        unsafe {
            mmio_write16(EXP_BAY_BASE + speed::INTR_MASK, st.intr_mask);
        }
    });
}

extern "C" fn dev9_disable_irq_mask(mask: u16) {
    DEV9_STATE.with::<intrman::IrqCtrl, _>(|st| {
        st.intr_mask &= !mask;
        unsafe {
            mmio_write16(EXP_BAY_BASE + speed::INTR_MASK, st.intr_mask);
        }
    });
}

extern "C" fn dev9_read_eeprom(word_addr: u8) -> u16 {
    read_eeprom_word_hw(word_addr)
}

extern "C" fn dev9_read_mac(out6: *mut u8) -> i32 {
    if out6.is_null() {
        return -1;
    }
    let w0 = read_eeprom_word_hw(0);
    let w1 = read_eeprom_word_hw(1);
    let w2 = read_eeprom_word_hw(2);
    let checksum = read_eeprom_word_hw(3);
    let expected = w0.wrapping_add(w1).wrapping_add(w2);
    let bytes = [
        (w0 & 0xFF) as u8,
        (w0 >> 8) as u8,
        (w1 & 0xFF) as u8,
        (w1 >> 8) as u8,
        (w2 & 0xFF) as u8,
        (w2 >> 8) as u8,
    ];
    unsafe {
        ptr::copy_nonoverlapping(bytes.as_ptr(), out6, 6);
    }
    let all_zero = bytes == [0u8; 6];
    let all_ff = bytes == [0xFFu8; 6];
    if !all_zero && !all_ff && checksum == expected {
        0
    } else {
        1
    }
}

extern "C" fn dev9_unregister_irq(slot: i32) -> i32 {
    if slot < 0 || (slot as usize) >= MAX_IRQ_SLOTS {
        return -1;
    }
    DEV9_STATE.with::<intrman::IrqCtrl, _>(|st| {
        let removed_mask = st.slots[slot as usize].mask;
        st.slots[slot as usize] = IrqSlot::EMPTY;
        // Disable any interrupt bits that belonged to this slot and are no longer handled by another slot.
        let mut still_handled = 0u16;
        for s in &st.slots {
            if s.cb.is_some() {
                still_handled |= s.mask;
            }
        }
        let orphan_bits = removed_mask & !still_handled;
        if orphan_bits != 0 {
            st.intr_mask &= !orphan_bits;
            unsafe {
                mmio_write16(EXP_BAY_BASE + speed::INTR_MASK, st.intr_mask);
            }
        }
    });
    0
}

#[used]
#[link_section = ".iop.export.rps2dev9"]
static RPS2_DEV9_EXPORTS: IopExportTable<12> = IopExportTable::new(
    "rps2dev9",
    version_bcd(1, 0),
    [
        export_noop as *const (),           // 0
        export_noop as *const (),           // 1
        export_noop as *const (),           // 2
        export_noop as *const (),           // 3
        dev9_get_hw_rev as *const (),       // 4
        dev9_get_caps as *const (),         // 5
        dev9_register_irq as *const (),     // 6
        dev9_enable_irq_mask as *const (),  // 7
        dev9_disable_irq_mask as *const (), // 8
        dev9_read_eeprom as *const (),      // 9
        dev9_read_mac as *const (),         // 10
        dev9_unregister_irq as *const (),   // 11
    ],
);

#[no_mangle]
#[link_section = ".text.startup"]
pub extern "C" fn _start(_argc: i32, _argv: *const *const u8) -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        let bus_rev = mmio_read16(DEV9_REG_REV);
        // On cold Expansion Bay boot (rev 0x3x), ensure Expansion Bay power (bit 2) and interface
        // enable (0xBF80_1460 bit 0) are active before probing SPEED/ATA.
        if (bus_rev & 0xF0) == 0x30 {
            let pwr = mmio_read16(DEV9_REG_POWER);
            if (pwr & 0x04) == 0 {
                mmio_write16(DEV9_REG_POWER, (pwr & !0x01) | 0x04);
                let _ = thbase::delay_thread(50_000);
                let c0 = mmio_read16(DEV9_CTRL_BASE);
                mmio_write16(DEV9_CTRL_BASE, c0 | 0x01);
            }
        }
        let speed_rev = mmio_read16(EXP_BAY_BASE + speed::REV_1);
        let speed_caps = mmio_read16(EXP_BAY_BASE + speed::REV_3);
        if bus_rev == 0xFFFF && speed_rev == 0xFFFF {
            let _ = stdio::iop_printf(
                c"[rps2_dev9] expansion bay absent (bus=0xFFFF speed=0xFFFF)\n"
                    .as_ptr()
                    .cast(),
            );
            return ModuleStatus::NoResident.as_raw();
        }

        // Mask all SPEED interrupt lines during initialization.
        mmio_write16(EXP_BAY_BASE + speed::INTR_MASK, 0);

        DEV9_STATE.with::<intrman::IrqCtrl, _>(|st| {
            st.hw_rev = speed_rev;
            st.caps = speed_caps;
            st.intr_mask = 0;
        });

        if loadcore::register_library_entries(RPS2_DEV9_EXPORTS.as_ptr()) != 0 {
            return ModuleStatus::NoResident.as_raw();
        }
        if intrman::register_intr_handler(irq::DEV9, 1, dev9_irq_handler, ptr::null_mut()) != 0 {
            let _ = loadcore::release_library_entries(RPS2_DEV9_EXPORTS.as_ptr());
            return ModuleStatus::NoResident.as_raw();
        }
        let _ = intrman::enable_intr(irq::DEV9);

        let _ = stdio::iop_printf(
            c"[rps2_dev9] resident v1.00 (bus=0x%04X speed=0x%04X caps=0x%04X)\n"
                .as_ptr()
                .cast(),
            u32::from(bus_rev),
            u32::from(speed_rev),
            u32::from(speed_caps),
        );
    }
    ModuleStatus::Resident.as_raw()
}

#[panic_handler]
fn panic_halt(_info: &PanicInfo<'_>) -> ! {
    loop {
        delay_nops(16);
    }
}
