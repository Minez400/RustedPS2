#![no_std]
#![no_main]
#![cfg_attr(target_arch = "mips", feature(asm_experimental_arch))]

//! RustedPS2 Pure-Rust SPU2 AutoDMA PCM Streaming IOP Driver (`rps2-audio.irx`).
//!
//! Exposes the standard `AUDSRV` SIFRPC server (`0x0870_884E`) backed directly by
//! BIOS `rom0:LIBSD` Core 1 looped AutoDMA (`48 kHz` 16-bit stereo hardware output)
//! with a 64 KB IOP ring buffer and linear-interpolated upsampling for `8..=48 kHz`
//! mono or stereo PCM streams.

mod spu2_dma;

use core::ffi::c_void;
use core::panic::PanicInfo;
use core::ptr;

#[cfg(target_arch = "mips")]
use ps2_iop::kernel::{IopThreadParam, TH_ATTR_C};
use ps2_iop::ModuleStatus;
use spu2_dma::AUDIO_BUFS;
#[cfg(target_arch = "mips")]
use spu2_dma::{
    compute_step_q16, libsd, reset_ring_state, ring_free, ring_used, start_spu2_hw, stop_spu2_hw,
    AUDIO_CTRL, DEFAULT_PRIME_THRESHOLD, DMA_BUF_BYTES, MAX_PRIME_THRESHOLD, RING_CAP, RING_MASK,
    RPC_BUF_BYTES, RPC_QUEUE, RPC_SERVER,
};

ps2_iop::iop_module!(b"rps2_audio\0", 1, 0);
ps2_iop::use_intrman!();
ps2_iop::use_thbase!();
ps2_iop::use_thsemap!();
ps2_iop::use_sifcmd!();
ps2_iop::use_stdio!();

const AUDSRV_SID: u32 = 0x0870_884E;
const FN_INIT: i32 = 0x0000;
const FN_QUIT: i32 = 0x0001;
const FN_FORMAT_OK: i32 = 0x0002;
const FN_SET_FORMAT: i32 = 0x0003;
const FN_PLAY_AUDIO: i32 = 0x0004;
const FN_STOP_AUDIO: i32 = 0x0006;
const FN_SET_VOLUME: i32 = 0x0007;
const FN_SET_THRESHOLD: i32 = 0x0008;
const FN_AVAILABLE: i32 = 0x001A;
const FN_QUEUED: i32 = 0x001B;

#[inline]
fn write_i32_reply(buf: *mut u8, val: i32) -> *mut c_void {
    unsafe { ptr::write(buf.cast::<i32>(), val) };
    buf.cast()
}

extern "C" fn rpc_handler(func_id: i32, data: *mut c_void, size: i32) -> *mut c_void {
    let buf = unsafe { ptr::addr_of_mut!((*AUDIO_BUFS.as_ptr()).rpc_buf).cast::<u8>() };

    #[cfg(target_arch = "mips")]
    unsafe {
        let rx_size = if size < 0 { 0usize } else { (size as usize).min(RPC_BUF_BYTES) };
        let words = data.cast::<u32>();
        match func_id {
            FN_INIT => write_i32_reply(buf, start_spu2_hw()),
            FN_QUIT => {
                stop_spu2_hw();
                write_i32_reply(buf, 0)
            }
            FN_FORMAT_OK => {
                if data.is_null() || rx_size < 12 {
                    return write_i32_reply(buf, 0);
                }
                let freq = ptr::read_unaligned(words);
                let bits = ptr::read_unaligned(words.add(1));
                let ch = ptr::read_unaligned(words.add(2));
                let ok = bits == 16 && (1..=2).contains(&ch) && (8_000..=48_000).contains(&freq);
                write_i32_reply(buf, if ok { 1 } else { 0 })
            }
            FN_SET_FORMAT => {
                if data.is_null() || rx_size < 12 {
                    return write_i32_reply(buf, -1);
                }
                let freq = ptr::read_unaligned(words);
                let bits = ptr::read_unaligned(words.add(1));
                let ch = ptr::read_unaligned(words.add(2));
                if bits != 16 || !(1..=2).contains(&ch) || !(8_000..=48_000).contains(&freq) {
                    return write_i32_reply(buf, -1);
                }
                let step = compute_step_q16(freq);
                AUDIO_CTRL.with::<intrman::IrqCtrl, _>(|st| {
                    st.sample_rate = freq;
                    st.step_q16 = step;
                    st.channels = ch;
                    reset_ring_state(st);
                });
                write_i32_reply(buf, 0)
            }
            FN_PLAY_AUDIO => {
                if data.is_null() || rx_size < 4 {
                    return write_i32_reply(buf, -1);
                }
                let max_payload = rx_size.saturating_sub(4).min(RPC_BUF_BYTES - 4);
                let req_len = (ptr::read_unaligned(words) as usize).min(max_payload);
                if req_len == 0 {
                    return write_i32_reply(buf, 0);
                }
                let src = data.cast::<u8>().add(4);

                // Phase 1 (short critical section): snapshot head/free/epoch without masking IRQs during copy.
                let (head, copy, epoch) = AUDIO_CTRL.with::<intrman::IrqCtrl, _>(|st| {
                    let free = ring_free(st.r_head, st.r_tail);
                    let frame_bytes = (st.channels.clamp(1, 2) as usize) * 2; // 2 or 4 (power of two)
                    let aligned = req_len.min(free) & !(frame_bytes - 1);
                    (st.r_head, aligned, st.reset_epoch)
                });
                if copy == 0 {
                    return write_i32_reply(buf, 0);
                }

                // Phase 2 (IRQs enabled): SPSC copy into free region `[head..tail)` untouched by feeder.
                let ring_ptr = ptr::addr_of_mut!((*AUDIO_BUFS.as_ptr()).ring).cast::<u8>();
                let first = copy.min(RING_CAP - head);
                if first > 0 {
                    ptr::copy_nonoverlapping(src, ring_ptr.add(head), first);
                }
                let rem = copy - first;
                if rem > 0 {
                    ptr::copy_nonoverlapping(src.add(first), ring_ptr, rem);
                }

                // Phase 3 (short critical section): publish `r_head` iff no stop/format reset intervened.
                let committed = AUDIO_CTRL.with::<intrman::IrqCtrl, _>(|st| {
                    if st.reset_epoch == epoch {
                        st.r_head = (head + copy) & RING_MASK;
                        copy
                    } else {
                        0
                    }
                });
                write_i32_reply(buf, committed as i32)
            }
            FN_STOP_AUDIO => {
                AUDIO_CTRL.with::<intrman::IrqCtrl, _>(reset_ring_state);
                // Zero 4 KB DMA buffer with IRQs enabled (feeder outputs silence while `priming == true`).
                let dma_ptr = ptr::addr_of_mut!((*AUDIO_BUFS.as_ptr()).dma_buf).cast::<u8>();
                ptr::write_bytes(dma_ptr, 0, DMA_BUF_BYTES);
                write_i32_reply(buf, 0)
            }
            FN_SET_VOLUME => {
                if data.is_null() || rx_size < 4 {
                    return write_i32_reply(buf, -1);
                }
                // Clamp u32 BEFORE truncating to u16 so values >= 0x10000 saturate to max instead of muting.
                let gain = ptr::read_unaligned(words).min(0x3FFF) as u16;
                let started = AUDIO_CTRL.with::<intrman::IrqCtrl, _>(|st| {
                    st.volume_spu2 = gain;
                    st.hw_started
                });
                if started {
                    let bvol = gain << 1;
                    libsd::sce_sd_set_param(libsd::SD_PARAM_BVOLL | 1, bvol);
                    libsd::sce_sd_set_param(libsd::SD_PARAM_BVOLR | 1, bvol);
                }
                write_i32_reply(buf, 0)
            }
            FN_SET_THRESHOLD => {
                if data.is_null() || rx_size < 4 {
                    return write_i32_reply(buf, -1);
                }
                let req = ptr::read_unaligned(words) as usize;
                let clamped = if req == 0 {
                    DEFAULT_PRIME_THRESHOLD
                } else {
                    req.clamp(1024, MAX_PRIME_THRESHOLD)
                };
                AUDIO_CTRL.with::<intrman::IrqCtrl, _>(|st| {
                    st.prime_threshold = clamped;
                });
                write_i32_reply(buf, 0)
            }
            FN_AVAILABLE => {
                let avail = AUDIO_CTRL.with::<intrman::IrqCtrl, _>(|st| ring_free(st.r_head, st.r_tail));
                write_i32_reply(buf, avail as i32)
            }
            FN_QUEUED => {
                let queued = AUDIO_CTRL.with::<intrman::IrqCtrl, _>(|st| ring_used(st.r_head, st.r_tail));
                write_i32_reply(buf, queued as i32)
            }
            _ => write_i32_reply(buf, -1),
        }
    }

    #[cfg(not(target_arch = "mips"))]
    {
        let _ = (func_id, data, size);
        write_i32_reply(buf, -1)
    }
}

extern "C" fn audio_server_thread(_arg: *mut c_void) {
    #[cfg(target_arch = "mips")]
    unsafe {
        let thid = thbase::get_thread_id();
        let q = (*RPC_QUEUE.as_ptr()).as_mut_ptr();
        let srv = (*RPC_SERVER.as_ptr()).as_mut_ptr();
        let buf = ptr::addr_of_mut!((*AUDIO_BUFS.as_ptr()).rpc_buf).cast::<c_void>();
        sifcmd::sif_init_rpc(0);
        sifcmd::sif_set_rpc_queue(q, thid);
        sifcmd::sif_register_rpc(
            srv,
            AUDSRV_SID,
            rpc_handler,
            buf,
            ptr::null_mut(),
            ptr::null_mut(),
            q,
        );
        sifcmd::sif_rpc_loop(q);
    }
}

#[no_mangle]
#[link_section = ".text.startup"]
pub extern "C" fn _start(_argc: i32, _argv: *const *const u8) -> i32 {
    #[cfg(target_arch = "mips")]
    unsafe {
        let param = IopThreadParam {
            attr: TH_ATTR_C,
            option: 0,
            entry: audio_server_thread,
            stack_size: 2048,
            priority: 0x20,
        };
        let thid = thbase::create_thread(&param);
        if thid <= 0 {
            return ModuleStatus::NoResident.as_raw();
        }
        if thbase::start_thread(thid, ptr::null_mut()) != 0 {
            let _ = thbase::delete_thread(thid);
            return ModuleStatus::NoResident.as_raw();
        }
        let _ = stdio::iop_printf(
            c"[rps2_audio] resident v1.00 (SPU2 AutoDMA, sid=0x%08X)\n".as_ptr().cast(),
            AUDSRV_SID,
        );
    }
    ModuleStatus::Resident.as_raw()
}

#[panic_handler]
fn panic_halt(_info: &PanicInfo<'_>) -> ! {
    loop {
        ps2_iop::hw::delay_nops(16);
    }
}
