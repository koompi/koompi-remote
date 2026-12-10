//! Human-readable OS name for `PeerInfo::os`, shared by the app and kr-cli.

use std::sync::OnceLock;

/// This machine's OS as shown to peers: `"macOS 15.2"`, `"Windows 11"`,
/// `"Linux (Ubuntu 24.04 LTS)"`, ... Detected once and cached; never fails
/// (falls back to `"macOS"`, `"Windows"`, `"Linux"` or the Rust OS name).
pub fn os_description() -> String {
    static CACHE: OnceLock<String> = OnceLock::new();
    CACHE.get_or_init(detect).clone()
}

fn detect() -> String {
    if cfg!(target_os = "macos") {
        let plist = std::fs::read_to_string("/System/Library/CoreServices/SystemVersion.plist").ok();
        macos(plist.as_deref())
    } else if cfg!(target_os = "windows") {
        windows(windows_ver_output().as_deref())
    } else if cfg!(target_os = "linux") {
        let release = std::fs::read_to_string("/etc/os-release")
            .or_else(|_| std::fs::read_to_string("/usr/lib/os-release"))
            .ok();
        linux(release.as_deref())
    } else {
        std::env::consts::OS.to_string()
    }
}

/// Output of `cmd /C ver`, e.g. "Microsoft Windows [Version 10.0.22631.4602]".
fn windows_ver_output() -> Option<String> {
    #[allow(unused_mut)]
    let mut cmd = std::process::Command::new("cmd");
    cmd.args(["/C", "ver"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000; // no console flash in GUI apps
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let out = cmd.output().ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `ProductVersion` from SystemVersion.plist.
fn macos(plist: Option<&str>) -> String {
    let version = plist.and_then(|p| {
        let after_key = &p[p.find("<key>ProductVersion</key>")? + "<key>ProductVersion</key>".len()..];
        let start = after_key.find("<string>")? + "<string>".len();
        let len = after_key[start..].find("</string>")?;
        let v = after_key[start..start + len].trim();
        (!v.is_empty()).then(|| v.to_string())
    });
    match version {
        Some(v) => format!("macOS {v}"),
        None => "macOS".into(),
    }
}

/// From the `ver` output's "major.minor.build" (Windows 11 still reports 10.0, build ≥ 22000).
fn windows(ver: Option<&str>) -> String {
    let numbers = ver.and_then(|v| {
        v.split(|c: char| !(c.is_ascii_digit() || c == '.')).find_map(|tok| {
            let mut parts = tok.split('.').map(|p| p.parse::<u32>());
            match (parts.next(), parts.next(), parts.next()) {
                (Some(Ok(major)), Some(Ok(minor)), Some(Ok(build))) => Some((major, minor, build)),
                _ => None,
            }
        })
    });
    match numbers {
        Some((10, 0, build)) if build >= 22_000 => "Windows 11".into(),
        Some((10, 0, _)) => "Windows 10".into(),
        Some((6, 3, _)) => "Windows 8.1".into(),
        Some((6, 2, _)) => "Windows 8".into(),
        Some((6, 1, _)) => "Windows 7".into(),
        Some((major, minor, build)) => format!("Windows {major}.{minor}.{build}"),
        None => "Windows".into(),
    }
}

/// `PRETTY_NAME` (else `NAME`) from os-release.
fn linux(os_release: Option<&str>) -> String {
    let field = |key: &str| {
        os_release?.lines().find_map(|line| {
            let value = line.trim().strip_prefix(key)?.strip_prefix('=')?;
            let value = value.trim().trim_matches(|c| c == '"' || c == '\'').trim();
            (!value.is_empty()).then(|| value.to_string())
        })
    };
    match field("PRETTY_NAME").or_else(|| field("NAME")) {
        Some(name) => format!("Linux ({name})"),
        None => "Linux".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_macos_plist() {
        let plist = r#"<?xml version="1.0"?><plist><dict>
            <key>ProductBuildVersion</key><string>24C101</string>
            <key>ProductName</key><string>macOS</string>
            <key>ProductVersion</key>
            <string>15.2</string>
        </dict></plist>"#;
        assert_eq!(macos(Some(plist)), "macOS 15.2");
        assert_eq!(macos(Some("<plist></plist>")), "macOS");
        assert_eq!(macos(None), "macOS");
    }

    #[test]
    fn parses_windows_ver() {
        assert_eq!(windows(Some("\r\nMicrosoft Windows [Version 10.0.22631.4602]\r\n")), "Windows 11");
        assert_eq!(windows(Some("Microsoft Windows [Version 10.0.19045.5247]")), "Windows 10");
        assert_eq!(windows(Some("Microsoft Windows [版本 10.0.26100.2605]")), "Windows 11");
        assert_eq!(windows(Some("Microsoft Windows [Version 6.1.7601]")), "Windows 7");
        assert_eq!(windows(Some("garbage")), "Windows");
        assert_eq!(windows(None), "Windows");
    }

    #[test]
    fn parses_os_release() {
        let ubuntu = "NAME=\"Ubuntu\"\nVERSION_ID=\"24.04\"\nPRETTY_NAME=\"Ubuntu 24.04.1 LTS\"\n";
        assert_eq!(linux(Some(ubuntu)), "Linux (Ubuntu 24.04.1 LTS)");
        assert_eq!(linux(Some("NAME=KOOMPI OS\nID=koompi\n")), "Linux (KOOMPI OS)");
        assert_eq!(linux(Some("PRETTY_NAME_X=no\nID=x\n")), "Linux");
        assert_eq!(linux(None), "Linux");
    }

    #[test]
    fn detects_this_machine() {
        let d = os_description();
        assert!(!d.is_empty());
        #[cfg(target_os = "macos")]
        assert!(
            d.strip_prefix("macOS ").is_some_and(|v| v.starts_with(|c: char| c.is_ascii_digit())),
            "{d}"
        );
    }
}
