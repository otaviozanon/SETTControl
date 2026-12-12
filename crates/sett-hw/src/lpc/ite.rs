//! ITE hardware monitor with extended PWM registers (IT8613E): temperatures, fan
//! tachometers and PWM control. Register map from LibreHardwareMonitor `IT87XX.cs`.
//! Every method expects the caller to hold the ISA bus mutex.

use super::{Detected, Vendor, unlock};
use crate::{error::HwError, pawnio::Executor};

const MAIN_CTRL: u8 = 0x13;
const FAN_16BIT: u8 = 0x0C;
const TEMP_BASE: u8 = 0x29;
const PWM_CTRL: [u8; 4] = [0x15, 0x16, 0x17, 0x7F];
const PWM_EXT: [u8; 4] = [0x63, 0x6B, 0x73, 0x7B];
const TACH_LO: [u8; 5] = [0x0D, 0x0E, 0x0F, 0x80, 0x82];
const TACH_HI: [u8; 5] = [0x18, 0x19, 0x1A, 0x81, 0x83];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub pwm: usize,
    pub tach: usize,
    pub temps: usize,
}

pub fn layout(chip: &str) -> Option<Layout> {
    match chip {
        "IT8613E" => Some(Layout {
            pwm: 4,
            tach: 5,
            temps: 4,
        }),
        _ => None,
    }
}

/// Firmware values of one PWM output, written back by `restore`.
#[derive(Debug, Clone, Copy)]
struct Saved {
    ctrl: u8,
    ext: u8,
    /// Bit of `MAIN_CTRL` for the first three outputs.
    main_bit: Option<bool>,
}

pub struct Ite<E: Executor> {
    exec: E,
    index: u64,
    data: u64,
    layout: Layout,
    saved: Vec<Option<Saved>>,
    /// Last duty written per output; an unchanged duty is not written again.
    last: Vec<Option<u8>>,
}

impl<E: Executor> Ite<E> {
    pub fn open(mut exec: E, chip: &Detected) -> Result<Self, HwError> {
        let name = chip.name.unwrap_or("unknown chip");
        let layout = layout(name)
            .filter(|_| chip.vendor == Vendor::Ite)
            .ok_or_else(|| HwError::Unsupported(name.to_owned()))?;
        let base = chip
            .base
            .ok_or_else(|| HwError::Unsupported(format!("{name} without base address")))?;
        unlock(&mut exec, chip)?;
        Ok(Self {
            exec,
            index: u64::from(base) + 5,
            data: u64::from(base) + 6,
            layout,
            saved: vec![None; layout.pwm],
            last: vec![None; layout.pwm],
        })
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    #[cfg(test)]
    pub fn exec(&self) -> &E {
        &self.exec
    }

    fn read(&mut self, reg: u8) -> Result<u8, HwError> {
        self.exec
            .exec("ioctl_pio_outb", &[self.index, u64::from(reg)], 0)?;
        Ok(self.exec.exec("ioctl_pio_inb", &[self.data], 1)?[0] as u8)
    }

    fn write(&mut self, reg: u8, value: u8) -> Result<(), HwError> {
        self.exec
            .exec("ioctl_pio_outb", &[self.index, u64::from(reg)], 0)?;
        self.exec
            .exec("ioctl_pio_outb", &[self.data, u64::from(value)], 0)
            .map(drop)
    }

    /// °C per sensor; `None` when the sensor is absent.
    pub fn temps(&mut self) -> Result<Vec<Option<f32>>, HwError> {
        (0..self.layout.temps as u8)
            .map(|i| {
                let v = self.read(TEMP_BASE + i)? as i8;
                Ok((v > 0 && v < i8::MAX).then_some(f32::from(v)))
            })
            .collect()
    }

    /// RPM per tachometer: `None` = input disabled or not wired, `Some(0.0)` = stopped.
    pub fn rpms(&mut self) -> Result<Vec<Option<f32>>, HwError> {
        let enabled = self.read(FAN_16BIT)?;
        (0..self.layout.tach)
            .map(|i| {
                if i >= 3 && enabled & (1 << (i + 1)) == 0 {
                    return Ok(None);
                }
                let count =
                    u32::from(self.read(TACH_LO[i])?) | (u32::from(self.read(TACH_HI[i])?) << 8);
                Ok(match count {
                    0..=0x3F => None,
                    0xFFFF => Some(0.0),
                    c => Some(1.35e6 / (c as f32 * 2.0)),
                })
            })
            .collect()
    }

    fn check(&self, ch: usize) -> Result<(), HwError> {
        (ch < self.layout.pwm)
            .then_some(())
            .ok_or_else(|| HwError::Unsupported(format!("PWM output {}", ch + 1)))
    }

    /// Takes the output away from the firmware (first call saves its settings) and sets it.
    /// Does nothing when the duty is the one last written.
    pub fn set_pwm(&mut self, ch: usize, percent: f32) -> Result<(), HwError> {
        self.check(ch)?;
        let value = (percent.clamp(0.0, 100.0) * 255.0 / 100.0).round() as u8;
        if self.last[ch] == Some(value) {
            return Ok(());
        }
        if self.saved[ch].is_none() {
            let main_bit = if ch < 3 {
                Some(self.read(MAIN_CTRL)? & (1 << ch) != 0)
            } else {
                None
            };
            self.saved[ch] = Some(Saved {
                ctrl: self.read(PWM_CTRL[ch])?,
                ext: self.read(PWM_EXT[ch])?,
                main_bit,
            });
        }
        let saved = self.saved[ch].expect("saved above");
        if saved.main_bit == Some(false) {
            let main = self.read(MAIN_CTRL)?;
            self.write(MAIN_CTRL, main | (1 << ch))?;
        }
        self.write(PWM_CTRL[ch], saved.ctrl & 0x7F)?;
        self.write(PWM_EXT[ch], value)?;
        self.last[ch] = Some(value);
        Ok(())
    }

    /// Makes the next `set_pwm` of every output write the chip again, e.g. after the firmware
    /// may have taken it back (resume from sleep).
    pub fn invalidate(&mut self) {
        self.last.fill(None);
    }

    /// Hands the output back to the firmware; no-op if it was never set.
    pub fn restore(&mut self, ch: usize) -> Result<(), HwError> {
        self.check(ch)?;
        let Some(saved) = self.saved[ch] else {
            return Ok(());
        };
        self.write(PWM_CTRL[ch], saved.ctrl)?;
        if let Some(bit) = saved.main_bit {
            let main = self.read(MAIN_CTRL)?;
            let main = if bit {
                main | (1 << ch)
            } else {
                main & !(1 << ch)
            };
            self.write(MAIN_CTRL, main)?;
        }
        self.write(PWM_EXT[ch], saved.ext)?;
        self.saved[ch] = None;
        self.last[ch] = None;
        Ok(())
    }

    pub fn restore_all(&mut self) -> Result<(), HwError> {
        (0..self.layout.pwm).try_for_each(|ch| self.restore(ch))
    }
}

#[cfg(test)]
mod tests {
    use super::super::fake::{FakeChip, FakeLpc, Kind};
    use super::*;

    const BASE: u16 = 0x0A30;

    fn detected(name: &'static str) -> Detected {
        Detected {
            slot: 0,
            port: 0x2E,
            vendor: Vendor::Ite,
            chip_id: 0x8613,
            name: Some(name),
            base: Some(BASE),
        }
    }

    /// Registers from the SOYO SY-YL B550M report.
    fn soyo() -> Ite<FakeLpc> {
        let regs = [
            (0x0C, 0x00),
            (0x0D, 0x00),
            (0x18, 0x00),
            (0x0E, 0x42),
            (0x19, 0x01),
            (0x0F, 0xFF),
            (0x1A, 0xFF),
            (0x13, 0xE0),
            (0x15, 0x00),
            (0x16, 0x80),
            (0x17, 0x80),
            (0x7F, 0x80),
            (0x63, 0x80),
            (0x6B, 0x46),
            (0x73, 0x46),
            (0x7B, 0x80),
            (0x29, 0x48),
            (0x2A, 0x23),
            (0x2B, 0x23),
            (0x2C, 0x23),
        ];
        let chip = regs.iter().fold(
            FakeChip::new(0, Kind::Ite, 0x8613).with_base(0x04, BASE),
            |c, &(r, v)| c.with_hwm(0, r, v),
        );
        Ite::open(FakeLpc::new(vec![chip]), &detected("IT8613E")).unwrap()
    }

    #[test]
    fn reads_soyo_temperatures_and_fans() {
        let mut ite = soyo();
        assert_eq!(
            ite.temps().unwrap(),
            vec![Some(72.0), Some(35.0), Some(35.0), Some(35.0)]
        );
        let rpms = ite.rpms().unwrap();
        assert_eq!(rpms[0], None, "fan 1 has no tachometer");
        assert!((rpms[1].unwrap() - 2096.3).abs() < 0.1);
        assert_eq!(rpms[2], Some(0.0), "header present, fan stopped");
        assert_eq!((rpms[3], rpms[4]), (None, None), "disabled in 0x0C");
        assert!(ite.exec().slots_left_in_config().is_empty());
    }

    #[test]
    fn set_pwm_switches_to_manual_and_restore_puts_firmware_values_back() {
        let mut ite = soyo();
        ite.set_pwm(1, 50.0).unwrap();
        let lpc = ite.exec();
        assert_eq!(
            (lpc.hwm(0x16), lpc.hwm(0x6B), lpc.hwm(0x13)),
            (0x00, 0x80, 0xE2)
        );
        ite.set_pwm(1, 100.0).unwrap();
        assert_eq!(ite.exec().hwm(0x6B), 0xFF);
        ite.restore_all().unwrap();
        let lpc = ite.exec();
        assert_eq!(
            (lpc.hwm(0x16), lpc.hwm(0x6B), lpc.hwm(0x13)),
            (0x80, 0x46, 0xE0)
        );
    }

    #[test]
    fn fourth_output_has_no_main_control_bit() {
        let mut ite = soyo();
        ite.set_pwm(3, 0.0).unwrap();
        assert_eq!((ite.exec().hwm(0x7F), ite.exec().hwm(0x7B)), (0x00, 0x00));
        assert_eq!(ite.exec().hwm(0x13), 0xE0);
        ite.restore(3).unwrap();
        assert_eq!((ite.exec().hwm(0x7F), ite.exec().hwm(0x7B)), (0x80, 0x80));
    }

    #[test]
    fn restoring_untouched_outputs_writes_nothing() {
        let mut ite = soyo();
        ite.restore_all().unwrap();
        assert!(ite.exec().hwm_writes.is_empty());
    }

    #[test]
    fn unchanged_duty_is_not_rewritten_until_invalidated() {
        let mut ite = soyo();
        ite.set_pwm(1, 50.0).unwrap();
        let writes = ite.exec().hwm_writes.len();
        ite.set_pwm(1, 50.0).unwrap();
        assert_eq!(ite.exec().hwm_writes.len(), writes);
        ite.invalidate();
        ite.set_pwm(1, 50.0).unwrap();
        assert!(ite.exec().hwm_writes.len() > writes);
        ite.restore(1).unwrap();
        ite.set_pwm(1, 50.0).unwrap();
        assert_eq!(ite.exec().hwm(0x16), 0x00, "taken again after a restore");
    }

    #[test]
    fn rejects_unknown_chips_and_outputs() {
        let lpc = FakeLpc::new(vec![]);
        assert!(matches!(
            Ite::open(lpc, &detected("IT8688E")),
            Err(HwError::Unsupported(_))
        ));
        assert!(soyo().set_pwm(4, 50.0).is_err());
    }
}
