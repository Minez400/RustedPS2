#![forbid(unsafe_code)]

pub mod decoder;
pub mod elf32;
pub mod patch;
pub mod rules;

pub use elf32::CheckError;
pub use patch::{legalize_r5900_elf_in_place, LegalizeStats};
pub use rules::{verify_elf_bytes, VerificationReport, Violation};
