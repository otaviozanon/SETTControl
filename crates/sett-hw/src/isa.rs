//! The machine-wide ISA bus mutex shared with LibreHardwareMonitor, HWiNFO and others.

use std::ptr::null;

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};

use crate::{error::HwError, wide};

const ISA_BUS: &str = r"Global\Access_ISABUS.HTP.Method";
const PCI_BUS: &str = r"Global\Access_PCI";

/// A machine-wide bus mutex (ISA or PCI) shared with LibreHardwareMonitor, HWiNFO and others.
pub struct IsaMutex {
    handle: HANDLE,
}

impl IsaMutex {
    /// Creates the ISA bus mutex, or opens it when another tool already did.
    pub fn open() -> Result<Self, HwError> {
        Self::named(ISA_BUS)
    }

    /// The PCI config-space mutex, required around AMD SMN reads.
    pub fn open_pci() -> Result<Self, HwError> {
        Self::named(PCI_BUS)
    }

    fn named(name: &str) -> Result<Self, HwError> {
        let name = wide(name);
        let handle = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
        if handle.is_null() {
            return Err(HwError::Win32 {
                op: "open bus mutex",
                code: unsafe { GetLastError() },
            });
        }
        Ok(Self { handle })
    }

    /// Holds the bus until the guard drops. An abandoned mutex counts as acquired.
    pub fn lock(&self, timeout_ms: u32) -> Result<IsaGuard<'_>, HwError> {
        match unsafe { WaitForSingleObject(self.handle, timeout_ms) } {
            WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(IsaGuard { mutex: self }),
            WAIT_TIMEOUT => Err(HwError::Timeout("ISA bus mutex")),
            _ => Err(HwError::Win32 {
                op: "wait ISA bus mutex",
                code: unsafe { GetLastError() },
            }),
        }
    }
}

impl Drop for IsaMutex {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.handle) };
    }
}

pub struct IsaGuard<'a> {
    mutex: &'a IsaMutex,
}

impl Drop for IsaGuard<'_> {
    fn drop(&mut self) {
        unsafe { ReleaseMutex(self.mutex.handle) };
    }
}
