//! Graphics card fan control, the way FanControl does it: ADLX on AMD, NVML on NVIDIA. Every
//! backend hands the fan back to the driver in `restore` and when dropped.

mod adlx;
mod nvml;

pub trait GpuFan {
    /// Backend name for the status line.
    fn backend(&self) -> &'static str;
    /// Fixed speed in percent; the first call takes the fan from the driver.
    fn set_percent(&mut self, percent: f32) -> Result<(), String>;
    /// Hands the fan back to the driver.
    fn restore(&mut self);
}

/// One entry per `(vendor, name)` in `gpus`, `None` when the fan stays read-only, plus a status
/// line for each backend that failed to start.
pub fn open(gpus: &[(u32, &str)]) -> (Vec<Option<Box<dyn GpuFan>>>, Vec<String>) {
    let mut status = Vec::new();
    let amd: Vec<&str> = gpus.iter().filter(|g| g.0 == 0x1002).map(|g| g.1).collect();
    let mut amd_fans = if amd.is_empty() {
        Vec::new()
    } else {
        adlx::open(&amd).unwrap_or_else(|e| {
            status.push(format!("GPU fan (ADLX): {e}"));
            Vec::new()
        })
    }
    .into_iter();
    let fans = gpus
        .iter()
        .map(|&(vendor, name)| match vendor {
            0x1002 => amd_fans
                .next()
                .flatten()
                .map(|f| Box::new(f) as Box<dyn GpuFan>),
            0x10DE => nvml::NvmlFan::open(name).map(|f| Box::new(f) as Box<dyn GpuFan>),
            _ => None,
        })
        .collect();
    (fans, status)
}

#[cfg(test)]
mod tests {
    /// Opens the real backends without writing anything:
    /// `cargo test -p sett-hw -- --ignored --nocapture`.
    #[test]
    #[ignore = "uses the installed graphics drivers"]
    fn open_on_this_machine() {
        let gpus = crate::gpu::Gpu::detect_all();
        let wanted: Vec<(u32, &str)> = gpus
            .iter()
            .map(|g| (if g.has_fan() { g.vendor() } else { 0 }, g.name.as_str()))
            .collect();
        let (fans, status) = super::open(&wanted);
        assert_eq!(fans.len(), gpus.len());
        for (g, f) in gpus.iter().zip(&fans) {
            let how = f.as_ref().map_or("read only", |f| f.backend());
            println!("{} (vendor {:#06x}): {how}", g.name, g.vendor());
        }
        for s in status {
            println!("{s}");
        }
    }
}
