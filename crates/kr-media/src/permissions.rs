//! OS privacy permissions needed to be controlled: macOS TCC, and on Linux with
//! Wayland the desktop's one question about sharing the screen (`portal.rs`).

use serde::{Deserialize, Serialize};

use crate::MediaError;

/// State of one OS permission. Serialises as the bridge's `PermissionState`
/// (`"granted" | "denied" | "not_determined" | "not_applicable"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionState {
    /// Granted.
    Granted,
    /// Not granted. macOS's preflight APIs cannot distinguish "denied" from
    /// "never asked", so this is also returned before the first prompt.
    Denied,
    /// Never asked (not reported by macOS today, see `Denied`).
    NotDetermined,
    /// The OS has no such permission (Windows, Linux with X11).
    NotApplicable,
}

/// Serialises as the bridge's `OsPermissions` (`{ screenRecording, accessibility }`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OsPermissions {
    /// Needed to capture the screen. On Wayland the desktop asks one question for
    /// this and for control; `accessibility` says whether control was allowed.
    pub screen_recording: PermissionState,
    /// Needed to inject mouse/keyboard input.
    pub accessibility: PermissionState,
}

/// Which permission pane to open. Serialises as the bridge's
/// `keyof OsPermissions` (`"screenRecording" | "accessibility"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PermissionKind {
    /// Screen & System Audio Recording.
    ScreenRecording,
    /// Accessibility (input control).
    Accessibility,
}

/// Current permission state (never prompts).
pub fn os_permissions() -> OsPermissions {
    imp::os_permissions()
}

/// Ask the OS for Screen Recording access. On macOS this shows the system
/// prompt the first time (later calls only return the state; the user must use
/// System Settings, see [`open_permission_settings`]). Returns whether access
/// is granted now. On Wayland the desktop asks which screen to share, and this
/// waits for the answer: call it off the main thread. Always `true` elsewhere.
pub fn request_screen_recording() -> bool {
    imp::request_screen_recording()
}

/// Ask the OS for Accessibility (input injection) access, showing the system
/// prompt on macOS if it is missing. Returns whether access is granted now.
pub fn request_accessibility() -> bool {
    imp::request_accessibility()
}

/// The System Settings deep link for `kind` (macOS only).
pub fn permission_settings_url(kind: PermissionKind) -> Option<&'static str> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    Some(match kind {
        PermissionKind::ScreenRecording => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
        }
        PermissionKind::Accessibility => {
            "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
        }
    })
}

/// Open the System Settings pane where the user can grant `kind`.
/// Returns [`MediaError::Unsupported`] where the OS has no such pane.
pub fn open_permission_settings(kind: PermissionKind) -> Result<(), MediaError> {
    let Some(url) = permission_settings_url(kind) else {
        return Err(MediaError::Unsupported("no permission settings pane on this OS"));
    };
    // Detached: `open` returns immediately after handing the URL to LaunchServices.
    std::process::Command::new("/usr/bin/open").arg(url).spawn()?;
    Ok(())
}

#[cfg(target_os = "macos")]
mod imp {
    use std::ffi::c_void;

    use super::{OsPermissions, PermissionState};

    #[repr(C)]
    struct CFDictionaryKeyCallBacks {
        version: isize,
        retain: *const c_void,
        release: *const c_void,
        copy_description: *const c_void,
        equal: *const c_void,
        hash: *const c_void,
    }

    #[repr(C)]
    struct CFDictionaryValueCallBacks {
        version: isize,
        retain: *const c_void,
        release: *const c_void,
        copy_description: *const c_void,
        equal: *const c_void,
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGPreflightScreenCaptureAccess() -> bool;
        fn CGRequestScreenCaptureAccess() -> bool;
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> bool;
        fn AXIsProcessTrustedWithOptions(options: *const c_void) -> bool;
        static kAXTrustedCheckOptionPrompt: *const c_void;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFBooleanTrue: *const c_void;
        static kCFTypeDictionaryKeyCallBacks: CFDictionaryKeyCallBacks;
        static kCFTypeDictionaryValueCallBacks: CFDictionaryValueCallBacks;
        fn CFDictionaryCreate(
            allocator: *const c_void,
            keys: *const *const c_void,
            values: *const *const c_void,
            num_values: isize,
            key_callbacks: *const CFDictionaryKeyCallBacks,
            value_callbacks: *const CFDictionaryValueCallBacks,
        ) -> *const c_void;
        fn CFRelease(cf: *const c_void);
    }

    fn state(granted: bool) -> PermissionState {
        if granted { PermissionState::Granted } else { PermissionState::Denied }
    }

    pub(super) fn os_permissions() -> OsPermissions {
        // SAFETY: argument-less TCC queries; they never prompt.
        let (screen, ax) = unsafe { (CGPreflightScreenCaptureAccess(), AXIsProcessTrusted()) };
        OsPermissions { screen_recording: state(screen), accessibility: state(ax) }
    }

    pub(super) fn screen_recording_granted() -> bool {
        // SAFETY: see above.
        unsafe { CGPreflightScreenCaptureAccess() }
    }

    pub(super) fn request_screen_recording() -> bool {
        // SAFETY: argument-less; shows the TCC prompt at most once per app.
        unsafe { CGRequestScreenCaptureAccess() }
    }

    pub(super) fn request_accessibility() -> bool {
        // SAFETY: builds a one-entry CFDictionary {kAXTrustedCheckOptionPrompt: true}
        // from framework constants and releases it after the call.
        unsafe {
            let keys = [kAXTrustedCheckOptionPrompt];
            let values = [kCFBooleanTrue];
            let dict = CFDictionaryCreate(
                std::ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                1,
                &raw const kCFTypeDictionaryKeyCallBacks,
                &raw const kCFTypeDictionaryValueCallBacks,
            );
            if dict.is_null() {
                return AXIsProcessTrusted();
            }
            let trusted = AXIsProcessTrustedWithOptions(dict);
            CFRelease(dict);
            trusted
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::{OsPermissions, PermissionState};

    pub(super) fn os_permissions() -> OsPermissions {
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        if crate::portal::supported() && crate::portal::remembers() {
            let state = |allowed| if allowed { PermissionState::Granted } else { PermissionState::Denied };
            return match crate::portal::remembered() {
                Some(r) => OsPermissions { screen_recording: PermissionState::Granted, accessibility: state(r.control) },
                None => OsPermissions {
                    screen_recording: PermissionState::NotDetermined,
                    accessibility: PermissionState::NotDetermined,
                },
            };
        }
        OsPermissions {
            screen_recording: PermissionState::NotApplicable,
            accessibility: PermissionState::NotApplicable,
        }
    }

    pub(super) fn screen_recording_granted() -> bool {
        true
    }

    pub(super) fn request_screen_recording() -> bool {
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        if crate::portal::supported() {
            return crate::portal::request();
        }
        true
    }

    pub(super) fn request_accessibility() -> bool {
        true
    }
}

/// Whether the process may capture the screen right now (always true off macOS).
pub(crate) fn screen_recording_granted() -> bool {
    imp::screen_recording_granted()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serde_matches_bridge_contract() {
        let p = OsPermissions { screen_recording: PermissionState::Granted, accessibility: PermissionState::NotDetermined };
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(json, r#"{"screenRecording":"granted","accessibility":"not_determined"}"#);
        assert_eq!(serde_json::to_string(&PermissionState::NotApplicable).unwrap(), r#""not_applicable""#);
        assert_eq!(serde_json::to_string(&PermissionKind::ScreenRecording).unwrap(), r#""screenRecording""#);
        let k: PermissionKind = serde_json::from_str(r#""accessibility""#).unwrap();
        assert_eq!(k, PermissionKind::Accessibility);
    }

    #[test]
    fn settings_urls() {
        let s = permission_settings_url(PermissionKind::ScreenRecording);
        let a = permission_settings_url(PermissionKind::Accessibility);
        if cfg!(target_os = "macos") {
            assert!(s.unwrap().ends_with("Privacy_ScreenCapture"));
            assert!(a.unwrap().ends_with("Privacy_Accessibility"));
        } else {
            assert!(s.is_none() && a.is_none());
        }
    }

    #[test]
    fn querying_permissions_does_not_panic() {
        let p = os_permissions();
        if cfg!(windows) {
            assert_eq!(p.screen_recording, PermissionState::NotApplicable);
        }
    }
}
