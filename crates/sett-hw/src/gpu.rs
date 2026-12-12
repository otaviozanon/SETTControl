//! GPU temperature for every physical adapter: D3DKMT adapter perf data (any vendor, WDDM
//! 2.4+), falling back to NVML on NVIDIA. Read-only.

/// `KMTQAITYPE_ADAPTERPERFDATA` reports temperature in deci-°C; 0 means "not reported".
pub fn kmt_temp(deci_celsius: u32) -> Option<f32> {
    (deci_celsius != 0 && deci_celsius < 1500).then(|| deci_celsius as f32 / 10.0)
}

/// Skips the Microsoft Basic Render Driver (vendor 0x1414) and software adapters.
pub fn is_physical(vendor_id: u32, flags: u32) -> bool {
    const DXGI_ADAPTER_FLAG_SOFTWARE: u32 = 2;
    vendor_id != 0x1414 && flags & DXGI_ADAPTER_FLAG_SOFTWARE == 0
}

#[cfg(windows)]
mod device {
    use super::{is_physical, kmt_temp};
    use std::ffi::c_void;
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::LUID;
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    type Fn1 = unsafe extern "system" fn(*mut c_void) -> i32;

    fn proc(module: &str, name: &str) -> *mut c_void {
        let wide: Vec<u16> = module.encode_utf16().chain(std::iter::once(0)).collect();
        let lib = unsafe { LoadLibraryW(wide.as_ptr()) };
        if lib.is_null() {
            return null_mut();
        }
        let name = std::ffi::CString::new(name).expect("no NUL in symbol name");
        unsafe { GetProcAddress(lib, name.as_ptr().cast()) }
            .map_or(null_mut(), |f| f as *mut c_void)
    }

    #[repr(C)]
    struct DxgiAdapterDesc1 {
        description: [u16; 128],
        vendor_id: u32,
        device_id: u32,
        sub_sys_id: u32,
        revision: u32,
        dedicated_video_memory: usize,
        dedicated_system_memory: usize,
        shared_system_memory: usize,
        luid: LUID,
        flags: u32,
    }

    // IDXGIFactory1 vtable: IUnknown(3) + IDXGIObject(4) + IDXGIFactory(5) → EnumAdapters1 = 12.
    // IDXGIAdapter1 vtable: IUnknown(3) + IDXGIObject(4) + IDXGIAdapter(3) → GetDesc1 = 10.
    unsafe fn vcall(obj: *mut c_void, index: usize) -> *const c_void {
        unsafe { *(*(obj as *const *const *const c_void)).add(index) }
    }

    unsafe fn release(obj: *mut c_void) {
        let f: unsafe extern "system" fn(*mut c_void) -> u32 =
            unsafe { std::mem::transmute(vcall(obj, 2)) };
        unsafe { f(obj) };
    }

    fn adapters() -> Vec<(String, LUID, u32)> {
        const IID_IDXGIFACTORY1: windows_sys::core::GUID =
            windows_sys::core::GUID::from_u128(0x770aae78_f26f_4dba_a829_253c83d1b387);
        let create = proc("dxgi.dll", "CreateDXGIFactory1");
        if create.is_null() {
            return Vec::new();
        }
        let create: unsafe extern "system" fn(
            *const windows_sys::core::GUID,
            *mut *mut c_void,
        ) -> i32 = unsafe { std::mem::transmute(create) };
        let mut factory = null_mut();
        if unsafe { create(&IID_IDXGIFACTORY1, &mut factory) } < 0 || factory.is_null() {
            return Vec::new();
        }
        let enum1: unsafe extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
            unsafe { std::mem::transmute(vcall(factory, 12)) };
        let mut out = Vec::new();
        for i in 0.. {
            let mut adapter = null_mut();
            if unsafe { enum1(factory, i, &mut adapter) } < 0 || adapter.is_null() {
                break;
            }
            let get_desc: unsafe extern "system" fn(*mut c_void, *mut DxgiAdapterDesc1) -> i32 =
                unsafe { std::mem::transmute(vcall(adapter, 10)) };
            let mut desc: DxgiAdapterDesc1 = unsafe { std::mem::zeroed() };
            if unsafe { get_desc(adapter, &mut desc) } >= 0
                && is_physical(desc.vendor_id, desc.flags)
            {
                let end = desc.description.iter().position(|&c| c == 0).unwrap_or(128);
                let name = String::from_utf16_lossy(&desc.description[..end])
                    .trim()
                    .to_owned();
                out.push((name, desc.luid, desc.vendor_id));
            }
            unsafe { release(adapter) };
        }
        unsafe { release(factory) };
        out
    }

    #[repr(C)]
    struct KmtOpen {
        luid: LUID,
        adapter: u32,
    }

    #[repr(C)]
    struct KmtQuery {
        adapter: u32,
        kind: u32,
        data: *mut c_void,
        size: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct KmtPerf {
        phys_idx: u32,
        mem_freq: u64,
        max_mem_freq: u64,
        max_mem_freq_oc: u64,
        mem_bw: u64,
        pcie_bw: u64,
        fan_rpm: u32,
        power: u32,
        temperature: u32,
        power_state_override: u8,
    }

    const KMTQAITYPE_ADAPTERPERFDATA: u32 = 62;

    struct Nvml {
        get_temp: unsafe extern "system" fn(*mut c_void, i32, *mut u32) -> i32,
        device: *mut c_void,
    }

    impl Nvml {
        fn open(index: u32) -> Option<Self> {
            let mut init = proc("nvml.dll", "nvmlInit_v2");
            if init.is_null() {
                init = proc(
                    r"C:\Program Files\NVIDIA Corporation\NVSMI\nvml.dll",
                    "nvmlInit_v2",
                );
            }
            if init.is_null() {
                return None;
            }
            let lib = if proc("nvml.dll", "nvmlInit_v2").is_null() {
                r"C:\Program Files\NVIDIA Corporation\NVSMI\nvml.dll"
            } else {
                "nvml.dll"
            };
            let by_index = proc(lib, "nvmlDeviceGetHandleByIndex_v2");
            let get_temp = proc(lib, "nvmlDeviceGetTemperature");
            if by_index.is_null() || get_temp.is_null() {
                return None;
            }
            unsafe {
                let init: unsafe extern "system" fn() -> i32 = std::mem::transmute(init);
                let by_index: unsafe extern "system" fn(u32, *mut *mut c_void) -> i32 =
                    std::mem::transmute(by_index);
                if init() != 0 {
                    return None;
                }
                let mut device = null_mut();
                if by_index(index, &mut device) != 0 {
                    return None;
                }
                let get_temp: unsafe extern "system" fn(*mut c_void, i32, *mut u32) -> i32 =
                    std::mem::transmute(get_temp);
                Some(Self { get_temp, device })
            }
        }

        fn temp(&self) -> Option<f32> {
            let mut t = 0u32;
            (unsafe { (self.get_temp)(self.device, 0, &mut t) } == 0).then_some(t as f32)
        }
    }

    /// One physical GPU and the best available temperature source for it.
    pub struct Gpu {
        pub name: String,
        vendor: u32,
        kmt_adapter: u32,
        kmt_query: Option<Fn1>,
        nvml: Option<Nvml>,
    }

    impl Gpu {
        pub fn detect_all() -> Vec<Gpu> {
            let open = proc("gdi32.dll", "D3DKMTOpenAdapterFromLuid");
            let query = proc("gdi32.dll", "D3DKMTQueryAdapterInfo");
            let query: Option<Fn1> =
                (!query.is_null()).then(|| unsafe { std::mem::transmute(query) });
            let mut nvidia_index = 0;
            adapters()
                .into_iter()
                .map(|(name, luid, vendor)| {
                    let mut kmt_adapter = 0;
                    if !open.is_null() {
                        let open: Fn1 = unsafe { std::mem::transmute(open) };
                        let mut o = KmtOpen { luid, adapter: 0 };
                        if unsafe { open((&raw mut o).cast()) } == 0 {
                            kmt_adapter = o.adapter;
                        }
                    }
                    let mut gpu = Gpu {
                        name,
                        vendor,
                        kmt_adapter,
                        kmt_query: query,
                        nvml: None,
                    };
                    if vendor == 0x10DE {
                        if gpu.kmt_temp().is_none() {
                            gpu.nvml = Nvml::open(nvidia_index);
                        }
                        nvidia_index += 1;
                    }
                    gpu
                })
                .collect()
        }

        fn kmt_perf(&self) -> Option<KmtPerf> {
            let query = self.kmt_query?;
            if self.kmt_adapter == 0 {
                return None;
            }
            let mut perf = KmtPerf::default();
            let mut q = KmtQuery {
                adapter: self.kmt_adapter,
                kind: KMTQAITYPE_ADAPTERPERFDATA,
                data: (&raw mut perf).cast(),
                size: size_of::<KmtPerf>() as u32,
            };
            (unsafe { query((&raw mut q).cast()) } == 0).then_some(perf)
        }

        fn kmt_temp(&self) -> Option<f32> {
            kmt_temp(self.kmt_perf()?.temperature)
        }

        pub fn temp(&self) -> Option<f32> {
            self.kmt_temp().or_else(|| self.nvml.as_ref()?.temp())
        }

        /// AMD or NVIDIA card, i.e. one that may have its own fan.
        pub fn has_fan(&self) -> bool {
            matches!(self.vendor, 0x1002 | 0x10DE)
        }

        /// PCI vendor id: 0x1002 AMD, 0x10DE NVIDIA.
        pub fn vendor(&self) -> u32 {
            self.vendor
        }

        /// `(temperature, fan RPM)` from one driver query; the RPM is `None` when the driver
        /// doesn't answer. Fan control is in `gpufan`.
        pub fn read(&self) -> (Option<f32>, Option<f32>) {
            let perf = self.kmt_perf();
            let temp = perf
                .as_ref()
                .and_then(|p| kmt_temp(p.temperature))
                .or_else(|| self.nvml.as_ref()?.temp());
            (temp, perf.map(|p| p.fan_rpm as f32))
        }
    }
}

#[cfg(windows)]
pub use device::Gpu;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kmt_temperature_is_deci_celsius_and_zero_means_missing() {
        assert_eq!(kmt_temp(455), Some(45.5));
        assert_eq!(kmt_temp(0), None);
        assert_eq!(kmt_temp(60_000), None);
    }

    #[test]
    fn basic_render_and_software_adapters_are_skipped() {
        assert!(is_physical(0x1002, 0));
        assert!(!is_physical(0x1414, 0));
        assert!(!is_physical(0x10DE, 2));
    }
}
