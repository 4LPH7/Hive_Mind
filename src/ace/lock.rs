//! Stable lock files are never unlinked. The OS releases ownership on close or crash.

use super::*;

pub fn get_hostname() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "localhost".to_string())
}

#[cfg(windows)]
pub fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(
            dwDesiredAccess: u32,
            bInheritHandle: i32,
            dwProcessId: u32,
        ) -> *mut std::ffi::c_void;
        fn CloseHandle(hObject: *mut std::ffi::c_void) -> i32;
    }
    unsafe {
        let handle = OpenProcess(0x1000, 0, pid);
        if handle.is_null() {
            // Only ERROR_INVALID_PARAMETER proves the PID no longer exists.
            return std::io::Error::last_os_error().raw_os_error() != Some(87);
        }
        CloseHandle(handle);
        true
    }
}

#[cfg(unix)]
pub fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    let Ok(pid) = i32::try_from(pid) else {
        return true;
    };
    // Treat permission failures as live. ESRCH is the only proof of absence.
    unsafe { kill(pid, 0) == 0 || std::io::Error::last_os_error().raw_os_error() != Some(3) }
}

#[derive(Debug)]
pub struct PlaybookLock {
    _file: fs::File,
}

impl PlaybookLock {
    pub fn acquire(path: &Path, timeout: std::time::Duration) -> Result<Self, String> {
        let lock_path = path.with_extension("lock");
        let error = |e: std::io::Error| format!("{}: {e}", lock_path.display());
        let mut file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(error)?;
        let start = std::time::Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => break,
                Err(std::fs::TryLockError::Error(e)) => return Err(error(e)),
                Err(std::fs::TryLockError::WouldBlock) => {
                    let left = timeout.saturating_sub(start.elapsed());
                    if left.is_zero() {
                        return Err(format!("timed out locking {}", lock_path.display()));
                    }
                    std::thread::sleep(left.min(std::time::Duration::from_millis(20)));
                }
            }
        }

        // Legacy clients wrote pid:host:timestamp:nonce. Never evict a live or unknown owner.
        if file.metadata().map_err(error)?.len() != 0 {
            let content = std::io::read_to_string(&mut file).map_err(error)?;
            let mut parts = content.split(':');
            let pid = parts
                .next()
                .and_then(|p| p.parse::<u32>().ok())
                .unwrap_or(0);
            let host = parts.next().unwrap_or("");
            if host != get_hostname() {
                return Err(format!("playbook locked by foreign host {host}"));
            }
            if pid == 0 || is_pid_alive(pid) {
                return Err(format!("legacy playbook lock held by pid {pid}"));
            }
            file.set_len(0).map_err(error)?;
        }
        Ok(Self { _file: file })
    }
}
