//! Running as administrator on Windows (ARCHITECTURE §5.8).
//!
//! Windows drops mouse and keyboard input that a normal program sends to a
//! window running as administrator (Windows Terminal (Admin), Registry Editor,
//! an installer), and `SendInput` still reports success. The helper then sees
//! that window but cannot use it. KOOMPI Remote normally runs as a normal
//! program, so the person at this computer can restart it as administrator:
//! Windows asks them (UAC), and the same device, ID and settings come back
//! with the right to control those windows. It lasts until the app is closed.
//!
//! What this module takes care of:
//! * The new copy waits for the old one to end ([`wait_for_previous`]): only
//!   one KOOMPI Remote may run (tauri-plugin-single-instance).
//! * A later normal start cannot open the administrator copy's mutex, and the
//!   plugin takes that for "nobody is running": it would register the same ID
//!   twice. [`hand_over_to_admin_copy`] catches that before the plugin runs.
//! * Windows' own UAC prompt stays out of reach: it is on a separate, secure
//!   desktop, so the person at the computer answers it.

use serde::Serialize;

/// Whether KOOMPI Remote can control windows that run as administrator.
/// Serialises as the bridge's `AdminMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum AdminMode {
    /// Not Windows, or a `KR_PROFILE` instance (the restart cannot pass it on).
    NotApplicable,
    /// Running as administrator.
    On,
    /// Running normally; the user is an administrator and can restart it.
    Available,
    /// Running normally in a standard account. Another account's administrator
    /// password would start the app with that account's data, so as another
    /// device with another ID: not offered.
    StandardAccount,
}

/// `--after=<pid>`: started as administrator by that process, which is ending.
const AFTER_ARG: &str = "--after=";

#[cfg_attr(not(windows), allow(dead_code))]
fn previous_pid<S: AsRef<str>>(mut args: impl Iterator<Item = S>) -> Option<u32> {
    args.find_map(|a| a.as_ref().strip_prefix(AFTER_ARG)?.parse().ok())
}

#[cfg(not(windows))]
mod imp {
    use super::AdminMode;

    pub fn mode() -> AdminMode {
        AdminMode::NotApplicable
    }

    pub fn start_as_admin(_owner: isize) -> Result<bool, String> {
        Err("Only Windows can restart the app as administrator".into())
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::{OsStr, c_void};
    use std::io;
    use std::mem::{size_of, zeroed};
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use std::time::Duration;

    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_CANCELLED, GetLastError, HANDLE, HWND, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_ELEVATION_TYPE, TOKEN_INFORMATION_CLASS, TOKEN_QUERY,
        TokenElevation, TokenElevationType, TokenElevationTypeLimited,
    };
    use windows_sys::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
    };
    use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, MUTEX_ALL_ACCESS, OpenMutexW, OpenProcess, OpenProcessToken, PROCESS_SYNCHRONIZE,
        WaitForSingleObject,
    };
    use windows_sys::Win32::UI::Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, ChangeWindowMessageFilterEx, FindWindowW, GetWindowThreadProcessId, MSGFLT_ALLOW,
        SMTO_NORMAL, SW_SHOWNORMAL, SendMessageTimeoutW, WM_COPYDATA,
    };

    use super::{AFTER_ARG, AdminMode, previous_pid};

    /// Longest the administrator copy waits for the old one to end.
    const PREVIOUS_EXIT_MS: u32 = 15_000;
    /// tauri-plugin-single-instance's message: cwd and arguments, NUL between them.
    const SINGLE_INSTANCE_DATA_NUL: usize = 1543;
    const FORWARD_TIMEOUT_MS: u32 = 10_000;

    /// A kernel handle, closed on drop.
    struct Handle(HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: an open handle this struct owns.
            unsafe { CloseHandle(self.0) };
        }
    }

    fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
        s.as_ref().encode_wide().chain(Some(0)).collect()
    }

    /// One fixed-size value of this process's token.
    fn token_info<T>(class: TOKEN_INFORMATION_CLASS) -> io::Result<T> {
        // SAFETY: `T` is the plain C type of `class` (callers below), zeroes are
        // valid for it, and the size passed is its size.
        unsafe {
            let mut token: HANDLE = null_mut();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
                return Err(io::Error::last_os_error());
            }
            let token = Handle(token);
            let mut value: T = zeroed();
            let mut len = 0;
            let size = size_of::<T>() as u32;
            if GetTokenInformation(token.0, class, (&raw mut value).cast::<c_void>(), size, &mut len) == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(value)
        }
    }

    pub fn is_admin() -> bool {
        match token_info::<TOKEN_ELEVATION>(TokenElevation) {
            Ok(elevation) => elevation.TokenIsElevated != 0,
            Err(e) => {
                log::warn!("cannot tell whether the app runs as administrator: {e}");
                false
            }
        }
    }

    pub fn mode() -> AdminMode {
        if is_admin() {
            return AdminMode::On;
        }
        if !matches!(crate::platform::profile_from_env(), Ok(None)) {
            return AdminMode::NotApplicable;
        }
        // "Limited": an administrator's everyday token, with a full one behind UAC.
        match token_info::<TOKEN_ELEVATION_TYPE>(TokenElevationType) {
            Ok(kind) if kind == TokenElevationTypeLimited => AdminMode::Available,
            _ => AdminMode::StandardAccount,
        }
    }

    /// Ask Windows (UAC prompt, in front of the window `owner`) to start this
    /// program as administrator. Blocks until the user answers. `false`: they said No.
    pub fn start_as_admin(owner: isize) -> Result<bool, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let verb = wide("runas");
        let file = wide(&exe);
        let params = wide(format!("{AFTER_ARG}{}", std::process::id()));
        // SAFETY: the strings outlive the call, `cbSize` matches the struct, and
        // COM is only released when this call initialised it.
        unsafe {
            let com = CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
            let mut info: SHELLEXECUTEINFOW = zeroed();
            info.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
            // This thread has no message loop.
            info.fMask = SEE_MASK_NOASYNC;
            info.hwnd = owner as HWND;
            info.lpVerb = verb.as_ptr();
            info.lpFile = file.as_ptr();
            info.lpParameters = params.as_ptr();
            info.nShow = SW_SHOWNORMAL;
            let started = ShellExecuteExW(&mut info) != 0;
            let error = GetLastError();
            if com >= 0 {
                CoUninitialize();
            }
            match (started, error) {
                (true, _) => Ok(true),
                (false, ERROR_CANCELLED) => Ok(false),
                (false, code) => Err(io::Error::from_raw_os_error(code as i32).to_string()),
            }
        }
    }

    /// Started by [`start_as_admin`]: wait until the old copy has ended.
    pub fn wait_for_previous() {
        let Some(pid) = previous_pid(std::env::args().skip(1)) else { return };
        // SAFETY: plain calls; the handle is checked and closed.
        unsafe {
            let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if process.is_null() {
                return; // already gone
            }
            let process = Handle(process);
            if WaitForSingleObject(process.0, PREVIOUS_EXIT_MS) != WAIT_OBJECT_0 {
                eprintln!("the previous KOOMPI Remote is still running");
            }
        }
    }

    fn single_instance_window(app_id: &str) -> HWND {
        let (class, name) = (wide(format!("{app_id}-sic")), wide(format!("{app_id}-siw")));
        // SAFETY: NUL-terminated strings that outlive the call.
        unsafe { FindWindowW(class.as_ptr(), name.as_ptr()) }
    }

    /// A normal start while an administrator copy runs: pass it our arguments
    /// (it comes to the front, like any second start). `true`: this process must end.
    pub fn hand_over_to_admin_copy(app_id: &str) -> bool {
        let mutex_name = wide(format!("{app_id}-sim"));
        // SAFETY: NUL-terminated name; the handle, if any, is closed.
        let denied = unsafe {
            let mutex = OpenMutexW(MUTEX_ALL_ACCESS, 0, mutex_name.as_ptr());
            if mutex.is_null() {
                GetLastError() == ERROR_ACCESS_DENIED
            } else {
                drop(Handle(mutex));
                false
            }
        };
        if !denied {
            return false; // nobody runs, or a normal copy: the plugin handles both
        }
        // The other copy may still be starting: its window comes after its mutex.
        let mut hwnd = null_mut();
        for _ in 0..40 {
            hwnd = single_instance_window(app_id);
            if !hwnd.is_null() {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        if hwnd.is_null() {
            return true;
        }
        let mut data = std::env::current_dir().unwrap_or_default().to_string_lossy().into_owned();
        for arg in std::env::args_os() {
            data.push('\0');
            data.push_str(&arg.to_string_lossy());
        }
        let message = COPYDATASTRUCT {
            dwData: SINGLE_INSTANCE_DATA_NUL,
            cbData: data.len() as u32,
            lpData: data.as_ptr().cast_mut().cast(),
        };
        // SAFETY: `message` and `data` outlive the synchronous send.
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != 0 {
                AllowSetForegroundWindow(pid);
            }
            let message = (&raw const message) as isize;
            SendMessageTimeoutW(hwnd, WM_COPYDATA, 0, message, SMTO_NORMAL, FORWARD_TIMEOUT_MS, null_mut());
        }
        true
    }

    /// Administrator copy: let a normal second start reach the single-instance
    /// window (all it can ask for is to show the app or connect to an ID).
    pub fn accept_second_starts(app_id: &str) {
        let hwnd = single_instance_window(app_id);
        // SAFETY: a window of this process; no filter struct is passed.
        if hwnd.is_null() || unsafe { ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, null_mut()) } == 0 {
            log::warn!("a second start cannot bring this administrator copy to the front");
        }
    }
}

pub use imp::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_restart_argument_is_read_back_and_is_never_an_id() {
        assert_eq!(previous_pid(["123456789", "--after=4321"].into_iter()), Some(4321));
        assert_eq!(previous_pid(["--after=", "--after=x", "4321"].into_iter()), None);
        // Nine digits: must not make the new copy connect to that device.
        let args = [format!("{AFTER_ARG}123456789")];
        assert_eq!(crate::launch_target(args.iter()), None);
    }

    #[test]
    fn modes_match_the_bridge_contract() {
        let json = |mode| serde_json::to_value(mode).unwrap();
        assert_eq!(json(AdminMode::NotApplicable), "not_applicable");
        assert_eq!(json(AdminMode::On), "on");
        assert_eq!(json(AdminMode::Available), "available");
        assert_eq!(json(AdminMode::StandardAccount), "standard_account");
        if !cfg!(windows) {
            assert_eq!(mode(), AdminMode::NotApplicable);
        }
    }
}
