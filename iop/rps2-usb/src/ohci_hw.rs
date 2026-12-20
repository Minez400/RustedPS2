//! Low-level PlayStation 2 IOP USB 1.1 OHCI 1.0a Host Controller driver (`OHCI_BASE = 0xBF80_1600`).

use core::ptr;

use ps2_iop::hw::{mmio_read32, mmio_write32, ohci, OHCI_BASE};
use ps2_iop::ring::status;
use ps2_iop::sync::IrqCell;
use ps2_iop::usb_proto::{usb_flags, UsbBulkReq, UsbControlReq, USB_MAX_XFER_BYTES};

/// Converts an IOP KSEG0/KSEG1 pointer to a 29-bit physical DMA bus address.
#[inline]
fn phys_addr<T>(p: *const T) -> u32 {
    (p as usize as u32) & 0x1FFF_FFFF
}

/// Converts a physical or KSEG0 address to an uncached KSEG1 pointer for coherent DMA polling.
#[cfg(target_arch = "mips")]
#[inline]
fn uncached_mut<T>(p: *mut T) -> *mut T {
    (((p as usize) & 0x1FFF_FFFF) | 0xA000_0000) as *mut T
}

#[cfg(not(target_arch = "mips"))]
#[inline]
fn uncached_mut<T>(p: *mut T) -> *mut T {
    p
}

#[cfg(target_arch = "mips")]
#[inline]
fn uncached_phys_u32(phys: u32) -> *mut u32 {
    ((phys & 0x1FFF_FFFF) | 0xA000_0000) as *mut u32
}

#[inline]
fn delay_us(us: i32) {
    #[cfg(target_arch = "mips")]
    unsafe {
        let _ = crate::thbase::delay_thread(us);
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = us;
    }
}

#[inline]
fn flush_cache() {
    #[cfg(target_arch = "mips")]
    unsafe {
        crate::loadcore::flush_dcache();
    }
}

/// Copies `len` bytes from a 4-byte-aligned uncached KSEG1 DMA buffer using 32-bit word loads.
unsafe fn copy_from_uncached_aligned(dst: &mut [u8], unc_src: *const u8) {
    let len = dst.len();
    let words = len / 4;
    let src32 = unc_src.cast::<u32>();
    for w in 0..words {
        let bytes = ptr::read_volatile(src32.add(w)).to_le_bytes();
        let base = w * 4;
        dst[base] = bytes[0];
        dst[base + 1] = bytes[1];
        dst[base + 2] = bytes[2];
        dst[base + 3] = bytes[3];
    }
    let rem_start = words * 4;
    for i in rem_start..len {
        dst[i] = ptr::read_volatile(unc_src.add(i));
    }
}

/// Direction-specific payload buffer passed from RPC dispatch into OHCI transfer routines,
/// eliminating aliasing whether `data == out` or `data != out`.
pub enum UsbIoBuf<'a> {
    Out(&'a [u8]),
    In(&'a mut [u8]),
}

/// Shared ISR/driver synchronization state protected by `IrqCell` (prevents `&mut` aliasing with IRQ 22).
pub struct OhciIrqState {
    pub hcca_phys: u32,
    pub irq_count: u32,
    pub xfer_sema: i32,
}

pub static OHCI_IRQ: IrqCell<OhciIrqState> = IrqCell::new(OhciIrqState {
    hcca_phys: 0,
    irq_count: 0,
    xfer_sema: -1,
});

/// 16-byte aligned OHCI Endpoint Descriptor (ED).
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct OhciEd {
    pub flags: u32,
    pub tail_p: u32,
    pub head_p: u32,
    pub next_ed: u32,
}

/// 16-byte aligned OHCI General Transfer Descriptor (TD).
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct OhciTd {
    pub flags: u32,
    pub cbp: u32,
    pub next_td: u32,
    pub be: u32,
}

/// Zero-initialized `.bss` OHCI DMA memory pool (zero bytes in compiled IRX).
///
/// `hcca_raw` is 512 bytes so a strictly 256-byte-aligned physical HCCA window can always be
/// carved at runtime regardless of the 16-byte-aligned module load address assigned by `loadcore`.
#[repr(C, align(16))]
pub struct OhciDmaPool {
    pub hcca_raw: [u8; 512],
    pub ed: OhciEd,
    pub tds: [OhciTd; 4],
    pub setup_buf: [u8; 16],
    pub data_buf: [u8; USB_MAX_XFER_BYTES],
}

impl OhciDmaPool {
    pub const fn zeroed() -> Self {
        const ZERO_TD: OhciTd = OhciTd {
            flags: 0,
            cbp: 0,
            next_td: 0,
            be: 0,
        };
        Self {
            hcca_raw: [0; 512],
            ed: OhciEd {
                flags: 0,
                tail_p: 0,
                head_p: 0,
                next_ed: 0,
            },
            tds: [ZERO_TD; 4],
            setup_buf: [0; 16],
            data_buf: [0; USB_MAX_XFER_BYTES],
        }
    }

    /// Returns the runtime-guaranteed 256-byte-aligned physical address for the 256-byte HCCA.
    #[inline]
    pub fn aligned_hcca_phys(&self) -> u32 {
        (phys_addr(self.hcca_raw.as_ptr()) + 255) & !255
    }
}

pub struct OhciDriver {
    pub ready: bool,
    pub hc_revision: u32,
    pub num_ports: u16,
    pub xfer_count: u32,
}

/// Handles OHCI IRQ 22 (clears HCCA DoneHead on WDH, acknowledges status bits, and wakes `xfer_sema`).
#[cfg(target_arch = "mips")]
pub fn handle_ohci_irq() {
    let (hcca_phys, sema) = OHCI_IRQ.with::<crate::intrman::IrqCtrl, _>(|st| {
        st.irq_count = st.irq_count.wrapping_add(1);
        (st.hcca_phys, st.xfer_sema)
    });
    unsafe {
        let st = mmio_read32(OHCI_BASE + ohci::HC_INTERRUPT_STATUS);
        if (st & ohci::INTR_WDH) != 0 && hcca_phys != 0 {
            // Clear `hcca->done_head` (+0x84) before acknowledging WDH per OHCI 1.0a spec.
            ptr::write_volatile(uncached_phys_u32(hcca_phys + 0x84), 0);
        }
        if st != 0 {
            mmio_write32(OHCI_BASE + ohci::HC_INTERRUPT_STATUS, st);
        }
        if sema >= 0 && (st & (ohci::INTR_WDH | ohci::INTR_SF | ohci::INTR_RHSC)) != 0 {
            let _ = crate::thsemap::i_signal_sema(sema);
        }
    }
}

impl OhciDriver {
    pub const fn new() -> Self {
        Self {
            ready: false,
            hc_revision: 0,
            num_ports: 0,
            xfer_count: 0,
        }
    }

    #[inline]
    pub fn irq_count(&self) -> u32 {
        OHCI_IRQ.with::<crate::intrman::IrqCtrl, _>(|st| st.irq_count)
    }

    /// Stage 1: resets the OHCI controller and programs HCCA & timing with interrupts masked.
    /// Must be followed by IRQ 22 registration and [`Self::enable_operational`].
    pub fn prepare_hardware(&mut self, pool: &mut OhciDmaPool) -> bool {
        unsafe {
            let rev = mmio_read32(OHCI_BASE + ohci::HC_REVISION);
            if rev == 0 || rev == 0xFFFF_FFFF {
                return false;
            }
            self.hc_revision = rev;

            // Mask all interrupts and stop list processing before issuing HCR.
            mmio_write32(OHCI_BASE + ohci::HC_INTERRUPT_DISABLE, 0xFFFF_FFFF);
            let cur_ctl = mmio_read32(OHCI_BASE + ohci::HC_CONTROL);
            mmio_write32(OHCI_BASE + ohci::HC_CONTROL, cur_ctl & !0x3C);
            delay_us(2_000);

            mmio_write32(OHCI_BASE + ohci::HC_COMMAND_STATUS, ohci::CMD_HCR);
            mmio_write32(OHCI_BASE + ohci::HC_CONTROL, 0);
            for _ in 0..1000 {
                if (mmio_read32(OHCI_BASE + ohci::HC_COMMAND_STATUS) & ohci::CMD_HCR) == 0 {
                    break;
                }
                delay_us(10);
            }

            // Zero the runtime-aligned 256-byte HCCA window in uncached RAM so OHCI DMA never
            // reads stale interrupt-ED pointers or writes outside `pool.hcca_raw`.
            let hcca_phys = pool.aligned_hcca_phys();
            OHCI_IRQ.with::<crate::intrman::IrqCtrl, _>(|st| st.hcca_phys = hcca_phys);
            #[cfg(target_arch = "mips")]
            {
                let hcca_uc = uncached_phys_u32(hcca_phys);
                for i in 0..64 {
                    ptr::write_volatile(hcca_uc.add(i), 0);
                }
            }
            flush_cache();

            mmio_write32(OHCI_BASE + ohci::HC_HCCA, hcca_phys);
            mmio_write32(OHCI_BASE + ohci::HC_CONTROL_HEAD_ED, 0);
            mmio_write32(OHCI_BASE + ohci::HC_CONTROL_CURRENT_ED, 0);
            mmio_write32(OHCI_BASE + ohci::HC_BULK_HEAD_ED, 0);
            mmio_write32(OHCI_BASE + ohci::HC_BULK_CURRENT_ED, 0);

            // Exact PlayStation 2 OHCI 1.0a frame interval (1 ms) & periodic start (90%).
            mmio_write32(OHCI_BASE + ohci::HC_FM_INTERVAL, 0x2778_2EDF);
            mmio_write32(OHCI_BASE + ohci::HC_PERIODIC_START, 0x2A2F);

            let rh_a = mmio_read32(OHCI_BASE + ohci::HC_RH_DESCRIPTOR_A);
            self.num_ports = ((rh_a & 0xFF) as u16).clamp(1, 2);
            mmio_write32(OHCI_BASE + ohci::HC_INTERRUPT_STATUS, 0xFFFF_FFFF);
        }
        true
    }

    /// Stage 2: enables OHCI interrupts, enters Operational state, and powers on root hub ports.
    /// Must be called only AFTER `irq::USB_OHCI` handler has been registered.
    pub fn enable_operational(&mut self) {
        unsafe {
            mmio_write32(
                OHCI_BASE + ohci::HC_INTERRUPT_ENABLE,
                ohci::INTR_MIE | ohci::INTR_WDH | ohci::INTR_RHSC,
            );
            mmio_write32(
                OHCI_BASE + ohci::HC_CONTROL,
                ohci::CTRL_HCFS_OPERATIONAL | ohci::CTRL_CLE | ohci::CTRL_BLE | ohci::CTRL_CBSR_1_4,
            );
            mmio_write32(OHCI_BASE + ohci::HC_RH_STATUS, ohci::RHS_LPSC);
            for p in 0..usize::from(self.num_ports) {
                mmio_write32(OHCI_BASE + ohci::HC_RH_PORT_STATUS_0 + p * 4, ohci::RHPS_PPS);
            }
        }
        self.ready = true;
    }

    /// Stops OHCI list processing, disables interrupts, and places HC in USBReset state (rollback safety).
    #[cfg(target_arch = "mips")]
    pub fn stop_hardware(&mut self) {
        self.ready = false;
        unsafe {
            mmio_write32(OHCI_BASE + ohci::HC_INTERRUPT_DISABLE, 0xFFFF_FFFF);
            mmio_write32(OHCI_BASE + ohci::HC_CONTROL, 0);
            mmio_write32(OHCI_BASE + ohci::HC_CONTROL_HEAD_ED, 0);
            mmio_write32(OHCI_BASE + ohci::HC_CONTROL_CURRENT_ED, 0);
            mmio_write32(OHCI_BASE + ohci::HC_BULK_HEAD_ED, 0);
            mmio_write32(OHCI_BASE + ohci::HC_BULK_CURRENT_ED, 0);
            mmio_write32(OHCI_BASE + ohci::HC_INTERRUPT_STATUS, 0xFFFF_FFFF);
        }
    }

    pub fn read_control(&self) -> u32 {
        unsafe { mmio_read32(OHCI_BASE + ohci::HC_CONTROL) }
    }

    pub fn read_port_status(&self, port: usize) -> u32 {
        if port >= usize::from(self.num_ports) {
            return 0;
        }
        unsafe { mmio_read32(OHCI_BASE + ohci::HC_RH_PORT_STATUS_0 + port * 4) }
    }

    /// Resets and enables root hub port `port` (`0` or `1`), verifying device presence and `TRSTRCY` (10 ms).
    pub fn port_reset(&self, port: usize) -> Result<u32, i32> {
        if !self.ready || port >= usize::from(self.num_ports) {
            return Err(status::ERR_HARDWARE);
        }
        let reg = OHCI_BASE + ohci::HC_RH_PORT_STATUS_0 + port * 4;
        unsafe {
            if (mmio_read32(reg) & ohci::RHPS_CCS) == 0 {
                return Err(status::ERR_HARDWARE);
            }
            mmio_write32(reg, ohci::RHPS_PRS);
            for _ in 0..100 {
                let st = mmio_read32(reg);
                if (st & ohci::RHPS_PRSC) != 0 {
                    mmio_write32(reg, ohci::RHPS_PRSC);
                    // USB 1.1 §7.1.7.3 TRSTRCY: minimum 10 ms reset recovery before first SETUP packet.
                    delay_us(10_000);
                    return Ok(mmio_read32(reg));
                }
                delay_us(1_000);
            }
            Err(status::ERR_BUSY)
        }
    }

    /// Safely unlinks `pool.ed` from the Control or Bulk list per OHCI 1.0a §5.2.7.1.2:
    /// sets `ED.sKip`, disables `CLE`/`BLE`, waits for the next Start-of-Frame (`INTR_SF`) so HC
    /// finishes any in-flight reference to `pool.ed`/`pool.tds`, clears list registers, and re-enables.
    unsafe fn unlink_ed_safely(&self, pool: &mut OhciDmaPool, is_control: bool) {
        let unc_ed = uncached_mut(&mut pool.ed);
        let cur_flags = ptr::read_volatile(ptr::addr_of!((*unc_ed).flags));
        ptr::write_volatile(ptr::addr_of_mut!((*unc_ed).flags), cur_flags | ohci::ED_SKIP);

        let list_bit = if is_control { ohci::CTRL_CLE } else { ohci::CTRL_BLE };
        let ctl = mmio_read32(OHCI_BASE + ohci::HC_CONTROL);
        mmio_write32(OHCI_BASE + ohci::HC_CONTROL, ctl & !list_bit);

        // Wait for one Start-of-Frame boundary (<= 1 ms) so HC drops any cached ED/TD pointer.
        mmio_write32(OHCI_BASE + ohci::HC_INTERRUPT_STATUS, ohci::INTR_SF);
        for _ in 0..30 {
            if (mmio_read32(OHCI_BASE + ohci::HC_INTERRUPT_STATUS) & ohci::INTR_SF) != 0 {
                mmio_write32(OHCI_BASE + ohci::HC_INTERRUPT_STATUS, ohci::INTR_SF);
                break;
            }
            delay_us(100);
        }

        if is_control {
            mmio_write32(OHCI_BASE + ohci::HC_CONTROL_HEAD_ED, 0);
            mmio_write32(OHCI_BASE + ohci::HC_CONTROL_CURRENT_ED, 0);
        } else {
            mmio_write32(OHCI_BASE + ohci::HC_BULK_HEAD_ED, 0);
            mmio_write32(OHCI_BASE + ohci::HC_BULK_CURRENT_ED, 0);
        }

        // Re-enable list processing for subsequent transfers.
        mmio_write32(OHCI_BASE + ohci::HC_CONTROL, ctl | list_bit);
    }

    #[inline]
    fn sanitize_mps(req_mps: u16, is_low_speed: bool) -> u32 {
        if is_low_speed {
            u32::from(if req_mps == 0 { 8 } else { req_mps.min(8) })
        } else {
            u32::from(if req_mps == 0 { 8 } else { req_mps.min(64) })
        }
    }

    /// Executes a synchronous OHCI Control transfer (SETUP + optional DATA + STATUS).
    pub fn control_xfer(
        &mut self,
        pool: &mut OhciDmaPool,
        req: &UsbControlReq,
        mut io_buf: UsbIoBuf<'_>,
    ) -> Result<(u16, u8), i32> {
        if !self.ready {
            return Err(status::ERR_HARDWARE);
        }
        let data_len = usize::from(req.data_len);
        let buf_len = match &io_buf {
            UsbIoBuf::Out(s) => s.len(),
            UsbIoBuf::In(s) => s.len(),
        };
        if data_len > USB_MAX_XFER_BYTES || data_len > buf_len {
            return Err(status::ERR_TOO_LARGE);
        }
        let dir_in = (req.flags & usb_flags::DIR_IN) != 0;
        let is_low_speed = (req.flags & usb_flags::LOW_SPEED) != 0;
        let low_speed = if is_low_speed { 1u32 << 13 } else { 0 };
        let mps = Self::sanitize_mps(req.max_packet, is_low_speed);

        pool.setup_buf[..8].copy_from_slice(&req.setup);
        if let UsbIoBuf::Out(src) = &io_buf {
            if data_len > 0 {
                pool.data_buf[..data_len].copy_from_slice(&src[..data_len]);
            }
        }

        let setup_phys = phys_addr(pool.setup_buf.as_ptr());
        let data_phys = phys_addr(pool.data_buf.as_ptr());
        let td1_phys = phys_addr(&pool.tds[1]);
        let td2_phys = phys_addr(&pool.tds[2]);
        let td3_phys = phys_addr(&pool.tds[3]);

        let status_dir_bits: u32 = if data_len > 0 && dir_in { 1 << 19 } else { 2 << 19 };

        // Intermediate TDs use DI=7 (no IRQ); the FINAL TD uses DI=0 so OHCI raises `INTR_WDH`
        // immediately upon completion and retires HcDoneHead cleanly.
        let tail_phys = if data_len > 0 {
            let data_dir_bits: u32 = if dir_in { 2 << 19 } else { 1 << 19 };
            pool.tds[0] = OhciTd {
                flags: 0xF000_0000 | (2 << 24) | (7 << 21),
                cbp: setup_phys,
                next_td: td1_phys,
                be: setup_phys + 7,
            };
            pool.tds[1] = OhciTd {
                flags: 0xF000_0000 | (3 << 24) | (7 << 21) | data_dir_bits | (1 << 18),
                cbp: data_phys,
                next_td: td2_phys,
                be: data_phys + (data_len as u32) - 1,
            };
            pool.tds[2] = OhciTd {
                flags: 0xF000_0000 | (3 << 24) | status_dir_bits, // DI = 0
                cbp: 0,
                next_td: td3_phys,
                be: 0,
            };
            td3_phys
        } else {
            pool.tds[0] = OhciTd {
                flags: 0xF000_0000 | (2 << 24) | (7 << 21),
                cbp: setup_phys,
                next_td: td1_phys,
                be: setup_phys + 7,
            };
            pool.tds[1] = OhciTd {
                flags: 0xF000_0000 | (3 << 24) | status_dir_bits, // DI = 0
                cbp: 0,
                next_td: td2_phys,
                be: 0,
            };
            td2_phys
        };

        let ed_flags = u32::from(req.dev_addr & 0x7F)
            | (u32::from(req.endpoint & 0x0F) << 7)
            | low_speed
            | (mps << 16);
        pool.ed = OhciEd {
            flags: ed_flags,
            tail_p: tail_phys,
            head_p: phys_addr(&pool.tds[0]),
            next_ed: 0,
        };
        flush_cache();

        let td_count = if data_len > 0 { 3 } else { 2 };
        let (cc, _) = self.run_ed_list(pool, true, td_count, req.timeout_ms.clamp(10, 2000))?;
        let actual = if data_len > 0 && cc == 0 {
            if let UsbIoBuf::In(dst) = &mut io_buf {
                let td1 = unsafe { ptr::read_volatile(uncached_mut(&mut pool.tds[1])) };
                let got = if td1.cbp == 0 {
                    data_len
                } else {
                    (td1.cbp.saturating_sub(data_phys) as usize).min(data_len)
                };
                unsafe {
                    copy_from_uncached_aligned(
                        &mut dst[..got],
                        uncached_mut(pool.data_buf.as_mut_ptr()),
                    );
                }
                got as u16
            } else {
                data_len as u16
            }
        } else {
            0
        };
        self.xfer_count = self.xfer_count.wrapping_add(1);
        Ok((actual, cc))
    }

    /// Executes a synchronous OHCI Bulk/Interrupt IN or OUT transfer.
    pub fn bulk_xfer(
        &mut self,
        pool: &mut OhciDmaPool,
        req: &UsbBulkReq,
        mut io_buf: UsbIoBuf<'_>,
    ) -> Result<(u16, u8, u8), i32> {
        if !self.ready {
            return Err(status::ERR_HARDWARE);
        }
        let data_len = usize::from(req.data_len);
        let buf_len = match &io_buf {
            UsbIoBuf::Out(s) => s.len(),
            UsbIoBuf::In(s) => s.len(),
        };
        if data_len == 0 || data_len > USB_MAX_XFER_BYTES || data_len > buf_len {
            return Err(status::ERR_TOO_LARGE);
        }
        let dir_in = (req.flags & usb_flags::DIR_IN) != 0;
        let is_low_speed = (req.flags & usb_flags::LOW_SPEED) != 0;
        let low_speed = if is_low_speed { 1u32 << 13 } else { 0 };
        let toggle_bit = if (req.flags & usb_flags::DATA1_TOGGLE) != 0 {
            2u32
        } else {
            0u32
        };
        let mps = Self::sanitize_mps(req.max_packet, is_low_speed);

        if let UsbIoBuf::Out(src) = &io_buf {
            pool.data_buf[..data_len].copy_from_slice(&src[..data_len]);
        }

        let data_phys = phys_addr(pool.data_buf.as_ptr());
        let dir_bits: u32 = if dir_in { 2 << 19 } else { 1 << 19 };
        let td1_phys = phys_addr(&pool.tds[1]);

        // Final (single) TD has DI=0 so OHCI immediately raises `INTR_WDH` upon completion.
        pool.tds[0] = OhciTd {
            flags: 0xF000_0000 | dir_bits | (1 << 18),
            cbp: data_phys,
            next_td: td1_phys,
            be: data_phys + (data_len as u32) - 1,
        };
        let ed_flags = u32::from(req.dev_addr & 0x7F)
            | (u32::from(req.endpoint & 0x0F) << 7)
            | low_speed
            | (mps << 16);
        pool.ed = OhciEd {
            flags: ed_flags,
            tail_p: td1_phys,
            head_p: phys_addr(&pool.tds[0]) | toggle_bit,
            next_ed: 0,
        };
        flush_cache();

        let (cc, next_toggle) = self.run_ed_list(pool, false, 1, req.timeout_ms.clamp(10, 2000))?;
        let actual = if cc == 0 {
            if let UsbIoBuf::In(dst) = &mut io_buf {
                let td0 = unsafe { ptr::read_volatile(uncached_mut(&mut pool.tds[0])) };
                let got = if td0.cbp == 0 {
                    data_len
                } else {
                    (td0.cbp.saturating_sub(data_phys) as usize).min(data_len)
                };
                unsafe {
                    copy_from_uncached_aligned(
                        &mut dst[..got],
                        uncached_mut(pool.data_buf.as_mut_ptr()),
                    );
                }
                got as u16
            } else {
                data_len as u16
            }
        } else {
            0
        };
        self.xfer_count = self.xfer_count.wrapping_add(1);
        Ok((actual, cc, next_toggle))
    }

    fn run_ed_list(
        &self,
        pool: &mut OhciDmaPool,
        is_control: bool,
        td_count: usize,
        timeout_ms: u32,
    ) -> Result<(u8, u8), i32> {
        let ed_phys = phys_addr(&pool.ed);
        let unc_ed = uncached_mut(&mut pool.ed);
        let sema = OHCI_IRQ.with::<crate::intrman::IrqCtrl, _>(|st| st.xfer_sema);
        unsafe {
            #[cfg(target_arch = "mips")]
            if sema >= 0 {
                while crate::thsemap::poll_sema(sema) == 0 {}
                // Enable 1 ms Start-of-Frame wakeup alongside WDH so wait_sema never deadlocks on stall/unplug.
                mmio_write32(OHCI_BASE + ohci::HC_INTERRUPT_ENABLE, ohci::INTR_SF);
            }

            if is_control {
                mmio_write32(OHCI_BASE + ohci::HC_CONTROL_CURRENT_ED, 0);
                mmio_write32(OHCI_BASE + ohci::HC_CONTROL_HEAD_ED, ed_phys);
                mmio_write32(OHCI_BASE + ohci::HC_COMMAND_STATUS, ohci::CMD_CLF);
            } else {
                mmio_write32(OHCI_BASE + ohci::HC_BULK_CURRENT_ED, 0);
                mmio_write32(OHCI_BASE + ohci::HC_BULK_HEAD_ED, ed_phys);
                mmio_write32(OHCI_BASE + ohci::HC_COMMAND_STATUS, ohci::CMD_BLF);
            }

            // Up to `timeout_ms` iterations (each WDH wakes immediately; SF provides a 1 ms timeout tick).
            let max_waits = if sema >= 0 {
                timeout_ms.max(10)
            } else {
                timeout_ms.saturating_mul(2).max(20)
            };
            for _ in 0..max_waits {
                let ed = ptr::read_volatile(unc_ed);
                let head_addr = ed.head_p & !0xF;
                let halted = (ed.head_p & 1) != 0;
                if head_addr == ed.tail_p || halted {
                    let next_toggle = ((ed.head_p >> 1) & 1) as u8;
                    if sema >= 0 {
                        mmio_write32(OHCI_BASE + ohci::HC_INTERRUPT_DISABLE, ohci::INTR_SF);
                    }
                    self.unlink_ed_safely(pool, is_control);

                    let scan = td_count.min(pool.tds.len());
                    let mut cc = 0u8;
                    for i in 0..scan {
                        let td = ptr::read_volatile(uncached_mut(&mut pool.tds[i]));
                        let td_cc = ((td.flags >> 28) & 0xF) as u8;
                        if td_cc != 0 {
                            cc = td_cc;
                            break;
                        }
                    }
                    if cc == 0 && halted {
                        cc = 0x04; // OHCI STALL fallback if ED halted without non-zero CC
                    }
                    return Ok((cc, next_toggle));
                }
                #[cfg(target_arch = "mips")]
                if sema >= 0 {
                    let _ = crate::thsemap::wait_sema(sema);
                    continue;
                }
                delay_us(500);
            }

            if sema >= 0 {
                mmio_write32(OHCI_BASE + ohci::HC_INTERRUPT_DISABLE, ohci::INTR_SF);
            }
            self.unlink_ed_safely(pool, is_control);
            Err(status::ERR_BUSY)
        }
    }
}
