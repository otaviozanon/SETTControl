//! CPU package temperature through PawnIO: Intel `IA32_PACKAGE_THERM_STATUS` (MSR 0x1B1)
//! and AMD family 17h-1Ah Tctl (SMN 0x59800). Decoders are pure; I/O is Windows-only.

/// `IA32_TEMPERATURE_TARGET` (MSR 0x1A2) bits 23:16, accepted only in a plausible range.
pub fn intel_tjmax(msr_1a2: u64) -> Option<f32> {
    let t = ((msr_1a2 >> 16) & 0xFF) as f32;
    (60.0..=130.0).contains(&t).then_some(t)
}

/// Package temperature from MSR 0x1B1: TjMax minus the digital readout in bits 22:16.
pub fn intel_temp(tjmax: f32, msr_1b1: u64) -> f32 {
    tjmax - ((msr_1b1 >> 16) & 0x7F) as f32
}

/// AMD Tctl from SMN 0x59800: bits 31:21 in 1/8 °C, minus 49 °C when bit 19 selects the
/// extended range.
pub fn amd_tctl(smn: u64) -> f32 {
    let mut t = ((smn >> 21) & 0x7FF) as f32 / 8.0;
    if smn & 0x8_0000 != 0 {
        t -= 49.0;
    }
    t
}

fn plausible(t: f32) -> Option<f32> {
    (t > 0.0 && t < 125.0).then_some(t)
}

#[cfg(windows)]
mod device {
    use super::{amd_tctl, intel_temp, intel_tjmax, plausible};
    use crate::{
        error::HwError,
        isa::IsaMutex,
        pawnio::{AMD17_MODULE, Executor, INTEL_MSR_MODULE, PawnIo},
    };

    enum Vendor {
        Intel { tjmax: f32 },
        Amd { pci: IsaMutex },
    }

    pub struct CpuTemp {
        pio: PawnIo,
        vendor: Vendor,
    }

    impl CpuTemp {
        /// `Err` when PawnIO is missing, not elevated, or the CPU is unsupported.
        pub fn open() -> Result<Self, HwError> {
            let ebx = std::arch::x86_64::__cpuid(0).ebx;
            match ebx {
                0x756e_6547 => {
                    let mut pio = PawnIo::open(INTEL_MSR_MODULE)?;
                    let tjmax = pio
                        .exec("ioctl_read_msr", &[0x1A2], 1)
                        .ok()
                        .and_then(|v| intel_tjmax(v[0]))
                        .unwrap_or(100.0);
                    Ok(Self {
                        pio,
                        vendor: Vendor::Intel { tjmax },
                    })
                }
                0x6874_7541 => Ok(Self {
                    pio: PawnIo::open(AMD17_MODULE)?,
                    vendor: Vendor::Amd {
                        pci: IsaMutex::open_pci()?,
                    },
                }),
                _ => Err(HwError::Win32 {
                    op: "detect CPU vendor",
                    code: 0,
                }),
            }
        }

        pub fn read(&mut self) -> Option<f32> {
            let t = match &self.vendor {
                Vendor::Intel { tjmax } => intel_temp(
                    *tjmax,
                    self.pio.exec("ioctl_read_msr", &[0x1B1], 1).ok()?[0],
                ),
                Vendor::Amd { pci } => {
                    let _bus = pci.lock(100).ok()?;
                    amd_tctl(self.pio.exec("ioctl_read_smn", &[0x0005_9800], 1).ok()?[0])
                }
            };
            plausible(t)
        }
    }
}

#[cfg(windows)]
pub use device::CpuTemp;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intel_tjmax_reads_bits_23_16_in_range() {
        assert_eq!(intel_tjmax(100 << 16), Some(100.0));
        assert_eq!(intel_tjmax(10 << 16), None);
    }

    #[test]
    fn intel_temp_subtracts_readout() {
        assert_eq!(intel_temp(100.0, (40 << 16) | 0x8000_0000), 60.0);
    }

    #[test]
    fn amd_tctl_decodes_eighths_and_range_select() {
        assert_eq!(amd_tctl(400 << 21), 50.0);
        assert_eq!(amd_tctl((800 << 21) | 0x8_0000), 51.0);
    }

    #[test]
    fn implausible_values_are_rejected() {
        assert_eq!(plausible(0.0), None);
        assert_eq!(plausible(130.0), None);
        assert_eq!(plausible(45.5), Some(45.5));
    }
}
