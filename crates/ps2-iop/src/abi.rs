//! Binary descriptors and macros for PlayStation 2 IOP module identity, imports, and exports.

/// Magic tag marking an IOP import stub table inside `.text`.
pub const IMPORT_TABLE_MAGIC: u32 = 0x41E0_0000;
/// Magic tag marking an IOP library export table.
pub const EXPORT_TABLE_MAGIC: u32 = 0x41C0_0000;
/// First instruction word of an unlinked IOP import trampoline (`jr $ra`).
pub const STUB_JR_RA: u32 = 0x03E0_0008;
/// Base opcode for the second stub word (`addiu $zero, $zero, <ordinal>`).
pub const STUB_ORDINAL_OP: u32 = 0x2400_0000;

/// Encodes an 8-byte NUL-padded ASCII library name used by the IOP resident linker.
#[inline]
pub const fn pack_lib_name(name: &str) -> [u8; 8] {
    let bytes = name.as_bytes();
    let mut out = [0u8; 8];
    let mut i = 0usize;
    while i < bytes.len() && i < 8 {
        out[i] = bytes[i];
        i += 1;
    }
    out
}

/// Encodes one unlinked 2-word MIPS I import trampoline for function `ordinal`.
#[inline]
pub const fn encode_import_stub(ordinal: u16) -> [u32; 2] {
    [STUB_JR_RA, STUB_ORDINAL_OP | (ordinal as u32)]
}

/// Module identity record placed in `.iop.modid` and referenced by the `.iopmod` header.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct IopModuleId {
    name: *const u8,
    version: u16,
    reserved: u16,
}

impl IopModuleId {
    /// Constructs a module identity pointing to a `'static` NUL-terminated ASCII byte string.
    #[inline]
    pub const fn from_static_cstr(name: &'static [u8], version_bcd: u16) -> Self {
        assert!(
            !name.is_empty() && name[name.len() - 1] == 0,
            "IopModuleId name must be a non-empty NUL-terminated &'static [u8]"
        );
        Self {
            name: name.as_ptr(),
            version: version_bcd,
            reserved: 0,
        }
    }

    #[inline]
    pub const fn name_ptr(&self) -> *const u8 {
        self.name
    }

    #[inline]
    pub const fn version(&self) -> u16 {
        self.version
    }
}

// Safety: `from_static_cstr` guarantees `name` points to an immutable `'static` byte string.
unsafe impl Sync for IopModuleId {}

/// Binary 20-byte header preceding a resident import stub sequence.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IopImportHeader {
    pub magic: u32,
    pub prev: u32,
    pub version: u16,
    pub flags: u16,
    pub name: [u8; 8],
}

impl IopImportHeader {
    #[inline]
    pub const fn new(name: &str, version_bcd: u16) -> Self {
        Self {
            magic: IMPORT_TABLE_MAGIC,
            prev: 0,
            version: version_bcd,
            flags: 0,
            name: pack_lib_name(name),
        }
    }
}

/// Binary 20-byte header preceding a null-terminated table of exported function pointers.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IopExportHeader {
    pub magic: u32,
    pub prev: u32,
    pub version: u16,
    pub flags: u16,
    pub name: [u8; 8],
}

impl IopExportHeader {
    #[inline]
    pub const fn new(name: &str, version_bcd: u16) -> Self {
        Self {
            magic: EXPORT_TABLE_MAGIC,
            prev: 0,
            version: version_bcd,
            flags: 0,
            name: pack_lib_name(name),
        }
    }
}

/// Fixed-size export table ready to pass to `loadcore::register_library_entries`.
///
/// The final entry MUST remain null, which terminates scanning in the resident linker.
/// Using `*const ()` preserves pointer provenance so `rust-lld` emits `R_MIPS_32` relocations
/// for every exported function address automatically.
#[repr(C)]
pub struct IopExportTable<const N: usize> {
    header: IopExportHeader,
    entries: [*const (); N],
    terminator: *const (),
}

// Safety: Export tables only store `'static` immutable code addresses registered with the IOP kernel.
unsafe impl<const N: usize> Sync for IopExportTable<N> {}

impl<const N: usize> IopExportTable<N> {
    #[inline]
    pub const fn new(name: &str, version_bcd: u16, entries: [*const (); N]) -> Self {
        Self {
            header: IopExportHeader::new(name, version_bcd),
            entries,
            terminator: core::ptr::null(),
        }
    }

    #[inline]
    pub const fn header(&self) -> &IopExportHeader {
        &self.header
    }

    #[inline]
    pub fn as_ptr(&self) -> *const core::ffi::c_void {
        (self as *const Self).cast()
    }
}

/// Declares the IOP module name and BCD version in `.iop.modid` so `ps2-irx` populates `.iopmod`.
///
/// Example: `ps2_iop::iop_module!(b"rps2_core\0", 1, 0);`
#[macro_export]
macro_rules! iop_module {
    ($name_cstr:literal, $major:expr, $minor:expr) => {
        #[used]
        #[no_mangle]
        #[link_section = ".iop.modid"]
        pub static _irx_id: $crate::abi::IopModuleId =
            $crate::abi::IopModuleId::from_static_cstr($name_cstr, $crate::version_bcd($major, $minor));
    };
}

/// Declares a MIPS I resident import table inside `.iop.import.<lib>` alongside typed Rust bindings.
///
/// On MIPS targets, each function emits an exact 8-byte unlinked stub (`jr $ra; addiu $0, $0, ord`)
/// patched in-place by the PlayStation 2 IOP loader at module start time.
/// On host targets, generates safe metadata descriptors for unit testing.
#[macro_export]
macro_rules! iop_import_lib {
    (
        lib = $lib_name:literal,
        version = $ver:expr,
        ascii8 = $ascii8:literal,
        fns = [
            $(
                $ord:literal => $vis:vis fn $fn_name:ident ( $($params:tt)* ) $( -> $ret:ty )? ;
            )+
        ]
    ) => {
        #[cfg(target_arch = "mips")]
        ::core::arch::global_asm!(
            concat!(
                ".section .iop.import.", $lib_name, ", \"ax\", @progbits\n",
                ".balign 4\n",
                ".word 0x41E00000\n",
                ".word 0\n",
                ".word ", stringify!($ver), "\n",
                ".ascii \"", $ascii8, "\"\n",
                $(
                    ".globl ", stringify!($fn_name), "\n",
                    stringify!($fn_name), ":\n",
                    ".word 0x03E00008\n",
                    ".word (0x24000000 | ", stringify!($ord), ")\n",
                )+
                ".word 0\n",
                ".word 0\n",
                ".previous\n",
            )
        );

        #[cfg(target_arch = "mips")]
        extern "C" {
            $(
                $vis fn $fn_name ( $($params)* ) $( -> $ret )? ;
            )+
        }

        #[cfg(not(target_arch = "mips"))]
        #[allow(dead_code)]
        pub const IMPORT_HEADER: $crate::abi::IopImportHeader =
            $crate::abi::IopImportHeader::new($lib_name, $ver);

        #[cfg(not(target_arch = "mips"))]
        #[allow(dead_code)]
        pub const IMPORT_ORDINALS: &[(&str, u16)] = &[
            $( (stringify!($fn_name), $ord), )+
        ];
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::mem::size_of;

    #[test]
    fn header_layouts_and_stub_encoding_are_exact() {
        assert_eq!(size_of::<IopImportHeader>(), 20);
        assert_eq!(size_of::<IopExportHeader>(), 20);
        let hdr = IopImportHeader::new("loadcore", 0x0101);
        assert_eq!(hdr.magic, 0x41E0_0000);
        assert_eq!(&hdr.name, b"loadcore");
        assert_eq!(encode_import_stub(6), [0x03E0_0008, 0x2400_0006]);
    }

    #[test]
    fn pack_lib_name_zero_pads_short_names() {
        assert_eq!(&pack_lib_name("sifman"), b"sifman\0\0");
        assert_eq!(&pack_lib_name("sysmem"), b"sysmem\0\0");
    }
}
