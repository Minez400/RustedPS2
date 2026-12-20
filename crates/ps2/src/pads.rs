//! Extended PlayStation 2 DualShock 2, pressure sensitivity, rumble, and Multitap facade (`ps2::pads`).

pub use ps2_io::pad::{PadButtons, PadState, PadStatusRaw};
pub use ps2_io::pad_ext::{
    MTAPSERV_GET_CONNECTION, MTAPSERV_PORT_CLOSE, MTAPSERV_PORT_OPEN,
};

#[inline]
pub fn open_multitap(port: i32) -> bool {
    #[cfg(target_arch = "mips")]
    {
        ps2_io::pad_ext::hw::mtap_open_port(port)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = port;
        false
    }
}

#[inline]
pub fn close_multitap(port: i32) -> bool {
    #[cfg(target_arch = "mips")]
    {
        ps2_io::pad_ext::hw::mtap_close_port(port)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = port;
        false
    }
}

#[inline]
pub fn has_multitap(port: i32) -> bool {
    #[cfg(target_arch = "mips")]
    {
        ps2_io::pad_ext::hw::mtap_is_connected(port)
    }
    #[cfg(not(target_arch = "mips"))]
    {
        let _ = port;
        false
    }
}
