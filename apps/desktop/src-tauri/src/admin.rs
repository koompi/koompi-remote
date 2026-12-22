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
//! Or for good ("always"): setup asks once, or the app after an update. An
//! administrator copy then registers a scheduled task that runs the app with
//! the user's full rights, and a normal start runs that task instead of
//! itself ([`start_through_task`]), so no prompt. Only for a copy in Program
//! Files, which a normal program cannot replace ([`can_always`]). The choice is
//! kept in HKLM, which only an administrator can change.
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

/// What the UI shows (contract.ts `AdminStatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminStatus {
    pub mode: AdminMode,
    /// Every start is as administrator, without a prompt.
    pub always: bool,
    /// `always` can be turned on here (installed in Program Files).
    pub can_always: bool,
    /// Nobody has answered the question yet, in setup or in the app.
    pub ask: bool,
}

/// Command lines this program understands besides a device ID.
/// Setup and uninstall, as administrator ([`setup_command`]): `on`, `off`, `check`, `remove`.
#[cfg_attr(not(windows), allow(dead_code))]
const ADMIN_APPS_ARG: &str = "--admin-apps=";
/// With [`AFTER_ARG`]: also open as administrator from now on.
#[cfg_attr(not(windows), allow(dead_code))]
const ALWAYS_ARG: &str = "--always-admin";
/// Setup, as the signed-in user: remove their copy from before 0.1.8 ([`remove_old_copy`]).
#[cfg_attr(not(windows), allow(dead_code))]
const REMOVE_OLD_ARG: &str = "--remove-old-copy";

/// The scheduled task: the user's full rights in their own session, no trigger,
/// no time limit, normal priority (tasks get a lower one by default).
#[cfg_attr(not(windows), allow(dead_code))]
fn task_xml(exe: &str, sid: &str) -> String {
    let exe = exe.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Opens KOOMPI Remote as administrator, so a helper can control administrator apps. Turn it off in KOOMPI Remote, Settings, Permissions.</Description>
  </RegistrationInfo>
  <Triggers />
  <Principals>
    <Principal id="Author">
      <UserId>{sid}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>Parallel</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>false</AllowHardTerminate>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>5</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>"{exe}"</Command>
    </Exec>
  </Actions>
</Task>
"#
    )
}

/// `--after=<pid>`: started as administrator by that process, which is ending.
const AFTER_ARG: &str = "--after=";

#[cfg_attr(not(windows), allow(dead_code))]
fn previous_pid<S: AsRef<str>>(mut args: impl Iterator<Item = S>) -> Option<u32> {
    args.find_map(|a| a.as_ref().strip_prefix(AFTER_ARG)?.parse().ok())
}

#[cfg(not(windows))]
mod imp {
    use super::{AdminMode, AdminStatus};

    const ONLY_WINDOWS: &str = "Only Windows can run the app as administrator";

    pub fn mode() -> AdminMode {
        AdminMode::NotApplicable
    }

    pub fn status() -> AdminStatus {
        AdminStatus { mode: mode(), always: false, can_always: false, ask: false }
    }

    pub fn start_as_admin(_owner: isize, _always: bool) -> Result<bool, String> {
        Err(ONLY_WINDOWS.into())
    }

    pub fn set_always(_on: bool) -> Result<(), String> {
        Err(ONLY_WINDOWS.into())
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::{OsStr, c_void};
    use std::io;
    use std::mem::{size_of, zeroed};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::ptr::{null, null_mut};
    use std::time::{Duration, Instant};

    use windows_sys::core::GUID;
    use windows_sys::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_CANCELLED, ERROR_SUCCESS, GetLastError, HANDLE, HWND, LocalFree,
        WAIT_OBJECT_0,
    };
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_ELEVATION_TYPE, TOKEN_INFORMATION_CLASS, TOKEN_QUERY,
        TOKEN_USER, TokenElevation, TokenElevationType, TokenElevationTypeFull, TokenElevationTypeLimited, TokenUser,
    };
    use windows_sys::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    };
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_SET_VALUE, KEY_WOW64_64KEY, REG_DWORD,
        REG_OPTION_NON_VOLATILE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY, RegCloseKey,
        RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegEnumValueW, RegGetValueW, RegSetValueExW,
    };
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    use windows_sys::Win32::System::DataExchange::COPYDATASTRUCT;
    use windows_sys::Win32::System::Threading::{
        CREATE_NO_WINDOW, CreateMutexW, GetCurrentProcess, MUTEX_ALL_ACCESS, OpenMutexW, OpenProcess,
        OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    use windows_sys::Win32::UI::Shell::{
        FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_ProgramFiles, FOLDERID_Programs, SEE_MASK_NOASYNC,
        SHELLEXECUTEINFOW, SHGetKnownFolderPath, ShellExecuteExW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, ChangeWindowMessageFilterEx, FindWindowW, GetShellWindow, GetWindowThreadProcessId,
        MSGFLT_ALLOW, SMTO_NORMAL, SW_SHOWNORMAL, SendMessageTimeoutW, WM_COPYDATA,
    };

    use super::{
        ADMIN_APPS_ARG, AFTER_ARG, ALWAYS_ARG, AdminMode, AdminStatus, REMOVE_OLD_ARG, previous_pid, task_xml,
    };

    /// Longest the administrator copy waits for the old one to end.
    const PREVIOUS_EXIT_MS: u32 = 15_000;
    /// tauri-plugin-single-instance's message: cwd and arguments, NUL between them.
    const SINGLE_INSTANCE_DATA_NUL: usize = 1543;
    const FORWARD_TIMEOUT_MS: u32 = 10_000;
    /// Longest a normal start waits for the copy the task starts; then it opens normally.
    const TASK_START: Duration = Duration::from_secs(10);
    /// Setup's own key (installer.nsi `MANUPRODUCTKEY`), in the 64-bit view.
    const REGISTRY_KEY: &str = r"Software\koompi\KOOMPI Remote";
    /// One value in it per Windows account, followed by the account's SID.
    const CHOICE: &str = "AdminApps-";
    /// Setup's entry in Windows' list of apps (installer.nsi `UNINSTKEY`).
    const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\KOOMPI Remote";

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
    /// `always`: the new copy also sets that up ([`set_always`]).
    pub fn start_as_admin(owner: isize, always: bool) -> Result<bool, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let verb = wide("runas");
        let file = wide(&exe);
        let always = if always { format!(" {ALWAYS_ARG}") } else { String::new() };
        let params = wide(format!("{AFTER_ARG}{}{always}", std::process::id()));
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

    fn has_arg(arg: &str) -> bool {
        std::env::args().skip(1).any(|a| a == arg)
    }

    /// The user's SID as text; the task and the choice are per Windows account.
    fn user_sid() -> io::Result<String> {
        // SAFETY: a pseudo handle, always valid.
        sid_of(unsafe { GetCurrentProcess() })
    }

    /// Whose desktop this is. Not this process's user when someone else's
    /// administrator password was typed for setup.
    fn desktop_user_sid() -> io::Result<String> {
        // SAFETY: plain calls; the handle is checked and closed.
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(GetShellWindow(), &mut pid);
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return Err(io::Error::last_os_error());
            }
            let process = Handle(process);
            sid_of(process.0)
        }
    }

    fn sid_of(process: HANDLE) -> io::Result<String> {
        // SAFETY: `process` is open;: the buffer is aligned for TOKEN_USER and its size in bytes is
        // passed; the SID points into it; the string is copied, then freed.
        unsafe {
            let mut token: HANDLE = null_mut();
            if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
                return Err(io::Error::last_os_error());
            }
            let token = Handle(token);
            let mut buffer = [0u64; 32];
            let mut len = 0;
            let size = size_of_val(&buffer) as u32;
            if GetTokenInformation(token.0, TokenUser, buffer.as_mut_ptr().cast(), size, &mut len) == 0 {
                return Err(io::Error::last_os_error());
            }
            let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
            let mut text = null_mut();
            if ConvertSidToStringSidW(user.User.Sid, &mut text) == 0 {
                return Err(io::Error::last_os_error());
            }
            let sid = from_wide(text);
            LocalFree(text.cast());
            Ok(sid)
        }
    }

    /// # Safety
    /// `text` is a valid NUL-terminated string.
    unsafe fn from_wide(text: *const u16) -> String {
        let mut len = 0;
        // SAFETY: up to the NUL, per the contract.
        unsafe {
            while *text.add(len) != 0 {
                len += 1;
            }
            String::from_utf16_lossy(std::slice::from_raw_parts(text, len))
        }
    }

    /// A folder from Windows itself: the environment variables are the user's to change.
    fn known_folder(id: &GUID) -> Option<PathBuf> {
        // SAFETY: the returned string is copied, then freed (also after an error).
        unsafe {
            let mut path = null_mut();
            let found = SHGetKnownFolderPath(id, 0, null_mut(), &mut path) >= 0;
            let folder = (found && !path.is_null()).then(|| PathBuf::from(from_wide(path)));
            CoTaskMemFree(path.cast());
            folder
        }
    }

    /// Whether this program is where a normal program cannot replace it. Anything
    /// else must never be started as administrator without a prompt.
    fn can_always() -> bool {
        let (Ok(exe), Some(folder)) = (std::env::current_exe(), known_folder(&FOLDERID_ProgramFiles)) else { return false };
        let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
        lower(&exe).starts_with(lower(&folder))
    }

    /// The user's answer: `None` until they were asked.
    fn choice(sid: &str) -> Option<bool> {
        let (key, name) = (wide(REGISTRY_KEY), wide(format!("{CHOICE}{sid}")));
        let mut value = 0u32;
        let mut size = size_of::<u32>() as u32;
        // SAFETY: NUL-terminated strings; `value` has room for the DWORD asked for.
        let result = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key.as_ptr(),
                name.as_ptr(),
                RRF_RT_REG_DWORD | RRF_SUBKEY_WOW6464KEY,
                null_mut(),
                (&raw mut value).cast(),
                &mut size,
            )
        };
        (result == ERROR_SUCCESS).then_some(value != 0)
    }

    /// Setup's key, closed on drop.
    struct Key(HKEY);

    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: an open key this struct owns.
            unsafe { RegCloseKey(self.0) };
        }
    }

    fn checked(result: u32) -> io::Result<()> {
        if result == ERROR_SUCCESS { Ok(()) } else { Err(io::Error::from_raw_os_error(result as i32)) }
    }

    fn open_key() -> io::Result<Key> {
        let key = wide(REGISTRY_KEY);
        let mut handle = null_mut();
        let access = KEY_QUERY_VALUE | KEY_SET_VALUE | KEY_WOW64_64KEY;
        // SAFETY: a NUL-terminated string; `handle` receives the key.
        checked(unsafe {
            RegCreateKeyExW(
                HKEY_LOCAL_MACHINE,
                key.as_ptr(),
                0,
                null(),
                REG_OPTION_NON_VOLATILE,
                access,
                null(),
                &mut handle,
                null_mut(),
            )
        })?;
        Ok(Key(handle))
    }

    fn save_choice(sid: &str, on: bool) -> io::Result<()> {
        let (key, name, value) = (open_key()?, wide(format!("{CHOICE}{sid}")), u32::from(on));
        // SAFETY: a NUL-terminated string; `value` is 4 bytes.
        checked(unsafe { RegSetValueExW(key.0, name.as_ptr(), 0, REG_DWORD, (&raw const value).cast(), 4) })
    }

    /// Uninstall: every account's task and choice.
    fn remove_all() -> io::Result<()> {
        let key = open_key()?;
        let mut names = Vec::new();
        loop {
            let mut name = [0u16; 256];
            let mut len = name.len() as u32;
            // SAFETY: the buffer's length is passed; the value itself is not read.
            let result = unsafe {
                RegEnumValueW(
                    key.0,
                    names.len() as u32,
                    name.as_mut_ptr(),
                    &mut len,
                    null(),
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            if result != ERROR_SUCCESS {
                break;
            }
            names.push(String::from_utf16_lossy(&name[..len as usize]));
        }
        for name in names {
            let Some(sid) = name.strip_prefix(CHOICE) else { continue };
            // There is none after "Not now".
            let _ = delete_task(sid);
            let name = wide(&name);
            // SAFETY: a NUL-terminated string.
            checked(unsafe { RegDeleteValueW(key.0, name.as_ptr()) })?;
        }
        Ok(())
    }

    fn delete_task(sid: &str) -> io::Result<()> {
        schtasks(&["/delete".as_ref(), "/f".as_ref(), "/tn".as_ref(), task_name(sid).as_ref()])
    }

    /// Windows' own schtasks.exe, never one found through the PATH.
    fn schtasks(args: &[&OsStr]) -> io::Result<()> {
        let mut buffer = [0u16; 260];
        // SAFETY: the buffer's length is passed.
        let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
        if len == 0 || len >= buffer.len() {
            return Err(io::Error::last_os_error());
        }
        let program = PathBuf::from(std::ffi::OsString::from_wide(&buffer[..len])).join("schtasks.exe");
        let output = Command::new(program).args(args).creation_flags(CREATE_NO_WINDOW).output()?;
        if output.status.success() {
            return Ok(());
        }
        let text = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        Err(io::Error::other(format!("schtasks {:?}: {} {text}", args.first(), output.status)))
    }

    fn task_name(sid: &str) -> String {
        format!("KOOMPI Remote {sid}")
    }

    /// As administrator only: from now on open as administrator without a prompt, or stop.
    pub fn set_always(on: bool) -> Result<(), String> {
        let text = |e: io::Error| e.to_string();
        if !is_admin() {
            return Err("not running as administrator".into());
        }
        let sid = user_sid().map_err(text)?;
        if !on {
            // The choice first: without it nothing runs the task.
            save_choice(&sid, false).map_err(text)?;
            if let Err(e) = delete_task(&sid) {
                log::info!("no administrator task removed: {e}");
            }
            return Ok(());
        }
        if !can_always() {
            return Err("the app is not installed in Program Files".into());
        }
        let exe = std::env::current_exe().map_err(text)?;
        // Next to the program: in the user's temp folder a normal program could swap it.
        let file = exe.with_file_name("admin-task.xml");
        let xml = task_xml(&exe.to_string_lossy(), &sid);
        let bytes: Vec<u8> = std::iter::once(0xFEFF).chain(xml.encode_utf16()).flat_map(u16::to_le_bytes).collect();
        std::fs::write(&file, bytes).map_err(text)?;
        let created = schtasks(&[
            "/create".as_ref(),
            "/f".as_ref(),
            "/tn".as_ref(),
            task_name(&sid).as_ref(),
            "/xml".as_ref(),
            file.as_os_str(),
        ]);
        let _ = std::fs::remove_file(&file);
        created.map_err(text)?;
        save_choice(&sid, true).map_err(text)
    }

    pub fn status() -> AdminStatus {
        let mode = mode();
        // Without UAC (no split token) every program of an administrator already runs as one.
        let split = token_info::<TOKEN_ELEVATION_TYPE>(TokenElevationType)
            .is_ok_and(|kind| kind == TokenElevationTypeFull || kind == TokenElevationTypeLimited);
        let can_always = can_always() && split && matches!(mode, AdminMode::On | AdminMode::Available);
        let choice = user_sid().ok().and_then(|sid| choice(&sid));
        AdminStatus {
            mode,
            always: can_always && choice == Some(true),
            can_always,
            ask: can_always && mode == AdminMode::Available && choice.is_none(),
        }
    }

    /// What setup and uninstall (windows/hooks.nsh) ask: the exit code, or `None`
    /// for a normal start. `check`: may setup ask the question? 0 yes, 2 yes and
    /// it is on now, 3 yes and it is off now, 1 no.
    pub fn setup_command() -> Option<i32> {
        if has_arg(REMOVE_OLD_ARG) {
            remove_old_copy();
            return Some(0);
        }
        let args: Vec<String> = std::env::args().skip(1).collect();
        let failed = |result: Result<(), String>| i32::from(result.is_err());
        Some(match args.iter().find_map(|a| a.strip_prefix(ADMIN_APPS_ARG))? {
            "on" => failed(set_always(true)),
            "off" => failed(set_always(false)),
            "remove" => failed(remove_all().map_err(|e| e.to_string())),
            "check" => match (user_sid(), desktop_user_sid()) {
                (Ok(sid), Ok(desktop)) if sid == desktop && is_admin() && status().can_always => match choice(&sid) {
                    None => 0,
                    Some(true) => 2,
                    Some(false) => 3,
                },
                _ => 1,
            },
            _ => 1,
        })
    }

    /// Up to 0.1.7 setup installed for one user, in their own folder. Remove that
    /// copy, its shortcuts and its entry in Windows' list of apps; the app's data
    /// and ID are elsewhere and stay. As that user: only their files and registry.
    pub fn remove_old_copy() {
        if is_admin() || !can_always() {
            return;
        }
        let Some(folder) = old_copy_folder() else { return };
        let exe = folder.join("koompi-remote.exe");
        if !exe.is_file() {
            return;
        }
        // Still running: the next start tries again.
        if std::fs::remove_file(&exe).is_err() {
            return;
        }
        for name in ["WebView2Loader.dll", "uninstall.exe"] {
            let _ = std::fs::remove_file(folder.join(name));
        }
        // Only when nothing else is in it.
        let _ = std::fs::remove_dir(&folder);
        for id in [&FOLDERID_Desktop, &FOLDERID_Programs] {
            if let Some(folder) = known_folder(id) {
                let _ = std::fs::remove_file(folder.join("KOOMPI Remote.lnk"));
            }
        }
        for key in [UNINSTALL_KEY, REGISTRY_KEY] {
            let key = wide(key);
            // SAFETY: a NUL-terminated string.
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr()) };
        }
    }

    fn old_copy_folder() -> Option<PathBuf> {
        let key = wide(REGISTRY_KEY);
        let mut buffer = [0u16; 1024];
        let mut size = size_of_val(&buffer) as u32;
        // SAFETY: NUL-terminated strings (null: the default value); the size in bytes is passed,
        // and Windows ends the text it returns with a NUL.
        let found = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                null(),
                RRF_RT_REG_SZ,
                null_mut(),
                buffer.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if found == ERROR_SUCCESS {
            // SAFETY: as above.
            return Some(PathBuf::from(unsafe { from_wide(buffer.as_ptr()) }));
        }
        known_folder(&FOLDERID_LocalAppData).map(|folder| folder.join("KOOMPI Remote"))
    }

    /// Administrator copy, before anything else runs. The user's environment can be
    /// changed by any normal program and WebView2 would load a browser from it.
    /// Call while the process has one thread.
    pub fn prepare_admin_copy() -> Result<(), String> {
        let names = std::env::vars_os().map(|(name, _)| name);
        for name in names.filter(|n| n.to_string_lossy().to_uppercase().starts_with("WEBVIEW2_")) {
            // SAFETY: no other thread is running yet.
            unsafe { std::env::remove_var(name) };
        }
        if has_arg(ALWAYS_ARG) { set_always(true) } else { Ok(()) }
    }

    /// A normal start of an app that always opens as administrator: let the task
    /// start it, and pass it our arguments. `false`: open normally instead (not
    /// chosen, a normal copy already runs, or the task did not start one).
    pub fn start_through_task(app_id: &str) -> bool {
        if mode() != AdminMode::Available || !status().always || other_copy(app_id) != Other::None {
            return false;
        }
        // Held while waiting: a double-click starts two of us, and one task is enough. It also
        // ends a loop should the task ever start a normal copy.
        let name = wide(format!("{app_id}-task"));
        // SAFETY: a NUL-terminated name; the handle is closed.
        let (starting, first) = unsafe {
            let mutex = CreateMutexW(null(), 0, name.as_ptr());
            let first = GetLastError() != ERROR_ALREADY_EXISTS;
            ((!mutex.is_null()).then(|| Handle(mutex)), first)
        };
        if starting.is_none() {
            return false;
        }
        if first {
            let Ok(sid) = user_sid() else { return false };
            if schtasks(&["/run".as_ref(), "/tn".as_ref(), task_name(&sid).as_ref()]).is_err() {
                return false;
            }
        }
        let until = Instant::now() + TASK_START;
        while Instant::now() < until {
            if hand_over_to_admin_copy(app_id) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }

    #[derive(PartialEq, Eq)]
    enum Other {
        None,
        Normal,
        Admin,
    }

    /// Who holds the single-instance mutex. A normal program is denied an administrator's.
    fn other_copy(app_id: &str) -> Other {
        let mutex_name = wide(format!("{app_id}-sim"));
        // SAFETY: NUL-terminated name; the handle, if any, is closed.
        unsafe {
            let mutex = OpenMutexW(MUTEX_ALL_ACCESS, 0, mutex_name.as_ptr());
            if !mutex.is_null() {
                drop(Handle(mutex));
                Other::Normal
            } else if GetLastError() == ERROR_ACCESS_DENIED {
                Other::Admin
            } else {
                Other::None
            }
        }
    }

    /// A normal start while an administrator copy runs: pass it our arguments
    /// (it comes to the front, like any second start). `true`: this process must end.
    pub fn hand_over_to_admin_copy(app_id: &str) -> bool {
        if other_copy(app_id) != Other::Admin {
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
        assert_eq!(crate::launch_target([ADMIN_APPS_ARG, ALWAYS_ARG, REMOVE_OLD_ARG].iter()), None);
        // Nine digits: must not make the new copy connect to that device.
        let args = [format!("{AFTER_ARG}123456789")];
        assert_eq!(crate::launch_target(args.iter()), None);
    }

    #[test]
    fn the_task_runs_the_installed_app_with_full_rights() {
        let xml = task_xml(r"C:\Program Files\A & B\koompi-remote.exe", "S-1-5-21-1");
        assert!(xml.contains(r#"<Command>"C:\Program Files\A &amp; B\koompi-remote.exe"</Command>"#), "{xml}");
        assert!(xml.contains("<UserId>S-1-5-21-1</UserId>"));
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"), "never stopped after 3 days");
    }

    #[test]
    fn the_status_matches_the_bridge_contract() {
        let status = AdminStatus { mode: AdminMode::Available, always: false, can_always: true, ask: true };
        let expected = serde_json::json!({"mode": "available", "always": false, "canAlways": true, "ask": true});
        assert_eq!(serde_json::to_value(status).unwrap(), expected);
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
