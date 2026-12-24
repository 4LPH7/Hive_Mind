//! Other programs that hive starts.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The first of `names` in the folders of `PATH`, then in `more`, by its full path. Windows itself would look beside hive.exe
/// first, and hive.exe can lie in a download folder, where any website can put a file.
pub fn find(names: &[&str], more: &[PathBuf], not_in: &[&Path]) -> Option<PathBuf> {
    let own = std::env::current_exe().unwrap_or_default();
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .chain(more.iter().cloned())
        .filter(|dir| dir.is_absolute() && own.parent() != Some(dir) && !not_in.contains(&&**dir))
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|p| p.is_file())
}

/// `git` or `cargo`. When it is not on this PC, a path where nothing is: starting it fails, as it should.
pub fn command(name: &str) -> Command {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let nowhere = || {
        let root = std::env::var_os("SystemRoot").map(PathBuf::from);
        root.map_or_else(|| file.clone().into(), |r| r.join("System32").join(&file))
    };
    let program = find(&[&file], &[], &[]).unwrap_or_else(nowhere);
    Command::new(program)
}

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_a_program_beside_hive_is_never_started() {
        let own = std::env::current_exe().unwrap();
        let name = own.file_name().unwrap().to_str().unwrap();
        let here = own.parent().unwrap();
        assert!(find(&[name], &[here.into()], &[]).is_none());

        let dir = std::env::temp_dir().join(format!("hive-find-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("only-here.exe"), "").unwrap();
        let found = |not_in: &[&Path]| find(&["only-here.exe"], std::slice::from_ref(&dir), not_in);
        assert_eq!(found(&[]), Some(dir.join("only-here.exe")));
        assert!(found(&[&dir]).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
