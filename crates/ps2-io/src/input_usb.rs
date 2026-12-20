//! USB Keyboard (`usbkbd:dev` FILEIO) and USB Mouse (`0x0500_C001` SIFRPC) drivers (`#![no_std]`).
//! All constants and binary structs match `ps2sdk/common/include/{ps2kbd.h, ps2mouse.h}`.

pub const KBD_DEVFILE: &str = "usbkbd:dev";
pub const PS2KBD_RAWKEY_UP: u8 = 0xF0;
pub const PS2KBD_RAWKEY_DOWN: u8 = 0xF1;
pub const PS2KBD_ESCAPE_KEY: u8 = 0x1B;

pub const PS2MOUSE_BIND_RPC_ID: u32 = 0x0500_C001;

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KbdReadMode {
    Normal = 1,
    Raw = 2,
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KbdIoctl {
    SetReadMode = 1,
    SetLeds = 2,
    SetRepeatRate = 3,
    SetKeymap = 4,
    SetCtrlMap = 5,
    SetAltMap = 6,
    SetSpecialMap = 7,
    SetBlockMode = 8,
    FlushBuffer = 9,
    ResetKeymap = 10,
}

#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KbdLedFlags(u8);

impl KbdLedFlags {
    pub const NONE: Self = Self(0);
    pub const NUM_LOCK: Self = Self(1);
    pub const CAPS_LOCK: Self = Self(2);
    pub const SCROLL_LOCK: Self = Self(4);
    pub const COMPOSE: Self = Self(8);
    pub const KANA: Self = Self(16);

    #[inline]
    pub const fn bits(self) -> u8 {
        self.0
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KbdRawKey {
    pub state: u8,
    pub key: u8,
}

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseFn {
    Read = 0x01,
    SetReadMode = 0x02,
    GetReadMode = 0x03,
    SetThres = 0x04,
    GetThres = 0x05,
    SetAccel = 0x06,
    GetAccel = 0x07,
    SetBoundary = 0x08,
    GetBoundary = 0x09,
    SetPosition = 0x0A,
    Reset = 0x0B,
    Enum = 0x0C,
    SetDblClickTime = 0x0D,
    GetDblClickTime = 0x0E,
    GetVersion = 0x20,
}

#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseReadMode {
    Diff = 0,
    Abs = 1,
}

pub struct MouseButtons;

impl MouseButtons {
    pub const LEFT: u32 = 1;
    pub const RIGHT: u32 = 2;
    pub const MIDDLE: u32 = 4;
    pub const LEFT_DBL: u32 = Self::LEFT << 8;
    pub const RIGHT_DBL: u32 = Self::RIGHT << 8;
    pub const MIDDLE_DBL: u32 = Self::MIDDLE << 8;

    #[inline]
    pub const fn has(mask: u32, flag: u32) -> bool {
        (mask & flag) == flag
    }
}

/// Binary `mouse_data` returned by `PS2MouseRead` (`16` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MouseData {
    pub x: i32,
    pub y: i32,
    pub wheel: i32,
    pub buttons: u32,
}

#[cfg(target_arch = "mips")]
pub mod hw {
    use core::ptr::{read_volatile, write_volatile};

    use super::*;
    use crate::fileio::hw::{fio_close, fio_open, fio_read};
    use crate::fileio::OpenFlags;
    use crate::sif_rpc::hw::{AlignedDmaBuf, SifRpcClient};

    static MOUSE_CLIENT: SifRpcClient = SifRpcClient::new();
    static MOUSE_BUF: AlignedDmaBuf<[u8; 128]> = AlignedDmaBuf::new([0; 128]);

    pub fn kbd_open() -> Option<i32> {
        fio_open(KBD_DEVFILE, OpenFlags::RDONLY).ok()
    }

    pub fn kbd_read_char(fd: i32) -> Option<u8> {
        let mut ch = [0u8; 1];
        if fio_read(fd, &mut ch).ok()? == 1 {
            Some(ch[0])
        } else {
            None
        }
    }

    pub fn kbd_read_raw(fd: i32) -> Option<KbdRawKey> {
        let mut raw = [0u8; 2];
        if fio_read(fd, &mut raw).ok()? == 2 {
            Some(KbdRawKey {
                state: raw[0],
                key: raw[1],
            })
        } else {
            None
        }
    }

    pub fn kbd_close(fd: i32) {
        let _ = fio_close(fd);
    }

    pub fn mouse_init() -> bool {
        MOUSE_CLIENT
            .ensure_bound(PS2MOUSE_BIND_RPC_ID, 8192)
            .unwrap_or(false)
    }

    pub fn mouse_read() -> Option<MouseData> {
        if !mouse_init() {
            return None;
        }
        MOUSE_BUF.with_uncached(|buf_uc, phys| {
            MOUSE_CLIENT
                .call_bound_uncached(MouseFn::Read as i32, phys, 128, phys, 128)
                .ok()?;
            Some(unsafe { read_volatile(buf_uc.cast::<MouseData>()) })
        })
    }

    pub fn mouse_set_read_mode(mode: MouseReadMode) -> bool {
        if !mouse_init() {
            return false;
        }
        MOUSE_BUF.with_uncached(|buf_uc, phys| {
            unsafe { write_volatile(buf_uc.cast::<u32>(), mode as u32) };
            MOUSE_CLIENT
                .call_bound_uncached(MouseFn::SetReadMode as i32, phys, 128, phys, 128)
                .is_ok()
        })
    }
}
