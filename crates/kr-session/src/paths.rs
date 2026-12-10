//! Per-user data directory shared by the desktop app and kr-cli.

use std::path::PathBuf;

/// Same as the Tauri bundle identifier, so the app and the CLI share it.
const APP_DIR: &str = "org.koompi.remote";

pub(crate) fn data_dir(profile: Option<&str>) -> PathBuf {
    let base = dirs::data_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join(".local").join("share")))
        .unwrap_or_else(|| PathBuf::from("."));
    let mut dir = base.join(APP_DIR);
    if let Some(p) = profile.map(sanitize).filter(|p| !p.is_empty()) {
        dir = dir.join("profiles").join(p);
    }
    dir
}

/// Keep profile names to one safe path component.
fn sanitize(profile: &str) -> String {
    profile
        .trim()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout() {
        let root = data_dir(None);
        assert!(root.ends_with(APP_DIR));
        assert_eq!(data_dir(Some("")), root);
        assert_eq!(data_dir(Some("  ")), root);
        assert_eq!(data_dir(Some("qa-host")), root.join("profiles").join("qa-host"));
        // No path traversal.
        assert_eq!(data_dir(Some("../x")), root.join("profiles").join("___x"));
        #[cfg(target_os = "macos")]
        assert!(root.to_string_lossy().contains("Library/Application Support"));
    }
}
