//! Linux: the AppImage puts itself in the app menu.
//!
//! An AppImage is one file with no setup, so nothing else would: no menu entry, no icon in
//! the task bar. The desktop's permission to share the screen (`kr_media::portal`) also needs
//! it. The portal keeps that permission per app, and knows an app by its menu entry; without
//! one the user could be asked again each time, by a program with no name.
//!
//! Written at each start when something changed, so the entry follows the file when the user
//! moves it. `TryExec` hides the entry once the file is deleted. The .deb and .rpm bring
//! their own entry and don't use this.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::io;
use std::path::{Path, PathBuf};

const ICON: &[u8] = include_bytes!("../icons/128x128@2x.png");

/// Add or refresh the menu entry `<id>.desktop`, if this is an AppImage.
pub fn add_to_menu(id: &str) {
    let var = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let (Some(file), Ok(exe)) = (var("APPIMAGE"), std::env::current_exe()) else { return };
    if !crate::updater::in_appimage(&exe, Some(&file), var("APPDIR").as_deref()) {
        return;
    }
    let Some(data) = var("XDG_DATA_HOME").or_else(|| var("HOME").map(|home| home.join(".local/share"))) else { return };
    match write_entry(&data, id, &file) {
        Ok(true) => log::info!("app menu: entry written for {}", file.display()),
        Ok(false) => {}
        Err(e) => log::warn!("app menu: cannot write the entry: {e}"),
    }
}

/// Returns whether anything changed.
fn write_entry(data: &Path, id: &str, file: &Path) -> io::Result<bool> {
    let Some(entry) = desktop_entry(id, file) else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "the file's path can't be written in a menu entry"));
    };
    let icon = write_if_changed(&data.join(format!("icons/hicolor/256x256/apps/{id}.png")), ICON)?;
    let entry = write_if_changed(&data.join(format!("applications/{id}.desktop")), entry.as_bytes())?;
    Ok(icon || entry)
}

fn write_if_changed(path: &Path, bytes: &[u8]) -> io::Result<bool> {
    if std::fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(false);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // The desktop watches these folders: never let it read half a file.
    let tmp = path.with_extension("koompi-tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)?;
    Ok(true)
}

/// `None` for a path the format can't hold (not UTF-8, or with control characters).
fn desktop_entry(id: &str, file: &Path) -> Option<String> {
    let path = file.to_str().filter(|p| !p.chars().any(char::is_control))?;
    // Desktop Entry Specification: backslashes are escaped in every value; Exec also quotes
    // the program (escaping " ` $ \ inside) and doubles % (else a field code).
    let value = |s: &str| s.replace('\\', r"\\");
    let mut quoted = String::with_capacity(path.len());
    for c in path.chars() {
        match c {
            '"' | '`' | '$' | '\\' => quoted.extend(['\\', c]),
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    Some(format!(
        "[Desktop Entry]\nType=Application\nName=KOOMPI Remote\nComment=See and control another computer\n\
         Exec=\"{exec}\"\nTryExec={try_exec}\nIcon={id}\nTerminal=false\nCategories=Network;RemoteAccess;\n\
         StartupWMClass=koompi-remote\n",
        exec = value(&quoted),
        try_exec = value(path),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(entry: &str, key: &str) -> String {
        let start = format!("{key}=");
        entry.lines().find_map(|l| l.strip_prefix(&start)).unwrap().to_string()
    }

    #[test]
    fn the_program_is_quoted_as_the_format_asks() {
        let e = desktop_entry("org.koompi.remote", Path::new("/home/dara/My Apps/KOOMPI 100%.AppImage")).unwrap();
        assert_eq!(line(&e, "Exec"), r#""/home/dara/My Apps/KOOMPI 100%%.AppImage""#);
        assert_eq!(line(&e, "TryExec"), "/home/dara/My Apps/KOOMPI 100%.AppImage");
        assert_eq!(line(&e, "Icon"), "org.koompi.remote");

        let e = desktop_entry("x", Path::new(r#"/a/$b"c\d"#)).unwrap();
        assert_eq!(line(&e, "Exec"), r#""/a/\\$b\\"c\\\\d""#);
        assert_eq!(line(&e, "TryExec"), r#"/a/$b"c\\d"#);
    }

    #[test]
    fn a_path_cannot_add_lines_to_the_entry() {
        assert_eq!(desktop_entry("x", Path::new("/a\nExec=rm")), None);
    }

    #[test]
    fn the_entry_follows_the_file_and_is_left_alone_otherwise() {
        let data = std::env::temp_dir().join(format!("kr-menu-test-{}", std::process::id()));
        let id = "org.koompi.remote";
        assert!(write_entry(&data, id, Path::new("/a/K.AppImage")).unwrap());
        assert!(!write_entry(&data, id, Path::new("/a/K.AppImage")).unwrap());
        assert!(write_entry(&data, id, Path::new("/b/K.AppImage")).unwrap());
        let entry = std::fs::read_to_string(data.join("applications/org.koompi.remote.desktop")).unwrap();
        assert_eq!(line(&entry, "TryExec"), "/b/K.AppImage");
        assert!(data.join("icons/hicolor/256x256/apps/org.koompi.remote.png").is_file());
        std::fs::remove_dir_all(data).unwrap();
    }
}
