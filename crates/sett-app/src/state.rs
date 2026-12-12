//! App state: live readings, the saved fan list that drives the hardware, the draft being
//! edited, and the scanner.

use std::{
    collections::{HashMap, VecDeque},
    time::Instant,
};

use sett_core::{Engine, Readings, Scan};
use sett_hw::hardware::{Hardware, Sensor};

use crate::{
    autostart, elevate,
    fans::{self, FanConfig},
    i18n,
    settings::Settings,
};

/// 60 s of samples at the 1 s tick.
const HISTORY: usize = 60;
/// Ramp starting point of a new control, so a fresh engine neither stops nor blasts a fan.
const SEED_PERCENT: f32 = 50.0;

pub struct State {
    pub hw: Hardware,
    pub sensors: Vec<Sensor>,
    pub rpms: Vec<Option<f32>>,
    pub saved: Vec<FanConfig>,
    pub draft: Vec<FanConfig>,
    pub engine: Engine,
    pub scan: Option<Scan>,
    pub selected: usize,
    pub history: HashMap<String, VecDeque<f32>>,
    pub settings: Settings,
    last: Instant,
}

/// `(graphics card, controllable)` for every card that may have its own fan.
fn gpu_list(hw: &Hardware) -> Vec<(usize, bool)> {
    hw.gpu_fans()
        .into_iter()
        .map(|g| (g, hw.gpu_controllable(g)))
        .collect()
}

impl State {
    pub fn new(hw: Hardware, settings: Settings) -> Self {
        let saved = fans::with_gpu_fans(fans::load(), &gpu_list(&hw));
        let mut state = Self {
            hw,
            sensors: Vec::new(),
            rpms: Vec::new(),
            draft: saved.clone(),
            saved,
            engine: Engine::new(Vec::new()),
            scan: None,
            selected: 0,
            history: HashMap::new(),
            settings,
            last: Instant::now(),
        };
        state.rebuild_engine();
        state
    }

    pub fn dirty(&self) -> bool {
        self.draft != self.saved
    }

    pub fn selected_fan(&self) -> Option<&FanConfig> {
        self.draft.get(self.selected)
    }

    pub fn selected_fan_mut(&mut self) -> Option<&mut FanConfig> {
        self.draft.get_mut(self.selected)
    }

    /// Live percent of a saved, controllable fan; `None` while the BIOS or driver drives it.
    pub fn output(&self, id: &str) -> Option<f32> {
        if self.scan.is_some() {
            return None;
        }
        self.engine
            .controls()
            .iter()
            .find(|c| c.fan.0 == id)
            .map(|c| c.output())
    }

    pub fn temp(&self, sensor: &str) -> Option<f32> {
        self.sensors.iter().find(|s| s.id == sensor)?.temp
    }

    /// Board tachometer or graphics card fan reading.
    pub fn fan_rpm(&self, fan: &FanConfig) -> Option<f32> {
        match fan.gpu {
            Some(g) => self.hw.gpu_rpm(g),
            None => fan.tach.and_then(|t| self.rpms.get(t).copied().flatten()),
        }
    }

    /// `(id, name)` of the sensors the selected fan can follow; its own sensor is kept even
    /// when it is currently missing.
    pub fn sensor_choices(&self) -> Vec<(String, String)> {
        let lang = self.settings.lang;
        let mut out: Vec<(String, String)> = self
            .sensors
            .iter()
            .map(|s| (s.id.clone(), i18n::tr(lang, &s.name)))
            .collect();
        if let Some(f) = self.selected_fan()
            && !out.iter().any(|(id, _)| *id == f.sensor)
        {
            out.push((f.sensor.clone(), f.sensor.clone()));
        }
        out
    }

    pub fn sensor_name(&self, id: &str) -> String {
        self.sensors
            .iter()
            .find(|s| s.id == id)
            .map_or(id.to_owned(), |s| i18n::tr(self.settings.lang, &s.name))
    }

    /// Header line: missing admin rights and what the hardware layer found or failed to open.
    pub fn status_line(&self) -> String {
        let mut parts = Vec::new();
        if !elevate::is_elevated() {
            parts.push(i18n::not_elevated(self.settings.lang));
        }
        parts.extend(self.hw.status.iter().cloned());
        parts.join(" · ")
    }

    /// What the app itself found, appended to the hardware report.
    pub fn report_extra(&self) -> String {
        let rpms: Vec<String> = self
            .rpms
            .iter()
            .enumerate()
            .map(|(i, r)| format!("{}: {}", i + 1, r.map_or("-".into(), |r| format!("{r:.0}"))))
            .collect();
        format!(
            "admin: {}\nstatus: {}\noutputs: {} PWM, {} tachometers\nrpm: {}\n\n{}",
            elevate::is_elevated(),
            self.hw.status.join(" | "),
            self.hw.pwm_count(),
            self.hw.tach_count(),
            rpms.join(", "),
            fans::serialize(&self.draft)
        )
    }

    /// Saves the draft; the first save also turns on "Start with Windows", since saving means
    /// "use this from now on", including after a restart.
    pub fn commit(&mut self) -> Result<(), String> {
        self.save().map_err(|e| e.to_string())?;
        if !self.settings.start_with_windows && autostart::set(true).is_ok() {
            self.settings.start_with_windows = true;
            self.settings.save().map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn rebuild_engine(&mut self) {
        let previous: HashMap<String, f32> = self
            .engine
            .controls()
            .iter()
            .map(|c| (c.fan.0.clone(), c.output()))
            .collect();
        self.engine = fans::engine(&self.saved);
        for c in self.engine.controls_mut() {
            c.set_output(previous.get(&c.fan.0).copied().unwrap_or(SEED_PERCENT));
        }
    }

    /// Makes the draft the active configuration and writes it to disk.
    pub fn save(&mut self) -> std::io::Result<()> {
        for ch in self
            .saved
            .iter()
            .filter(|f| f.controllable())
            .filter_map(|f| f.pwm)
        {
            if !self
                .draft
                .iter()
                .any(|f| f.pwm == Some(ch) && f.controllable())
            {
                self.hw.release(ch);
            }
        }
        for g in self
            .saved
            .iter()
            .filter(|f| f.gpu_control)
            .filter_map(|f| f.gpu)
        {
            if !self.draft.iter().any(|f| f.gpu == Some(g) && f.gpu_control) {
                self.hw.release_gpu(g);
            }
        }
        self.saved = self.draft.clone();
        self.rebuild_engine();
        fans::save(&self.saved)
    }

    pub fn discard(&mut self) {
        self.draft = self.saved.clone();
        self.selected = self.selected.min(self.draft.len().saturating_sub(1));
    }

    /// Hands every output to the BIOS (GPU fans to their driver) and starts sweeping the first.
    pub fn start_scan(&mut self) {
        self.hw.release_all();
        let scan = Scan::new(self.hw.pwm_count(), self.hw.tach_count());
        if let Some(ch) = scan.channel() {
            self.hw.set_pwm(ch, scan.percent());
        }
        self.scan = Some(scan);
    }

    fn record_history(&mut self) {
        for s in &self.sensors {
            let Some(t) = s.temp else { continue };
            let samples = self.history.entry(s.id.clone()).or_default();
            if samples.len() == HISTORY {
                samples.pop_front();
            }
            samples.push_back(t);
        }
    }

    /// A saved fan follows a GPU, so its temperature must be read even with the window hidden.
    fn needs_gpu(&self) -> bool {
        self.saved
            .iter()
            .any(|f| f.controllable() && f.sensor.starts_with("gpu"))
    }

    /// Reads everything (GPUs only when `visible` or a fan needs them), then advances the
    /// scanner or drives the saved fans. Returns `true` when a scan just finished.
    pub fn tick(&mut self, visible: bool) -> bool {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32();
        self.last = now;
        let read_gpu = visible || self.needs_gpu();
        self.sensors = self.hw.sensors(read_gpu);
        self.rpms = self.hw.rpms();
        self.record_history();

        if let Some(scan) = &mut self.scan {
            if let Some(ch) = scan.channel()
                && scan.update(dt, &self.rpms)
            {
                self.hw.release(ch);
            }
            if let Some(ch) = scan.channel() {
                self.hw.set_pwm(ch, scan.percent());
                return false;
            }
            let found = scan.result();
            self.scan = None;
            let previous = if self.draft.is_empty() {
                &self.saved
            } else {
                &self.draft
            };
            self.draft =
                fans::with_gpu_fans(fans::from_scan(&found, previous), &gpu_list(&self.hw));
            self.selected = 0;
            if !self.settings.scanned {
                self.settings.scanned = true;
                let _ = self.settings.save();
            }
            return true;
        }

        let mut readings = Readings::new();
        for s in &self.sensors {
            if let Some(t) = s.temp {
                readings.set(s.id.as_str(), t);
            }
        }
        for (fan, percent) in self.engine.tick(&readings, dt) {
            let Some(f) = self.saved.iter().find(|f| f.id == fan.0) else {
                continue;
            };
            if let Some(ch) = f.pwm {
                self.hw.set_pwm(ch, percent);
            } else if let Some(g) = f.gpu.filter(|_| f.gpu_control) {
                self.hw.set_gpu_fan(g, percent);
            }
        }
        false
    }
}
