//! App logic behind the window in `src/win32`: fan configuration, settings, state and
//! control loop, strings, Windows integration.

pub mod autostart;
pub mod chrome;
pub mod diag;
pub mod elevate;
pub mod fans;
pub mod i18n;
pub mod icon;
pub mod process;
pub mod settings;
pub mod simple;
pub mod state;
pub mod view;

use std::time::Duration;

/// One clock for polling, control and UI, like FanControl: faster polling buys nothing for
/// fans and costs game frame times.
pub const TICK: Duration = Duration::from_millis(1000);
pub const TITLE: &str = "SETTControl";
