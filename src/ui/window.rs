//! The window of the app: Edge or Chrome show one page without tabs and address bar. Every Windows 11 has Edge. Without either
//! the default browser opens it.

use crate::programs::hidden;
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn open(url: &str) -> bool {
    browsers().into_iter().any(|(program, used)| {
        let mut command = Command::new(program);
        command.args([
            &format!("--app={url}"),
            "--window-size=1180,820",
            "--no-first-run",
        ]);
        if !used {
            // an Edge that starts for the first time signs in to the Windows account by itself and begins to sync
            command.arg("--guest");
        }
        hidden(&mut command).spawn().is_ok()
    }) || default_browser(url)
}

/// Each browser that is here, and whether somebody has used it before.
#[cfg(windows)]
fn browsers() -> Vec<(PathBuf, bool)> {
    const EDGE: (&str, &str) = ("Microsoft/Edge/Application/msedge.exe", "Microsoft/Edge");
    const CHROME: (&str, &str) = ("Google/Chrome/Application/chrome.exe", "Google/Chrome");
    let folder = |name: &str| {
        let folder = PathBuf::from(std::env::var_os(name)?);
        folder.is_absolute().then_some(folder)
    };
    let places = [
        ("ProgramFiles(x86)", EDGE),
        ("ProgramFiles", EDGE),
        ("ProgramFiles", CHROME),
        ("ProgramFiles(x86)", CHROME),
        ("LOCALAPPDATA", CHROME),
    ];
    let here = |(place, (program, own)): (&str, (&str, &str))| {
        let program = folder(place)?.join(program);
        let state = folder("LOCALAPPDATA")?
            .join(own)
            .join("User Data/Local State");
        program.is_file().then(|| (program, state.is_file()))
    };
    places.into_iter().filter_map(here).collect()
}

#[cfg(not(windows))]
fn browsers() -> Vec<(PathBuf, bool)> {
    Vec::new()
}

/// Through the system's own program by its full path.
#[cfg(windows)]
fn default_browser(url: &str) -> bool {
    let Some(root) = std::env::var_os("SystemRoot") else {
        return false;
    };
    let program = Path::new(&root).join("System32").join("rundll32.exe");
    let status = hidden(&mut Command::new(program))
        .args(["url.dll,FileProtocolHandler", url])
        .status();
    status.is_ok_and(|s| s.success())
}

#[cfg(not(windows))]
fn default_browser(_url: &str) -> bool {
    false
}

/// A folder in Explorer, or a note in the program that opens such files.
#[cfg(windows)]
pub fn show(path: &Path) -> Result<(), String> {
    let root = std::env::var_os("SystemRoot").ok_or("Missing SystemRoot")?;
    let program = Path::new(&root).join("explorer.exe");
    let mut command = Command::new(program);
    std::os::windows::process::CommandExt::raw_arg(&mut command, argument(path));
    let started = command.spawn();
    started
        .map(|_| ())
        .map_err(|e| format!("Explorer does not start: {e}."))
}

/// Explorer takes a slash for an option and a comma for the next one, but not between quotes.
#[cfg(any(windows, test))]
fn argument(path: &Path) -> String {
    format!("\"{}\"", path.display().to_string().replace('/', "\\"))
}

#[cfg(not(windows))]
pub fn show(_path: &Path) -> Result<(), String> {
    Err("Open it in your file manager.".into())
}

/// By a double-click or by typing `hive`, not by an agent, which always gives pipes. Explorer gives a console, or with the
/// setting in hive.manifest (Windows 11 24H2 and later) nothing at all.
#[cfg(windows)]
pub fn started_by_hand() -> bool {
    use std::io::IsTerminal;
    use std::os::windows::io::AsRawHandle;
    let stdin = std::io::stdin();
    stdin.is_terminal() || stdin.as_raw_handle().is_null()
}

#[cfg(not(windows))]
pub fn started_by_hand() -> bool {
    false
}

/// Close the console window that an older Windows opened only for this program.
#[cfg(windows)]
pub fn leave_own_console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
        fn FreeConsole() -> i32;
    }
    let mut list = [0u32; 2];
    // SAFETY: the list has room for the two entries it announces, and FreeConsole takes nothing.
    unsafe {
        if GetConsoleProcessList(list.as_mut_ptr(), 2) == 1 {
            FreeConsole();
        }
    }
}

#[cfg(not(windows))]
pub fn leave_own_console() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_a_path_stays_one_argument() {
        for (path, wanted) in [
            ("D:/My notes, all", "\"D:\\My notes, all\""),
            ("D:\\a\\_memory.md", "\"D:\\a\\_memory.md\""),
        ] {
            assert_eq!(argument(Path::new(path)), wanted);
        }
    }
}
