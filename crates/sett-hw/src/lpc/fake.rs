//! In-memory stand-in for the PawnIO `LpcIO` module.

use std::collections::HashMap;

use crate::{error::HwError, pawnio::Executor};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Nuvoton,
    Ite,
}

pub struct FakeChip {
    pub slot: u8,
    pub kind: Kind,
    pub id: u16,
    /// Starts in configuration mode, like a secondary ITE chip left entered by firmware.
    pub pre_entered: bool,
    /// `(ldn, register) -> value`
    pub ldn_regs: HashMap<(u8, u8), u8>,
    /// Hardware-monitor registers behind base+5/base+6: `(bank, register) -> value`.
    pub hwm: HashMap<(u8, u8), u8>,
}

impl FakeChip {
    pub fn new(slot: u8, kind: Kind, id: u16) -> Self {
        Self {
            slot,
            kind,
            id,
            pre_entered: false,
            ldn_regs: HashMap::new(),
            hwm: HashMap::new(),
        }
    }

    pub fn with_hwm(mut self, bank: u8, reg: u8, value: u8) -> Self {
        self.hwm.insert((bank, reg), value);
        self
    }

    fn base(&self) -> Option<u16> {
        let ldn = if self.kind == Kind::Nuvoton {
            0x0B
        } else {
            0x04
        };
        let hi = *self.ldn_regs.get(&(ldn, 0x60))?;
        let lo = *self.ldn_regs.get(&(ldn, 0x61))?;
        Some((u16::from(hi) << 8) | u16::from(lo))
    }

    pub fn with_base(mut self, ldn: u8, base: u16) -> Self {
        self.ldn_regs.insert((ldn, 0x60), (base >> 8) as u8);
        self.ldn_regs.insert((ldn, 0x61), base as u8);
        self
    }

    pub fn entered(mut self) -> Self {
        self.pre_entered = true;
        self
    }
}

#[derive(Default)]
pub struct FakeLpc {
    chips: Vec<FakeChip>,
    slot: u8,
    port_writes: Vec<u8>,
    entered: bool,
    ldn: u8,
    abandoned: Vec<u8>,
    /// Every `ioctl_superio_outb` as `(slot, register, value)`.
    pub reg_writes: Vec<(u8, u8, u8)>,
    bars_found: bool,
    hwm_index: u8,
    /// Current Nuvoton bank (register 0x4E).
    pub bank: u8,
    /// Every hardware-monitor data write as `(index, value)`.
    pub hwm_writes: Vec<(u8, u8)>,
}

impl FakeLpc {
    pub fn new(chips: Vec<FakeChip>) -> Self {
        Self {
            chips,
            ..Self::default()
        }
    }

    /// Slots whose chip was entered by the code under test and never exited.
    pub fn slots_left_in_config(&self) -> Vec<u8> {
        let mut slots = self.abandoned.clone();
        if self.left_entered() {
            slots.push(self.slot);
        }
        slots
    }

    /// Current value of a bank-0 hardware-monitor register of the selected chip.
    pub fn hwm(&self, reg: u8) -> u8 {
        self.chip()
            .and_then(|c| c.hwm.get(&(0, reg)).copied())
            .unwrap_or(0)
    }

    fn chip(&self) -> Option<&FakeChip> {
        self.chips.iter().find(|c| c.slot == self.slot)
    }

    fn left_entered(&self) -> bool {
        self.entered && !self.chip().is_some_and(|c| c.pre_entered)
    }

    fn read(&self, reg: u8) -> u8 {
        match self.chip() {
            Some(c) if self.entered => match reg {
                0x20 => (c.id >> 8) as u8,
                0x21 => c.id as u8,
                _ => c.ldn_regs.get(&(self.ldn, reg)).copied().unwrap_or(0),
            },
            _ => 0xFF,
        }
    }

    /// Offset (5 = index, 6 = data) when `port` is inside the hardware-monitor window.
    fn hwm_offset(&self, port: u64) -> Option<u64> {
        let base = u64::from(self.chip()?.base()?);
        (port >= base && port < base + 8).then_some(port - base)
    }

    fn hwm_read(&self) -> u8 {
        let Some(c) = self.chip() else { return 0xFF };
        let bank = if c.kind == Kind::Nuvoton {
            self.bank
        } else {
            0
        };
        if c.kind == Kind::Nuvoton && self.hwm_index == 0x4E {
            return self.bank;
        }
        c.hwm.get(&(bank, self.hwm_index)).copied().unwrap_or(0)
    }

    fn on_port_write(&mut self, value: u8) {
        self.port_writes.push(value);
        let Some(kind) = self.chip().map(|c| c.kind) else {
            return;
        };
        let ite_key = if self.slot == 0 { 0x55 } else { 0xAA };
        match kind {
            Kind::Nuvoton if value == 0xAA => self.entered = false,
            Kind::Nuvoton if self.port_writes.ends_with(&[0x87, 0x87]) => self.entered = true,
            Kind::Ite if self.port_writes.ends_with(&[0x87, 0x01, 0x55, ite_key]) => {
                self.entered = true
            }
            _ => {}
        }
    }
}

impl Executor for FakeLpc {
    fn exec(&mut self, func: &str, args: &[u64], out_len: usize) -> Result<Vec<u64>, HwError> {
        let out = match func {
            "ioctl_select_slot" => {
                if self.left_entered() {
                    self.abandoned.push(self.slot);
                }
                self.slot = args[0] as u8;
                self.port_writes.clear();
                self.ldn = 0;
                self.bars_found = false;
                self.entered = self.chip().is_some_and(|c| c.pre_entered);
                vec![]
            }
            "ioctl_find_bars" => {
                assert!(self.entered, "find_bars outside configuration mode");
                self.bars_found = true;
                vec![]
            }
            "ioctl_pio_outb" => {
                let port = if self.slot == 0 { 0x2E } else { 0x4E };
                let value = args[1] as u8;
                if args[0] == port {
                    self.on_port_write(value);
                } else {
                    assert!(self.bars_found, "runtime port access before find_bars");
                    match self.hwm_offset(args[0]) {
                        Some(5) => self.hwm_index = value,
                        Some(6) if self.hwm_index == 0x4E => self.bank = value,
                        Some(6) => {
                            let (slot, index, bank) = (self.slot, self.hwm_index, self.bank);
                            self.hwm_writes.push((index, value));
                            if let Some(c) = self.chips.iter_mut().find(|c| c.slot == slot) {
                                let bank = if c.kind == Kind::Nuvoton { bank } else { 0 };
                                c.hwm.insert((bank, index), value);
                            }
                        }
                        _ => panic!("write outside allowed ports: {:#x}", args[0]),
                    }
                }
                vec![]
            }
            "ioctl_pio_inb" => {
                assert!(self.bars_found, "runtime port access before find_bars");
                let value = match self.hwm_offset(args[0]) {
                    Some(5) => self.hwm_index,
                    Some(6) => self.hwm_read(),
                    _ => panic!("read outside allowed ports: {:#x}", args[0]),
                };
                vec![u64::from(value)]
            }
            "ioctl_superio_inb" => vec![u64::from(self.read(args[0] as u8))],
            "ioctl_superio_inw" => {
                let reg = args[0] as u8;
                vec![(u64::from(self.read(reg)) << 8) | u64::from(self.read(reg + 1))]
            }
            "ioctl_superio_outb" => {
                let (reg, value) = (args[0] as u8, args[1] as u8);
                self.reg_writes.push((self.slot, reg, value));
                if reg == 0x07 {
                    self.ldn = value;
                }
                if reg == 0x02 && value == 0x02 && self.chip().is_some_and(|c| c.kind == Kind::Ite)
                {
                    self.entered = false;
                }
                vec![]
            }
            other => panic!("unexpected PawnIO call {other}"),
        };
        assert_eq!(out.len(), out_len, "{func} output length");
        Ok(out)
    }
}
