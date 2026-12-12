//! SETTControl hardware access: PawnIO transport, ISA bus lock, Super I/O detection and
//! control, CPU and GPU temperatures, graphics card fan control.

pub mod cputemp;
pub mod error;
pub mod gpu;
#[cfg(windows)]
pub mod gpufan;
#[cfg(windows)]
pub mod hardware;
#[cfg(windows)]
pub mod isa;
pub mod lpc;
pub mod pawnio;
pub mod report;

pub use error::HwError;

/// NUL-terminated UTF-16 for Win32 `W` functions.
#[cfg(windows)]
pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
