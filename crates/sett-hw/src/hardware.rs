//! Everything the app reads and drives: CPU and GPU temperatures, the motherboard Super I/O
//! chip (temperatures, tachometers, PWM outputs) and the graphics card fans. Missing parts are
//! reported in `status` and simply absent from the readings.

use std::time::{Duration, Instant};

use crate::{
    cputemp::CpuTemp,
    gpu::Gpu,
    gpufan::{self, GpuFan},
    isa::IsaMutex,
    lpc::{self, ite::Ite},
    pawnio::{LPCIO_MODULE, PawnIo},
};

/// Like LibreHardwareMonitor: when another tool holds the bus, skip this tick instead of
/// waiting for it.
const LOCK_MS: u32 = 10;
/// Unchanged duties are written again this often, in case the firmware took an output back.
const REASSERT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq)]
pub struct Sensor {
    /// Stable id used in saved curves: `cpu`, `gpu1`, `board1`...
    pub id: String,
    pub name: String,
    pub temp: Option<f32>,
}

struct Board {
    ite: Ite<PawnIo>,
    isa: IsaMutex,
    name: &'static str,
    reasserted: Instant,
}

pub struct Hardware {
    board: Option<Board>,
    cpu: Option<CpuTemp>,
    gpus: Vec<Gpu>,
    /// Fan RPM per GPU from the last `sensors(true)`.
    gpu_rpms: Vec<Option<f32>>,
    /// Fan control per GPU; `None` = read-only.
    gpu_ctl: Vec<Option<Box<dyn GpuFan>>>,
    /// One line per part that could not be opened, plus the chip in use.
    pub status: Vec<String>,
}

fn open_board() -> Result<Board, String> {
    let isa = IsaMutex::open().map_err(|e| e.to_string())?;
    let mut pio = PawnIo::open(LPCIO_MODULE).map_err(|e| e.to_string())?;
    let chips = {
        let _bus = isa.lock(LOCK_MS).map_err(|e| e.to_string())?;
        lpc::detect(&mut pio).map_err(|e| e.to_string())?
    };
    let chip = chips
        .iter()
        .find(|c| c.name.and_then(lpc::ite::layout).is_some())
        .or(chips.first())
        .ok_or("no Super I/O chip found")?
        .clone();
    let bus = isa.lock(LOCK_MS).map_err(|e| e.to_string())?;
    let ite = Ite::open(pio, &chip).map_err(|e| e.to_string())?;
    drop(bus);
    Ok(Board {
        ite,
        isa,
        name: chip.name.unwrap_or("?"),
        reasserted: Instant::now(),
    })
}

impl Hardware {
    pub fn open() -> Self {
        let mut status = Vec::new();
        let board = open_board()
            .inspect(|b| status.push(format!("ITE {}", b.name)))
            .inspect_err(|e| status.push(format!("Motherboard: {e}")))
            .ok();
        let cpu = CpuTemp::open()
            .inspect_err(|e| status.push(format!("CPU: {e}")))
            .ok();
        let gpus = Gpu::detect_all();
        let wanted: Vec<(u32, &str)> = gpus
            .iter()
            .map(|g| (if g.has_fan() { g.vendor() } else { 0 }, g.name.as_str()))
            .collect();
        let (gpu_ctl, gpu_status) = gpufan::open(&wanted);
        status.extend(gpu_status);
        for (g, ctl) in gpus.iter().zip(&gpu_ctl) {
            if g.has_fan() {
                let how = ctl.as_ref().map_or("read only", |c| c.backend());
                status.push(format!("GPU fan: {how}"));
            }
        }
        Self {
            board,
            cpu,
            gpu_rpms: vec![None; gpus.len()],
            gpu_ctl,
            gpus,
            status,
        }
    }

    pub fn gpu_controllable(&self, gpu: usize) -> bool {
        self.gpu_ctl.get(gpu).is_some_and(Option::is_some)
    }

    pub fn set_gpu_fan(&mut self, gpu: usize, percent: f32) {
        if let Some(Some(f)) = self.gpu_ctl.get_mut(gpu) {
            let _ = f.set_percent(percent);
        }
    }

    /// Hands the fan of `gpu` back to its driver.
    pub fn release_gpu(&mut self, gpu: usize) {
        if let Some(Some(f)) = self.gpu_ctl.get_mut(gpu) {
            f.restore();
        }
    }

    /// Indices of the GPUs that may have their own fan (AMD, NVIDIA).
    pub fn gpu_fans(&self) -> Vec<usize> {
        (0..self.gpus.len())
            .filter(|&i| self.gpus[i].has_fan())
            .collect()
    }

    pub fn gpu_rpm(&self, gpu: usize) -> Option<f32> {
        self.gpu_rpms.get(gpu).copied().flatten()
    }

    pub fn pwm_count(&self) -> usize {
        self.board.as_ref().map_or(0, |b| b.ite.layout().pwm)
    }

    pub fn tach_count(&self) -> usize {
        self.board.as_ref().map_or(0, |b| b.ite.layout().tach)
    }

    /// Without `read_gpu` the GPUs are listed with no temperature or fan RPM and their driver
    /// is not queried: GPU sensor polling is a known cause of game stutter.
    pub fn sensors(&mut self, read_gpu: bool) -> Vec<Sensor> {
        let mut out = Vec::new();
        if let Some(cpu) = &mut self.cpu {
            out.push(Sensor {
                id: "cpu".into(),
                name: "CPU".into(),
                temp: cpu.read(),
            });
        }
        let many = self.gpus.len() > 1;
        for (i, gpu) in self.gpus.iter().enumerate() {
            let (temp, rpm) = if read_gpu { gpu.read() } else { (None, None) };
            self.gpu_rpms[i] = rpm;
            out.push(Sensor {
                id: format!("gpu{}", i + 1),
                name: if many {
                    format!("GPU {}", i + 1)
                } else {
                    "GPU".into()
                },
                temp,
            });
        }
        if let Some(b) = &mut self.board
            && let Ok(_bus) = b.isa.lock(LOCK_MS)
            && let Ok(temps) = b.ite.temps()
        {
            for (i, t) in temps.into_iter().enumerate() {
                if t.is_some() {
                    out.push(Sensor {
                        id: format!("board{}", i + 1),
                        name: format!("Board {}", i + 1),
                        temp: t,
                    });
                }
            }
        }
        out
    }

    /// RPM per tachometer, see `Ite::rpms`; empty without a supported board.
    pub fn rpms(&mut self) -> Vec<Option<f32>> {
        let Some(b) = &mut self.board else {
            return Vec::new();
        };
        let Ok(_bus) = b.isa.lock(LOCK_MS) else {
            return vec![None; b.ite.layout().tach];
        };
        b.ite
            .rpms()
            .unwrap_or_else(|_| vec![None; b.ite.layout().tach])
    }

    pub fn set_pwm(&mut self, ch: usize, percent: f32) {
        if let Some(b) = &mut self.board
            && let Ok(_bus) = b.isa.lock(LOCK_MS)
        {
            if b.reasserted.elapsed() >= REASSERT {
                b.ite.invalidate();
                b.reasserted = Instant::now();
            }
            let _ = b.ite.set_pwm(ch, percent);
        }
    }

    /// Hands output `ch` back to the BIOS.
    pub fn release(&mut self, ch: usize) {
        if let Some(b) = &mut self.board
            && let Ok(_bus) = b.isa.lock(LOCK_MS)
        {
            let _ = b.ite.restore(ch);
        }
    }

    /// Hands every board output back to the BIOS and every GPU fan back to its driver.
    pub fn release_all(&mut self) {
        if let Some(b) = &mut self.board
            && let Ok(_bus) = b.isa.lock(1000)
        {
            let _ = b.ite.restore_all();
        }
        for f in self.gpu_ctl.iter_mut().flatten() {
            f.restore();
        }
    }
}

impl Drop for Hardware {
    fn drop(&mut self) {
        self.release_all();
    }
}
