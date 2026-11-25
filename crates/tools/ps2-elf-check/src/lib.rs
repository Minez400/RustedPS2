pub mod decoder;
pub mod elf32;
pub mod rules;

pub use elf32::CheckError;
pub use rules::{verify_elf_bytes, VerificationReport, Violation};
