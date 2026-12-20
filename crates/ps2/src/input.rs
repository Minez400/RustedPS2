//! High-level PlayStation 2 USB Keyboard & Mouse facade (`ps2::input`).

pub use ps2_io::input_usb::{
    KbdIoctl, KbdLedFlags, KbdRawKey, KbdReadMode, MouseButtons, MouseData, MouseFn,
    MouseReadMode, KBD_DEVFILE, PS2KBD_ESCAPE_KEY, PS2KBD_RAWKEY_DOWN, PS2KBD_RAWKEY_UP,
    PS2MOUSE_BIND_RPC_ID,
};

/// RAII handle to the IOP `usbkbd:dev` USB keyboard device.
pub struct UsbKeyboard {
    fd: Option<i32>,
}

impl UsbKeyboard {
    pub fn open() -> Option<Self> {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::input_usb::hw::kbd_open().map(|fd| Self { fd: Some(fd) })
        }
        #[cfg(not(target_arch = "mips"))]
        {
            None
        }
    }

    pub fn read_char(&self) -> Option<u8> {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::input_usb::hw::kbd_read_char(self.fd?)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = self.fd;
            None
        }
    }

    pub fn read_raw(&self) -> Option<KbdRawKey> {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::input_usb::hw::kbd_read_raw(self.fd?)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            None
        }
    }
}

impl Drop for UsbKeyboard {
    fn drop(&mut self) {
        #[cfg(target_arch = "mips")]
        if let Some(fd) = self.fd.take() {
            ps2_io::input_usb::hw::kbd_close(fd);
        }
    }
}

pub struct UsbMouse;

impl UsbMouse {
    pub fn init() -> bool {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::input_usb::hw::mouse_init()
        }
        #[cfg(not(target_arch = "mips"))]
        {
            false
        }
    }

    pub fn read() -> Option<MouseData> {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::input_usb::hw::mouse_read()
        }
        #[cfg(not(target_arch = "mips"))]
        {
            None
        }
    }

    pub fn set_read_mode(mode: MouseReadMode) -> bool {
        #[cfg(target_arch = "mips")]
        {
            ps2_io::input_usb::hw::mouse_set_read_mode(mode)
        }
        #[cfg(not(target_arch = "mips"))]
        {
            let _ = mode;
            false
        }
    }
}
