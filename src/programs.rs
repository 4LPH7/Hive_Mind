//! Other programs that hive starts.

use std::path::PathBuf;
use std::process::Command;

/// Without a window. Opened from Explorer, or by an agent, hive has no console, and then Windows would give a new one to
/// every console program that hive starts, for everybody to see.
pub fn hidden(command: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::os::windows::process::CommandExt::creation_flags(command, CREATE_NO_WINDOW);
    }
    command
}

/// Windows' own PowerShell by its full path, to run `script`. Values go in as environment variables, never as code.
pub fn powershell(script: &str) -> Result<Command, String> {
    let root = std::env::var_os("SystemRoot").ok_or("Missing SystemRoot")?;
    let shell = PathBuf::from(root).join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let mut command = Command::new(shell);
    command.args(["-NoLogo", "-NoProfile", "-STA", "-Command", script]);
    Ok(command)
}

/// The same without a window: what it prints, trimmed.
pub fn powershell_says(script: &str, values: &[(&str, &str)]) -> Result<String, String> {
    let mut command = powershell(script)?;
    let out = hidden(&mut command)
        .envs(values.iter().copied())
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("Cannot open Windows PowerShell: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}
