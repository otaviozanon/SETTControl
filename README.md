<div align="center">

# ⚡ SETTControl

Fan curves, motherboard fan control and GPU fan control for Windows.

One native executable, no installer, no runtime, no service. All settings are plain `.ini` files under `%APPDATA%\SETTControl`.

</div>

## Features

- **Fan discovery** — the scanner takes each PWM output from 0 % to 100 % for 10 s and watches every tachometer, pairing each output with the fan that followed it. Fans that spin but follow no output are listed as fixed-speed (read-only).
- **Fan curves** — drag points, double-click to add and right-click to remove. Each fan has its own sensor, minimum speed, optional stop-below-minimum and response speed (Fast / Balanced / Quiet).
- **Read-only awareness** — an output with PWM but no RPM reading stays read-only, because SETTControl cannot confirm a fan is attached. Read-only fans can be hidden from the sidebar in one click.
- **GPU fans** — AMD through ADLX (manual fan tuning, RX 5000 or newer) and NVIDIA through NVML (driver R520 or newer). When the driver refuses control, the fan is shown read-only instead.
- **Temperature sensors** — CPU package through PawnIO (Intel and AMD), board temperatures through the Super I/O chip, and GPU temperatures. The tray tooltip shows the hottest reading.
- **Native look** — plain Win32 and GDI+, follows DPI scaling, dark title bar, tray icon. English and Portuguese.
- **Start with Windows** — turns on automatically on the first save; can be disabled in Settings. Starts minimized to the tray.
- **Diagnostics** — one click dumps the board, Super I/O registers, CPU/GPU and the app's own findings to a report and opens a GitHub board-report issue.

## Install

Download `SETTControl.exe` from the [latest release](https://github.com/otaviozanon/SETTControl/releases/latest) and run it. There is no install step.

Administrator rights are required: SETTControl asks for elevation at launch, because fan control and CPU temperature go through the signed [PawnIO](https://pawnio.eu) driver. Install the driver once from `pawnio.eu` (or `winget install namazso.PawnIO`). Without PawnIO the app still starts, but board fans and CPU temperature are unavailable.

The first version supports ITE **IT8613E** Super I/O boards. If your board is not detected, use **Settings → Diagnostics → Create report and open issue** so support can be added.

## Usage

1. Click **Scan fans** on first run and let the scanner sweep every output (10 s per output).
2. Pick a fan in the sidebar, choose which sensor it follows and shape its curve.
3. Click **Save**. From then on the saved curves drive the fans, including after a Windows restart.
4. **Settings** holds language, start with Windows and the hardware report.

Fan names, curves and order are stored in `fans.ini`. Outputs without an RPM reading are read-only; click **Hide from list** in their panel and use **Hidden** in the sidebar to show them again.

## How it works

- **Scanner** — every PWM output is held at 0 %, ramped to 100 % and held there for 10 s. The tachometer with the largest response is assigned to that output; unclaimed spinning tachometers are fixed-speed fans.
- **Control loop** — one tick per second reads the sensors and advances each curve with hysteresis and rate limiting. Unchanged duties are reasserted every 30 s in case the firmware took an output back.
- **Super I/O** — detection and the register map follow LibreHardwareMonitor (`IT87XX.cs`), reached through the PawnIO `LpcIO` module.
- **GPU fans** — ADLX on AMD and NVML on NVIDIA, loaded from the installed driver. Every backend hands the fan back to the driver when SETTControl exits or control is removed.
- **UI** — a double-buffered GDI+ canvas in a plain Win32 window, so the whole app is one small exe with no framework.

## Credits

- [PawnIO](https://pawnio.eu) by namazso — the signed driver and the `LpcIO`, `IntelMSR` and `AMDFamily17` modules embedded in this project (driver GPL-2.0, modules LGPL-2.1, see `crates/sett-hw/assets/pawnio/COPYING.LGPL-2.1`).
- [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor) — Super I/O detection tables and ITE register map.
- [FanControl](https://getfancontrol.com) — inspiration for the curve engine and the fan-first UI.

Not affiliated with or endorsed by AMD, NVIDIA, Intel, Microsoft or any motherboard vendor. All trademarks belong to their owners.

## License

This program is free software: you can redistribute it and/or modify it under the terms of the
[GNU General Public License version 3](LICENSE) as published by the Free Software Foundation.

It is distributed in the hope that it will be useful, but **without any warranty**; without even
the implied warranty of merchantability or fitness for a particular purpose. See the LICENSE file
for details.
