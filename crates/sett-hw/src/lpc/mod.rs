//! Super I/O detection through the PawnIO `LpcIO` module. Read-only apart from entering and
//! leaving configuration mode and selecting a logical device.

mod chips;
#[cfg(test)]
mod fake;
pub mod ite;

use std::{fmt, thread, time::Duration};

use crate::{error::HwError, pawnio::Executor};

pub use chips::{ite_name, nuvoton_name};

const CHIP_ID: u8 = 0x20;
const CHIP_REV: u8 = 0x21;
const LDN_SELECT: u8 = 0x07;
const BASE_ADDRESS: u8 = 0x60;
const NUVOTON_HWM_LDN: u8 = 0x0B;
const ITE_EC_LDN: u8 = 0x04;
const ITE_CONFIG_CONTROL: u8 = 0x02;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vendor {
    Nuvoton,
    Ite,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detected {
    pub slot: u8,
    pub port: u16,
    pub vendor: Vendor,
    pub chip_id: u16,
    pub name: Option<&'static str>,
    /// Hardware monitor base address; `None` for unknown chips or unstable/invalid reads.
    pub base: Option<u16>,
}

impl fmt::Display for Detected {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let vendor = match self.vendor {
            Vendor::Nuvoton => "Nuvoton/Winbond/Fintek",
            Vendor::Ite => "ITE",
        };
        write!(
            f,
            "slot {} (0x{:02X}): {vendor} {} id=0x{:04X}",
            self.slot,
            self.port,
            self.name.unwrap_or("unknown"),
            self.chip_id
        )?;
        match self.base {
            Some(base) => write!(f, " base=0x{base:04X}"),
            None => write!(f, " base=?"),
        }
    }
}

struct Lpc<'a, E: Executor> {
    exec: &'a mut E,
    port: u16,
}

impl<'a, E: Executor> Lpc<'a, E> {
    fn select(exec: &'a mut E, slot: u8) -> Result<Self, HwError> {
        exec.exec("ioctl_select_slot", &[u64::from(slot)], 0)?;
        Ok(Self {
            exec,
            port: if slot == 0 { 0x2E } else { 0x4E },
        })
    }

    fn write_port(&mut self, value: u8) -> Result<(), HwError> {
        self.exec
            .exec(
                "ioctl_pio_outb",
                &[u64::from(self.port), u64::from(value)],
                0,
            )
            .map(drop)
    }

    fn read_byte(&mut self, reg: u8) -> Result<u8, HwError> {
        Ok(self.exec.exec("ioctl_superio_inb", &[u64::from(reg)], 1)?[0] as u8)
    }

    fn read_word(&mut self, reg: u8) -> Result<u16, HwError> {
        Ok(self.exec.exec("ioctl_superio_inw", &[u64::from(reg)], 1)?[0] as u16)
    }

    fn write_byte(&mut self, reg: u8, value: u8) -> Result<(), HwError> {
        self.exec
            .exec("ioctl_superio_outb", &[u64::from(reg), u64::from(value)], 0)
            .map(drop)
    }

    /// Hardware monitor base of logical device `ldn`, read twice to reject unstable values.
    fn read_base(&mut self, ldn: u8) -> Result<Option<u16>, HwError> {
        self.write_byte(LDN_SELECT, ldn)?;
        let first = self.read_word(BASE_ADDRESS)?;
        thread::sleep(Duration::from_millis(1));
        let second = self.read_word(BASE_ADDRESS)?;
        Ok((first == second && first >= 0x100 && first & 0xF007 == 0).then_some(first))
    }
}

/// Probes both configuration slots (0x2E, 0x4E). The caller must hold the ISA bus mutex.
pub fn detect<E: Executor>(exec: &mut E) -> Result<Vec<Detected>, HwError> {
    let mut found = Vec::new();
    for slot in 0..2u8 {
        let mut lpc = Lpc::select(exec, slot)?;
        let nuvoton = detect_nuvoton(&mut lpc, slot)?;
        if let Some(known) = nuvoton.as_ref().filter(|d| d.name.is_some()) {
            found.push(known.clone());
            continue;
        }
        // An entered ITE chip also answers the Nuvoton probe with a bogus ID; prefer the ITE result.
        match detect_ite(&mut lpc, slot)? {
            Some(ite) => found.push(ite),
            None => found.extend(nuvoton),
        }
    }
    Ok(found)
}

fn detect_nuvoton<E: Executor>(
    lpc: &mut Lpc<'_, E>,
    slot: u8,
) -> Result<Option<Detected>, HwError> {
    lpc.write_port(0x87)?;
    lpc.write_port(0x87)?;
    let id = lpc.read_byte(CHIP_ID)?;
    let rev = lpc.read_byte(CHIP_REV)?;
    if id == 0x00 || id == 0xFF {
        return Ok(None);
    }
    let name = nuvoton_name(id, rev);
    let base = match name {
        Some(_) => lpc.read_base(NUVOTON_HWM_LDN)?,
        None => None,
    };
    lpc.write_port(0xAA)?;
    Ok(Some(Detected {
        slot,
        port: lpc.port,
        vendor: Vendor::Nuvoton,
        chip_id: (u16::from(id) << 8) | u16::from(rev),
        name,
        base,
    }))
}

fn detect_ite<E: Executor>(lpc: &mut Lpc<'_, E>, slot: u8) -> Result<Option<Detected>, HwError> {
    let secondary = lpc.port == 0x4E;
    // A secondary ITE chip may already sit in configuration mode; re-entering corrupts its ID.
    let mut id = if secondary {
        lpc.read_word(CHIP_ID)?
    } else {
        0xFFFF
    };
    if id == 0xFFFF {
        for byte in [0x87, 0x01, 0x55, if secondary { 0xAA } else { 0x55 }] {
            lpc.write_port(byte)?;
        }
        id = lpc.read_word(CHIP_ID)?;
    }
    if id == 0x0000 || id == 0xFFFF {
        return Ok(None);
    }
    let name = ite_name(id);
    let base = match name {
        Some(_) => lpc.read_base(ITE_EC_LDN)?,
        None => None,
    };
    if !secondary {
        lpc.write_byte(ITE_CONFIG_CONTROL, 0x02)?;
    }
    Ok(Some(Detected {
        slot,
        port: lpc.port,
        vendor: Vendor::Ite,
        chip_id: id,
        name,
        base,
    }))
}

/// Raw hardware-monitor registers, used to write a driver for an unknown board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HwmDump {
    /// `(bank, 256 registers)`; ITE chips have a single bank 0.
    pub banks: Vec<(u8, Vec<u8>)>,
}

impl HwmDump {
    /// Classic hex dump: one line of 16 bytes per row, prefixed with the bank.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for (bank, regs) in &self.banks {
            out += &format!("bank {bank}\n     00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F\n");
            for (row, chunk) in regs.chunks(16).enumerate() {
                let hex: Vec<String> = chunk.iter().map(|b| format!("{b:02X}")).collect();
                out += &format!("{:02X}:  {}\n", row * 16, hex.join(" "));
            }
        }
        out
    }
}

/// Reads every hardware-monitor register of a detected chip. Read-only, except that the
/// Nuvoton bank select (0x4E) is changed while reading and restored afterwards.
/// The caller must hold the ISA bus mutex.
pub fn dump_hwm<E: Executor>(exec: &mut E, chip: &Detected, banks: u8) -> Result<HwmDump, HwError> {
    let Some(base) = chip.base else {
        return Ok(HwmDump { banks: Vec::new() });
    };
    unlock(exec, chip)?;
    let (index, data) = (u64::from(base) + 5, u64::from(base) + 6);
    let read = |exec: &mut E, reg: u8| -> Result<u8, HwError> {
        exec.exec("ioctl_pio_outb", &[index, u64::from(reg)], 0)?;
        Ok(exec.exec("ioctl_pio_inb", &[data], 1)?[0] as u8)
    };
    let mut result = Vec::new();
    match chip.vendor {
        Vendor::Ite => {
            let regs = (0..=255u8)
                .map(|r| read(exec, r))
                .collect::<Result<_, _>>()?;
            result.push((0, regs));
        }
        Vendor::Nuvoton => {
            const BANK_SELECT: u8 = 0x4E;
            let original = read(exec, BANK_SELECT)?;
            for bank in 0..banks {
                exec.exec("ioctl_pio_outb", &[index, u64::from(BANK_SELECT)], 0)?;
                exec.exec("ioctl_pio_outb", &[data, u64::from(bank)], 0)?;
                let regs = (0..=255u8)
                    .map(|r| read(exec, r))
                    .collect::<Result<_, _>>()?;
                result.push((bank, regs));
            }
            exec.exec("ioctl_pio_outb", &[index, u64::from(BANK_SELECT)], 0)?;
            exec.exec("ioctl_pio_outb", &[data, u64::from(original)], 0)?;
        }
    }
    Ok(HwmDump { banks: result })
}

/// Lets `LpcIO` reach the chip's runtime ports (`ioctl_find_bars` needs configuration mode).
/// The caller must hold the ISA bus mutex.
pub(crate) fn unlock<E: Executor>(exec: &mut E, chip: &Detected) -> Result<(), HwError> {
    let mut lpc = Lpc::select(exec, chip.slot)?;
    match chip.vendor {
        Vendor::Nuvoton => {
            lpc.write_port(0x87)?;
            lpc.write_port(0x87)?;
        }
        Vendor::Ite if lpc.port == 0x2E => {
            for byte in [0x87, 0x01, 0x55, 0x55] {
                lpc.write_port(byte)?;
            }
        }
        Vendor::Ite => {}
    }
    lpc.exec.exec("ioctl_find_bars", &[], 0)?;
    match chip.vendor {
        Vendor::Nuvoton => lpc.write_port(0xAA),
        Vendor::Ite if lpc.port == 0x2E => lpc.write_byte(ITE_CONFIG_CONTROL, 0x02),
        Vendor::Ite => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::fake::{FakeChip, FakeLpc, Kind};
    use super::*;

    fn nuvoton() -> Detected {
        Detected {
            slot: 0,
            port: 0x2E,
            vendor: Vendor::Nuvoton,
            chip_id: 0xD42B,
            name: Some("NCT6798D"),
            base: Some(0x0290),
        }
    }

    #[test]
    fn nuvoton_dump_reads_every_bank_and_restores_bank_select() {
        let chip = FakeChip::new(0, Kind::Nuvoton, 0xD42B)
            .with_base(0x0B, 0x0290)
            .with_hwm(0, 0x27, 0x2A)
            .with_hwm(4, 0x90, 0x11);
        let mut lpc = FakeLpc::new(vec![chip]);
        lpc.bank = 2;
        let dump = dump_hwm(&mut lpc, &nuvoton(), 8).unwrap();
        assert_eq!(dump.banks.len(), 8);
        assert_eq!(dump.banks[0].1[0x27], 0x2A);
        assert_eq!(dump.banks[4].1[0x90], 0x11);
        assert_eq!(lpc.bank, 2, "bank select restored");
        assert!(
            lpc.hwm_writes.is_empty(),
            "no register other than bank select written"
        );
        assert!(lpc.slots_left_in_config().is_empty());
    }

    #[test]
    fn ite_dump_reads_single_bank() {
        let chip = FakeChip::new(0, Kind::Ite, 0x8688)
            .with_base(0x04, 0x0A40)
            .with_hwm(0, 0x29, 0x31);
        let mut lpc = FakeLpc::new(vec![chip]);
        let detected = Detected {
            vendor: Vendor::Ite,
            chip_id: 0x8688,
            base: Some(0x0A40),
            ..nuvoton()
        };
        let dump = dump_hwm(&mut lpc, &detected, 8).unwrap();
        assert_eq!(dump.banks.len(), 1);
        assert_eq!(dump.banks[0].1[0x29], 0x31);
        assert!(lpc.hwm_writes.is_empty());
    }

    #[test]
    fn chip_without_base_dumps_nothing() {
        let mut lpc = FakeLpc::new(vec![]);
        let detected = Detected {
            base: None,
            ..nuvoton()
        };
        assert!(dump_hwm(&mut lpc, &detected, 8).unwrap().banks.is_empty());
    }

    #[test]
    fn dump_text_is_a_hex_table() {
        let text = HwmDump {
            banks: vec![(0, (0..=255u8).collect())],
        }
        .to_text();
        assert!(text.starts_with("bank 0\n"));
        assert!(text.contains("\n10:  10 11 12 13 14 15 16 17 18 19 1A 1B 1C 1D 1E 1F\n"));
        assert_eq!(text.lines().count(), 18);
    }

    #[test]
    fn empty_bus_finds_nothing() {
        let mut lpc = FakeLpc::new(vec![]);
        assert_eq!(detect(&mut lpc).unwrap(), vec![]);
    }

    #[test]
    fn detects_nuvoton_with_base_address_and_leaves_config_mode() {
        let chip = FakeChip::new(0, Kind::Nuvoton, 0xD42B).with_base(0x0B, 0x0290);
        let mut lpc = FakeLpc::new(vec![chip]);
        let expected = Detected {
            slot: 0,
            port: 0x2E,
            vendor: Vendor::Nuvoton,
            chip_id: 0xD42B,
            name: Some("NCT6798D"),
            base: Some(0x0290),
        };
        assert_eq!(detect(&mut lpc).unwrap(), vec![expected]);
        assert!(lpc.slots_left_in_config().is_empty());
    }

    #[test]
    fn unknown_nuvoton_id_is_reported_without_base() {
        let chip = FakeChip::new(0, Kind::Nuvoton, 0xEE01).with_base(0x0B, 0x0290);
        let mut lpc = FakeLpc::new(vec![chip]);
        let found = detect(&mut lpc).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].chip_id, found[0].name, found[0].base),
            (0xEE01, None, None)
        );
        assert!(lpc.slots_left_in_config().is_empty());
    }

    #[test]
    fn invalid_base_address_is_rejected() {
        let chip = FakeChip::new(0, Kind::Nuvoton, 0xD42B).with_base(0x0B, 0x0291);
        let mut lpc = FakeLpc::new(vec![chip]);
        assert_eq!(detect(&mut lpc).unwrap()[0].base, None);
    }

    #[test]
    fn detects_ite_and_leaves_config_mode() {
        let chip = FakeChip::new(0, Kind::Ite, 0x8688).with_base(0x04, 0x0A40);
        let mut lpc = FakeLpc::new(vec![chip]);
        let expected = Detected {
            slot: 0,
            port: 0x2E,
            vendor: Vendor::Ite,
            chip_id: 0x8688,
            name: Some("IT8688E"),
            base: Some(0x0A40),
        };
        assert_eq!(detect(&mut lpc).unwrap(), vec![expected]);
        assert!(lpc.slots_left_in_config().is_empty());
    }

    #[test]
    fn secondary_ite_already_in_config_mode_is_read_and_left_alone() {
        let chip = FakeChip::new(1, Kind::Ite, 0x8733)
            .with_base(0x04, 0x0A60)
            .entered();
        let mut lpc = FakeLpc::new(vec![chip]);
        let expected = Detected {
            slot: 1,
            port: 0x4E,
            vendor: Vendor::Ite,
            chip_id: 0x8733,
            name: Some("IT8792E"),
            base: Some(0x0A60),
        };
        assert_eq!(detect(&mut lpc).unwrap(), vec![expected]);
        assert!(!lpc.reg_writes.contains(&(1, 0x02, 0x02)));
    }

    #[test]
    fn primary_nuvoton_and_secondary_ite_are_both_found() {
        let mut lpc = FakeLpc::new(vec![
            FakeChip::new(0, Kind::Nuvoton, 0xD42B).with_base(0x0B, 0x0290),
            FakeChip::new(1, Kind::Ite, 0x8733).with_base(0x04, 0x0A60),
        ]);
        let names: Vec<_> = detect(&mut lpc).unwrap().iter().map(|d| d.name).collect();
        assert_eq!(names, vec![Some("NCT6798D"), Some("IT8792E")]);
    }
}
