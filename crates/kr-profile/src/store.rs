//! Small JSON documents in the profile's data dir (`settings.json`,
//! `contacts.json`, `recent.json`).
//!
//! * Reads tolerate damage: an unparsable file is renamed to
//!   `<name>.corrupt-<unix ms>` and the store starts over from its default.
//! * Writes are atomic: serialise to a temp file in the same directory, fsync,
//!   then rename over the target. Files are created with mode 0600 on Unix
//!   (settings.json holds the unattended-password hash).
//! * Every change is persisted before it becomes visible in memory, so a
//!   failed write leaves both the file and the in-memory value unchanged.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Lock a mutex, ignoring poisoning (the data is plain values, never left half-updated).
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub struct JsonStore<T> {
    path: PathBuf,
    value: Mutex<T>,
}

impl<T> JsonStore<T>
where
    T: Serialize + DeserializeOwned + Clone,
{
    /// Load `path`, falling back to `default()` when it is missing or damaged.
    pub fn open(path: PathBuf, default: impl FnOnce() -> T) -> Self {
        let value = match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<T>(&bytes) {
                Ok(value) => value,
                Err(err) => {
                    let value = default();
                    let backup = backup_path(&path);
                    tracing::warn!(
                        "{} is damaged ({err}); moved it to {} and reset it",
                        path.display(),
                        backup.display()
                    );
                    if let Err(e) = fs::rename(&path, &backup) {
                        tracing::error!("could not back up {}: {e}", path.display());
                    }
                    if let Err(e) = write_json(&path, &value) {
                        tracing::error!("could not reset {}: {e}", path.display());
                    }
                    value
                }
            },
            Err(err) if err.kind() == io::ErrorKind::NotFound => default(),
            Err(err) => {
                tracing::error!("could not read {}: {err}; using defaults", path.display());
                default()
            }
        };
        Self { path, value: Mutex::new(value) }
    }

    /// A copy of the current value.
    pub fn get(&self) -> T {
        lock(&self.value).clone()
    }

    pub fn read<R>(&self, f: impl FnOnce(&T) -> R) -> R {
        f(&lock(&self.value))
    }

    /// Change the value and persist it. If `f` fails or the write fails,
    /// nothing changes. Errors are user-facing strings.
    pub fn update<R>(&self, f: impl FnOnce(&mut T) -> Result<R, String>) -> Result<R, String> {
        let mut guard = lock(&self.value);
        let mut next = guard.clone();
        let out = f(&mut next)?;
        write_json(&self.path, &next).map_err(|e| self.write_error(e))?;
        *guard = next;
        Ok(out)
    }

    /// Like [`update`](Self::update), but only persists when `f` reports a change.
    pub fn modify(&self, f: impl FnOnce(&mut T) -> bool) -> Result<bool, String> {
        let mut guard = lock(&self.value);
        let mut next = guard.clone();
        if !f(&mut next) {
            return Ok(false);
        }
        write_json(&self.path, &next).map_err(|e| self.write_error(e))?;
        *guard = next;
        Ok(true)
    }

    fn write_error(&self, err: io::Error) -> String {
        let name = self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        tracing::error!("could not save {}: {err}", self.path.display());
        format!("Could not save {name}: {err}")
    }
}

fn backup_path(path: &Path) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "store".into());
    path.with_file_name(format!("{name}.corrupt-{}", now_ms()))
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    bytes.push(b'\n');
    write_atomic(path, &bytes)
}

/// Write `bytes` to `path` via a temp file + rename, so readers never see a
/// half-written file and a crash leaves either the old or the new contents.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    fs::create_dir_all(dir)?;
    let name = path.file_name().ok_or_else(|| io::Error::other("store path has no file name"))?;
    let tmp = dir.join(format!(".{}.{}.tmp", name.to_string_lossy(), std::process::id()));

    let result = (|| {
        let mut file = open_private(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn open_private(path: &Path) -> io::Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Deserialize;

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
    struct Doc {
        name: String,
        n: u32,
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> =
            fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    #[test]
    fn missing_file_uses_default_without_writing() {
        let dir = tempfile::tempdir().unwrap();
        let store = JsonStore::open(dir.path().join("doc.json"), || Doc { name: "d".into(), n: 1 });
        assert_eq!(store.get(), Doc { name: "d".into(), n: 1 });
        assert!(files(dir.path()).is_empty());
    }

    #[test]
    fn save_and_reload() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested/doc.json");
        let store = JsonStore::open(path.clone(), Doc::default);
        store
            .update(|d| {
                d.name = "saved".into();
                d.n = 7;
                Ok(())
            })
            .unwrap();
        let reopened = JsonStore::open(path.clone(), Doc::default);
        assert_eq!(reopened.get(), Doc { name: "saved".into(), n: 7 });
        // no temp files left behind
        assert_eq!(files(path.parent().unwrap()), vec!["doc.json"]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    #[test]
    fn corrupt_file_is_backed_up_and_reset() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("doc.json");
        fs::write(&path, b"{ this is not json").unwrap();
        let store = JsonStore::open(path.clone(), || Doc { name: "fresh".into(), n: 0 });
        assert_eq!(store.get().name, "fresh");

        let names = files(dir.path());
        assert_eq!(names.len(), 2, "{names:?}");
        let backup = names.iter().find(|n| n.starts_with("doc.json.corrupt-")).expect("backup exists");
        assert_eq!(fs::read(dir.path().join(backup)).unwrap(), b"{ this is not json");
        // the reset default is on disk
        let on_disk: Doc = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(on_disk.name, "fresh");
    }

    #[test]
    fn wrong_shape_counts_as_corrupt() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("list.json");
        fs::write(&path, br#"{"not": "a list"}"#).unwrap();
        let store: JsonStore<Vec<Doc>> = JsonStore::open(path, Vec::new);
        assert!(store.get().is_empty());
    }

    #[test]
    fn failed_update_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("doc.json");
        let store = JsonStore::open(path.clone(), Doc::default);
        let err = store
            .update(|d| {
                d.n = 99;
                Err::<(), _>("nope".to_string())
            })
            .unwrap_err();
        assert_eq!(err, "nope");
        assert_eq!(store.get().n, 0);
        assert!(!path.exists());
    }

    #[test]
    fn modify_only_writes_on_change() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("doc.json");
        let store = JsonStore::open(path.clone(), Doc::default);
        assert!(!store.modify(|_| false).unwrap());
        assert!(!path.exists());
        assert!(
            store
                .modify(|d| {
                    d.n = 3;
                    true
                })
                .unwrap()
        );
        assert!(path.exists());
        assert_eq!(store.read(|d| d.n), 3);
    }
}
