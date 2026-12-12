//! NVIDIA fan control through NVML (driver R520 or newer, administrator): a fixed speed on
//! every fan of the card, and `nvmlDeviceSetDefaultFanSpeed_v2` to hand it back.

use std::ffi::{CString, c_void};

use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

use super::GpuFan;

type Dev = *mut c_void;

const LIBS: [&str; 2] = [
    "nvml.dll",
    r"C:\Program Files\NVIDIA Corporation\NVSMI\nvml.dll",
];

fn sym<T: Copy>(lib: &str, name: &str) -> Option<T> {
    let w = crate::wide(lib);
    let h = unsafe { LoadLibraryW(w.as_ptr()) };
    if h.is_null() {
        return None;
    }
    let c = CString::new(name).ok()?;
    let f = unsafe { GetProcAddress(h, c.as_ptr().cast()) }?;
    Some(unsafe { std::mem::transmute_copy(&f) })
}

pub struct NvmlFan {
    dev: Dev,
    fans: u32,
    range: (u32, u32),
    set: unsafe extern "C" fn(Dev, u32, u32) -> i32,
    default: unsafe extern "C" fn(Dev, u32) -> i32,
    last: Option<u32>,
    touched: bool,
}

impl NvmlFan {
    /// The NVML device whose name is part of `name` (the DXGI adapter name).
    pub fn open(name: &str) -> Option<Self> {
        let lib = *LIBS
            .iter()
            .find(|l| sym::<*const c_void>(l, "nvmlInit_v2").is_some())?;
        let init: unsafe extern "C" fn() -> i32 = sym(lib, "nvmlInit_v2")?;
        let count: unsafe extern "C" fn(*mut u32) -> i32 = sym(lib, "nvmlDeviceGetCount_v2")?;
        let by_index: unsafe extern "C" fn(u32, *mut Dev) -> i32 =
            sym(lib, "nvmlDeviceGetHandleByIndex_v2")?;
        let get_name: unsafe extern "C" fn(Dev, *mut u8, u32) -> i32 =
            sym(lib, "nvmlDeviceGetName")?;
        let num_fans: unsafe extern "C" fn(Dev, *mut u32) -> i32 =
            sym(lib, "nvmlDeviceGetNumFans")?;
        let min_max: unsafe extern "C" fn(Dev, *mut u32, *mut u32) -> i32 =
            sym(lib, "nvmlDeviceGetMinMaxFanSpeed")?;
        let set = sym(lib, "nvmlDeviceSetFanSpeed_v2")?;
        let default = sym(lib, "nvmlDeviceSetDefaultFanSpeed_v2")?;
        unsafe {
            if init() != 0 {
                return None;
            }
            let mut n = 0;
            if count(&mut n) != 0 {
                return None;
            }
            let dev = (0..n).find_map(|i| {
                let mut dev = std::ptr::null_mut();
                let mut buf = [0u8; 96];
                if by_index(i, &mut dev) != 0 || get_name(dev, buf.as_mut_ptr(), 96) != 0 {
                    return None;
                }
                let end = buf.iter().position(|&c| c == 0).unwrap_or(96);
                let found = String::from_utf8_lossy(&buf[..end]);
                name.contains(found.trim()).then_some(dev)
            })?;
            let mut fans = 0;
            if num_fans(dev, &mut fans) != 0 || fans == 0 {
                return None;
            }
            let (mut lo, mut hi) = (0, 100);
            if min_max(dev, &mut lo, &mut hi) != 0 || hi <= lo {
                (lo, hi) = (30, 100);
            }
            Some(Self {
                dev,
                fans,
                range: (lo, hi),
                set,
                default,
                last: None,
                touched: false,
            })
        }
    }
}

impl GpuFan for NvmlFan {
    fn backend(&self) -> &'static str {
        "NVML"
    }

    fn set_percent(&mut self, percent: f32) -> Result<(), String> {
        let speed = (percent.round().max(0.0) as u32).clamp(self.range.0, self.range.1);
        if self.last == Some(speed) {
            return Ok(());
        }
        self.touched = true;
        for fan in 0..self.fans {
            let code = unsafe { (self.set)(self.dev, fan, speed) };
            if code != 0 {
                return Err(format!("NVML error {code}"));
            }
        }
        self.last = Some(speed);
        Ok(())
    }

    fn restore(&mut self) {
        if self.touched {
            for fan in 0..self.fans {
                unsafe { (self.default)(self.dev, fan) };
            }
            self.touched = false;
            self.last = None;
        }
    }
}

impl Drop for NvmlFan {
    fn drop(&mut self) {
        self.restore();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    thread_local! {
        static CALLS: RefCell<Vec<(&'static str, u32, u32)>> = const { RefCell::new(Vec::new()) };
        static RESULT: Cell<i32> = const { Cell::new(0) };
    }

    unsafe extern "C" fn set(_: Dev, fan: u32, speed: u32) -> i32 {
        CALLS.with(|c| c.borrow_mut().push(("set", fan, speed)));
        RESULT.with(Cell::get)
    }

    unsafe extern "C" fn default(_: Dev, fan: u32) -> i32 {
        CALLS.with(|c| c.borrow_mut().push(("default", fan, 0)));
        0
    }

    fn fan() -> NvmlFan {
        CALLS.with(|c| c.borrow_mut().clear());
        RESULT.with(|r| r.set(0));
        NvmlFan {
            dev: std::ptr::null_mut(),
            fans: 2,
            range: (30, 100),
            set,
            default,
            last: None,
            touched: false,
        }
    }

    fn calls() -> Vec<(&'static str, u32, u32)> {
        CALLS.with(|c| c.borrow_mut().drain(..).collect())
    }

    #[test]
    fn every_fan_gets_the_clamped_speed_once() {
        let mut f = fan();
        f.set_percent(54.6).unwrap();
        assert_eq!(calls(), [("set", 0, 55), ("set", 1, 55)]);
        f.set_percent(55.4).unwrap();
        assert!(calls().is_empty());
        f.set_percent(10.0).unwrap();
        f.set_percent(0.0).unwrap();
        assert_eq!(calls(), [("set", 0, 30), ("set", 1, 30)]);
    }

    #[test]
    fn restore_hands_back_only_after_a_write() {
        let mut f = fan();
        f.restore();
        assert!(calls().is_empty());
        f.set_percent(80.0).unwrap();
        calls();
        drop(f);
        assert_eq!(calls(), [("default", 0, 0), ("default", 1, 0)]);
    }

    #[test]
    fn driver_error_is_reported_retried_and_still_restored() {
        let mut f = fan();
        RESULT.with(|r| r.set(4));
        assert_eq!(f.set_percent(60.0), Err("NVML error 4".into()));
        RESULT.with(|r| r.set(0));
        calls();
        f.set_percent(60.0).unwrap();
        assert_eq!(calls().len(), 2);
        f.restore();
        assert_eq!(calls().len(), 2);
    }
}
