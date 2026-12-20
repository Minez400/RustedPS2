//! Pure-Rust PlayStation 2 IOP Relocatable Executable (`.irx`) packager and MIPS I verifier.
//!
//! Converts a `rust-lld --emit-relocs` MIPS I ELF32 linked at virtual base `0x0000_0000` into a
//! compact `.irx` binary accepted directly by the PlayStation 2 IOP module loader, and verifies
//! instruction-set legality, relocation pairing, and dynamic base-address relocation.

pub mod format;
pub mod pack;
pub mod reloc;
pub mod verify;

pub use format::{IopModHeader, IrxError};
pub use pack::{pack_elf_to_irx, IrxPackConfig, IrxPackStats};
pub use verify::{verify_irx_bytes, IrxVerifyReport};
