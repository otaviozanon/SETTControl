//! Hardware report for adding a board: system info, PawnIO status, Super I/O chips with a
//! full hardware-monitor register dump, CPU and GPU temperatures. Read-only. Users paste it
//! into a "Board report" issue on GitHub.

pub const REPO: &str = "https://github.com/otaviozanon/SETTControl";
/// GitHub issue fields hold ~65k characters.
const MAX_LEN: usize = 60_000;

/// New "Board report" issue with the title filled in; the report itself is pasted by hand
/// because it is too long for a URL.
pub fn issue_url(board: &str) -> String {
    let title: String = format!("[Board] {board}")
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect();
    format!("{REPO}/issues/new?template=board_report.yml&title={title}")
}

fn truncate(mut text: String) -> String {
    if text.len() > MAX_LEN {
        let mut cut = MAX_LEN;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
        text.push_str("\n[truncated]\n");
    }
    text
}

#[cfg(windows)]
mod device {
    use std::fmt::Write as _;

    use crate::{
        cputemp::CpuTemp,
        gpu::Gpu,
        isa::IsaMutex,
        lpc,
        pawnio::{LPCIO_MODULE, PawnIo},
    };

    const BANKS: u8 = 8;

    fn powershell(script: &str) -> String {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("powershell")
            .args(["-NoProfile", "-Command", script])
            .creation_flags(0x0800_0000)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
            .unwrap_or_else(|e| format!("(powershell failed: {e})"))
    }

    /// Motherboard manufacturer and model, e.g. "SOYO SY-YL B550M".
    pub fn board() -> String {
        powershell("$b=Get-CimInstance Win32_BaseBoard; \"$($b.Manufacturer) $($b.Product)\"")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn super_io(r: &mut String) {
        let mut run = || -> Result<(), crate::HwError> {
            let mut pio = PawnIo::open(LPCIO_MODULE)?;
            let isa = IsaMutex::open()?;
            let _bus = isa.lock(500)?;
            let chips = lpc::detect(&mut pio)?;
            if chips.is_empty() {
                let _ = writeln!(r, "No Super I/O chip found at 0x2E/0x4E.");
            }
            for chip in &chips {
                let _ = writeln!(r, "{chip}");
            }
            for chip in chips.iter().filter(|c| c.base.is_some()) {
                let _ = writeln!(r, "\n-- Register dump: {chip} --");
                r.push_str(&lpc::dump_hwm(&mut pio, chip, BANKS)?.to_text());
            }
            Ok(())
        };
        if let Err(e) = run() {
            let _ = writeln!(r, "error: {e}");
        }
    }

    /// The full report; `extra` (what the app found, may be empty) is appended as is.
    pub fn build(extra: &str) -> String {
        let mut r = String::new();
        let _ = writeln!(
            r,
            "SETTControl hardware report v{}\n",
            env!("SETT_VERSION")
        );
        let _ = writeln!(r, "== System ==");
        let _ = writeln!(
            r,
            "{}",
            powershell(
                "$b=Get-CimInstance Win32_BaseBoard; $s=Get-CimInstance Win32_BIOS; \
                 $c=Get-CimInstance Win32_Processor; \
                 \"Board: $($b.Manufacturer) $($b.Product) $($b.Version)\"; \
                 \"BIOS:  $($s.Manufacturer) $($s.SMBIOSBIOSVersion)\"; \
                 \"CPU:   $($c.Name.Trim())\"; \
                 Get-CimInstance Win32_VideoController | ForEach-Object { \
                   \"GPU:   $($_.Name) (driver $($_.DriverVersion))\" }; \
                 \"OS:    $((Get-CimInstance Win32_OperatingSystem).Caption) \
                   $([Environment]::OSVersion.Version)\""
            )
        );
        let _ = writeln!(r, "\n== PawnIO ==");
        let _ = writeln!(
            r,
            "{}",
            powershell(
                "$s=Get-Service PawnIO -ErrorAction SilentlyContinue; \
                 if($s){\"service: $($s.Status)\"}else{'service: NOT INSTALLED'}"
            )
        );
        let _ = writeln!(r, "\n== Super I/O ==");
        super_io(&mut r);

        let _ = writeln!(r, "\n== Temperatures ==");
        match CpuTemp::open() {
            Ok(mut cpu) => {
                let samples: Vec<String> = (0..3)
                    .map(|_| {
                        std::thread::sleep(std::time::Duration::from_millis(300));
                        cpu.read().map_or("-".into(), |t| format!("{t:.1}"))
                    })
                    .collect();
                let _ = writeln!(r, "CPU: {} C", samples.join(" / "));
            }
            Err(e) => {
                let _ = writeln!(r, "CPU: error: {e}");
            }
        }
        for gpu in Gpu::detect_all() {
            let t = gpu
                .temp()
                .map_or("no reading".into(), |t| format!("{t:.1} C"));
            let _ = writeln!(r, "GPU {}: {t}", gpu.name);
        }
        if !extra.is_empty() {
            let _ = writeln!(r, "\n== SETTControl ==\n{extra}");
        }
        super::truncate(r)
    }
}

#[cfg(windows)]
pub use device::{board, build};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issue_url_uses_the_board_template_and_encodes_the_title() {
        assert_eq!(
            issue_url("SOYO SY-YL B550M"),
            format!(
                "{REPO}/issues/new?template=board_report.yml&title=%5BBoard%5D%20SOYO%20SY-YL%20B550M"
            )
        );
    }

    #[test]
    fn long_reports_are_cut_on_a_char_boundary() {
        let text = truncate("é".repeat(MAX_LEN));
        assert!(text.len() <= MAX_LEN + 20);
        assert!(text.ends_with("[truncated]\n"));
        assert_eq!(truncate("short".into()), "short");
    }
}
