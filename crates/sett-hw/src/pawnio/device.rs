//! The real PawnIO driver, reached through `\\?\GLOBALROOT\Device\PawnIO`.

use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;

use super::{Executor, decode_output, encode_input};
use crate::{error::HwError, wide};

/// PawnIO.Modules 0.2.12 `LpcIO` (LGPL-2.1, see `assets/pawnio/COPYING.LGPL-2.1`).
pub const LPCIO_MODULE: &[u8] = include_bytes!("../../assets/pawnio/LpcIO.bin");
/// PawnIO.Modules 0.2.12 `IntelMSR` (LGPL-2.1).
pub const INTEL_MSR_MODULE: &[u8] = include_bytes!("../../assets/pawnio/IntelMSR.bin");
/// PawnIO.Modules 0.2.12 `AMDFamily17` (LGPL-2.1).
pub const AMD17_MODULE: &[u8] = include_bytes!("../../assets/pawnio/AMDFamily17.bin");

const IOCTL_PIO_LOAD_BINARY: u32 = 0xA1B2_2084;
const IOCTL_PIO_EXECUTE_FN: u32 = 0xA1B2_2104;

/// One open PawnIO handle with one module loaded.
pub struct PawnIo {
    handle: HANDLE,
}

impl PawnIo {
    pub fn open(module: &[u8]) -> Result<Self, HwError> {
        let path = wide(r"\\?\GLOBALROOT\Device\PawnIO");
        let handle = unsafe {
            CreateFileW(
                path.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                0,
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(HwError::Win32 {
                op: "open PawnIO device",
                code: unsafe { GetLastError() },
            });
        }
        let pio = PawnIo { handle };
        let mut returned = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                handle,
                IOCTL_PIO_LOAD_BINARY,
                module.as_ptr().cast(),
                module.len() as u32,
                null_mut(),
                0,
                &mut returned,
                null_mut(),
            )
        };
        if ok == 0 {
            return Err(HwError::Win32 {
                op: "load PawnIO module",
                code: unsafe { GetLastError() },
            });
        }
        Ok(pio)
    }
}

impl Executor for PawnIo {
    fn exec(&mut self, func: &str, args: &[u64], out_len: usize) -> Result<Vec<u64>, HwError> {
        let input = encode_input(func, args)?;
        let mut output = vec![0u8; out_len * 8];
        let out_ptr = if output.is_empty() {
            null_mut()
        } else {
            output.as_mut_ptr().cast()
        };
        let mut returned = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                self.handle,
                IOCTL_PIO_EXECUTE_FN,
                input.as_ptr().cast(),
                input.len() as u32,
                out_ptr,
                output.len() as u32,
                &mut returned,
                null_mut(),
            )
        };
        if ok == 0 {
            return Err(HwError::Exec {
                func: func.to_owned(),
                code: unsafe { GetLastError() },
            });
        }
        decode_output(func, &output[..returned as usize], out_len)
    }
}

impl Drop for PawnIo {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.handle) };
    }
}
