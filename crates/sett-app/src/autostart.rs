//! "Start with Windows": an elevated logon task without time limit when running as admin
//! (PawnIO needs it), otherwise the per-user Run key. Both launch with `--minimized`.

use std::path::Path;

const TASK: &str = "SETTControl";
const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

pub fn launch_command(exe: &Path) -> String {
    format!("\"{}\" --minimized", exe.display())
}

/// PowerShell registering the logon task. `schtasks /Create` would stop it after 72 h.
pub fn task_script(exe: &Path) -> String {
    let exe = exe.display().to_string().replace('\'', "''");
    format!(
        "$ErrorActionPreference='Stop'; \
         $a=New-ScheduledTaskAction -Execute '{exe}' -Argument '--minimized'; \
         $t=New-ScheduledTaskTrigger -AtLogOn -User $env:USERNAME; \
         $s=New-ScheduledTaskSettingsSet -ExecutionTimeLimit 0 -AllowStartIfOnBatteries \
         -DontStopIfGoingOnBatteries; \
         Register-ScheduledTask -TaskName '{TASK}' -Action $a -Trigger $t -Settings $s \
         -RunLevel Highest -Force | Out-Null"
    )
}

#[cfg(windows)]
fn run_hidden(program: &str, args: &[&str]) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let status = std::process::Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map_err(|e| format!("{program}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{program} exited with {status}"))
    }
}

/// Registers or removes autostart. Tries the elevated logon task first and falls back to
/// the Run key, so it works both elevated and as a standard user.
#[cfg(windows)]
pub fn set(enabled: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let command = launch_command(&exe);
    if enabled {
        let task = run_hidden(
            "powershell",
            &[
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &task_script(&exe),
            ],
        );
        if task.is_ok() {
            let _ = run_hidden("reg", &["delete", RUN_KEY, "/v", TASK, "/f"]);
            return Ok(());
        }
        run_hidden(
            "reg",
            &[
                "add", RUN_KEY, "/v", TASK, "/t", "REG_SZ", "/d", &command, "/f",
            ],
        )
    } else {
        let task = run_hidden("schtasks", &["/Delete", "/F", "/TN", TASK]);
        let key = run_hidden("reg", &["delete", RUN_KEY, "/v", TASK, "/f"]);
        // Either one existing is enough; both missing just means nothing to remove.
        task.or(key).or(Ok(()))
    }
}

#[cfg(not(windows))]
pub fn set(_enabled: bool) -> Result<(), String> {
    Err("autostart is only supported on Windows".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn launch_command_quotes_path_and_starts_minimized() {
        assert_eq!(
            launch_command(Path::new(r"C:\Program Files\SETT\sett-app.exe")),
            r#""C:\Program Files\SETT\sett-app.exe" --minimized"#
        );
    }

    #[test]
    fn task_has_no_time_limit_and_escapes_quotes() {
        let script = task_script(Path::new(r"C:\Bob's\SETTControl.exe"));
        assert!(script.contains(r"-Execute 'C:\Bob''s\SETTControl.exe'"));
        assert!(script.contains("-ExecutionTimeLimit 0"));
        assert!(script.contains("-RunLevel Highest"));
    }
}
