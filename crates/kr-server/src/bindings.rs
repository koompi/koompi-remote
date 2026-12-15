//! Persistent first-come binding of each `PeerId` to the first key that
//! registered it.
//!
//! IDs are only ~30 bits of BLAKE3(public key), so a second key for a victim's
//! ID can be ground in minutes. Without a binding, an attacker could wait for
//! the victim to go offline and register as them. With it, a different key is
//! refused (`IdConflict`) for as long as the binding lives: forever while the
//! owner is online, and for `ttl` after the owner was last seen.
//!
//! Storage: an append-only JSON-lines log (`id-bindings.jsonl`) in the data
//! directory, one `{"id","key","seen"}` record per bind/refresh and one
//! `{"id","released"}` tombstone per admin release ([`BindingStore::unbind`]);
//! the last record per ID wins. New bindings and releases are fsync'ed before
//! anyone is told they happened. The log is compacted (tmp file + fsync +
//! rename + dir fsync) at start-up and whenever it grows to twice the live
//! set; compaction writes only live bindings, so tombstones disappear with the
//! records they cancel. A crash never loses committed bindings or releases, and
//! a torn final line is simply skipped on load.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kr_proto::PeerId;
use serde::{Deserialize, Serialize};

use crate::ratelimit::lock;

/// File name of the binding log inside the data directory.
pub const BINDINGS_FILE: &str = "id-bindings.jsonl";
/// `last_seen` refreshes are written at most this often per ID.
const REFRESH_MS: u64 = 60 * 60 * 1000;
/// Never compact before the log has this many records.
const COMPACT_MIN_RECORDS: usize = 4096;

/// Milliseconds since the UNIX epoch (wall clock, persisted).
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

/// Outcome of [`BindingStore::claim`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claim {
    /// First registration of this ID: it is now bound to the key.
    New,
    /// The key already owns the ID.
    Owner,
    /// The previous owner's binding had expired; the ID now belongs to this key.
    Rebound,
    /// A different key owns the ID.
    Conflict {
        owner_key: [u8; 32],
        last_seen_ms: u64,
        owner_online: bool,
    },
}

/// Outcome of [`BindingStore::unbind`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unbind {
    /// The binding is gone (durably): the next key to register the ID owns it.
    Removed,
    /// No live binding for this ID.
    NotBound,
    /// A device holds the ID right now; nothing was changed.
    Online,
}

/// A live binding as reported by [`BindingStore::get`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BindingInfo {
    /// The owner's public key.
    pub key: [u8; 32],
    /// When the owner was last seen (Unix ms): the start or end of its latest registration.
    pub last_seen_ms: u64,
    /// At least one registration of the owner is live.
    pub online: bool,
}

#[derive(Debug, Serialize, Deserialize)]
struct Record {
    id: u32,
    key: String,
    seen: u64,
}

/// An admin release: the ID has no binding from here on (until a later record).
#[derive(Debug, Serialize, Deserialize)]
struct Tombstone {
    id: u32,
    released: u64,
}

/// One parsed line of the log.
enum Entry {
    Bind {
        id: PeerId,
        key: [u8; 32],
        seen: u64,
    },
    Release {
        id: PeerId,
    },
}

#[derive(Debug)]
struct Binding {
    key: [u8; 32],
    last_seen: u64,
    persisted_seen: u64,
    /// Live registrations holding this binding (not persisted).
    online: u32,
}

#[derive(Debug)]
struct Log {
    dir: PathBuf,
    path: PathBuf,
    file: File,
    records: usize,
    /// A write failed part-way: rewrite the file before appending again.
    needs_compaction: bool,
}

#[derive(Debug)]
struct Inner {
    map: HashMap<PeerId, Binding>,
    log: Option<Log>,
}

/// The binding table. All methods may block on disk I/O except where noted;
/// call [`claim`](Self::claim) from `spawn_blocking`.
#[derive(Debug)]
pub struct BindingStore {
    ttl_ms: u64,
    inner: Mutex<Inner>,
}

impl BindingStore {
    /// Volatile store (bindings are lost on restart). Used when no data dir is configured.
    pub fn in_memory(ttl: Duration) -> Self {
        Self {
            ttl_ms: duration_ms(ttl),
            inner: Mutex::new(Inner {
                map: HashMap::new(),
                log: None,
            }),
        }
    }

    /// Open (creating if needed) the store in `dir`, load it, drop expired
    /// bindings and compact the log.
    pub fn open(dir: &Path, ttl: Duration) -> io::Result<Self> {
        create_private_dir_all(dir)?;
        let path = dir.join(BINDINGS_FILE);
        let ttl_ms = duration_ms(ttl);
        let now = now_ms();
        let mut map = HashMap::new();
        let mut skipped = 0usize;
        match File::open(&path) {
            Ok(f) => {
                let mut reader = BufReader::new(f);
                let mut line = Vec::new();
                loop {
                    line.clear();
                    if reader.read_until(b'\n', &mut line)? == 0 {
                        break;
                    }
                    if line.iter().all(u8::is_ascii_whitespace) {
                        continue;
                    }
                    match parse_entry(&line) {
                        Some(Entry::Bind { id, key, seen }) => {
                            map.insert(
                                id,
                                Binding {
                                    key,
                                    last_seen: seen,
                                    persisted_seen: seen,
                                    online: 0,
                                },
                            );
                        }
                        Some(Entry::Release { id }) => {
                            map.remove(&id);
                        }
                        None => skipped += 1,
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        if skipped > 0 {
            tracing::warn!(skipped, path = %path.display(), "skipped unreadable binding records (torn write?)");
        }
        map.retain(|_, b: &mut Binding| !is_expired(b, now, ttl_ms));
        let file = compact(dir, &path, &map)?;
        tracing::info!(bindings = map.len(), path = %path.display(), "loaded ID bindings");
        let log = Log {
            dir: dir.to_path_buf(),
            path,
            file,
            records: map.len(),
            needs_compaction: false,
        };
        Ok(Self {
            ttl_ms,
            inner: Mutex::new(Inner {
                map,
                log: Some(log),
            }),
        })
    }

    /// Register `key` for `id` at `now`. On success (anything but `Conflict`)
    /// the binding counts one more live registration; pair it with
    /// [`release`](Self::release). A new binding is durable on disk before
    /// this returns `Ok`; a disk error returns `Err` and binds nothing.
    pub fn claim(&self, id: PeerId, key: &[u8; 32], now: u64) -> io::Result<Claim> {
        let mut inner = lock(&self.inner);
        let previous = match inner.map.get_mut(&id) {
            Some(b) if b.key == *key => {
                b.online += 1;
                b.last_seen = b.last_seen.max(now);
                let refresh = now.saturating_sub(b.persisted_seen) >= REFRESH_MS;
                if refresh {
                    b.persisted_seen = now;
                    // Best effort: losing a refresh only shortens the TTL window.
                    if let Err(e) = inner.append(id, key, now, false, true, self.ttl_ms) {
                        tracing::warn!(error = %e, "failed to persist binding refresh");
                    }
                }
                return Ok(Claim::Owner);
            }
            Some(b) if !is_expired(b, now, self.ttl_ms) => {
                return Ok(Claim::Conflict {
                    owner_key: b.key,
                    last_seen_ms: b.last_seen,
                    owner_online: b.online > 0,
                });
            }
            Some(_) => true,
            None => false,
        };
        inner.append(id, key, now, true, true, self.ttl_ms)?;
        inner.map.insert(
            id,
            Binding {
                key: *key,
                last_seen: now,
                persisted_seen: now,
                online: 1,
            },
        );
        Ok(if previous { Claim::Rebound } else { Claim::New })
    }

    /// A registration of `key` for `id` ended at `now`. Updates `last_seen`
    /// (persisted without fsync, at most hourly). Never compacts, so it is
    /// cheap enough to call from a `Drop` on an async task.
    pub fn release(&self, id: PeerId, key: &[u8; 32], now: u64) {
        let mut inner = lock(&self.inner);
        let Some(b) = inner.map.get_mut(&id) else {
            return;
        };
        if b.key != *key {
            return;
        }
        b.online = b.online.saturating_sub(1);
        b.last_seen = b.last_seen.max(now);
        if now.saturating_sub(b.persisted_seen) >= REFRESH_MS {
            b.persisted_seen = now;
            if let Err(e) = inner.append(id, key, now, false, false, self.ttl_ms) {
                tracing::warn!(error = %e, "failed to persist binding refresh");
            }
        }
    }

    /// `true` if the log should be compacted (cheap check, no I/O).
    pub fn needs_maintenance(&self) -> bool {
        let inner = lock(&self.inner);
        inner.log.as_ref().is_some_and(|log| {
            log.needs_compaction || log.records >= compact_threshold(inner.map.len())
        })
    }

    /// Compact the log if it has grown to twice the live set (or a write
    /// failed). Blocking: call from `spawn_blocking`. Returns whether it compacted.
    pub fn maintain(&self, now: u64) -> io::Result<bool> {
        let mut inner = lock(&self.inner);
        let Inner { map, log } = &mut *inner;
        let Some(log) = log.as_mut() else {
            return Ok(false);
        };
        if !(log.needs_compaction || log.records >= compact_threshold(map.len())) {
            return Ok(false);
        }
        compact_into(map, log, now, self.ttl_ms)?;
        Ok(true)
    }

    /// Drop expired, offline bindings from memory (no I/O; the log forgets
    /// them at the next compaction). Returns how many were removed.
    pub fn prune(&self, now: u64) -> usize {
        let mut inner = lock(&self.inner);
        let before = inner.map.len();
        let ttl = self.ttl_ms;
        inner.map.retain(|_, b| !is_expired(b, now, ttl));
        before - inner.map.len()
    }

    /// Number of bindings held in memory.
    pub fn len(&self) -> usize {
        lock(&self.inner).map.len()
    }

    /// `true` if no binding is held.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The key currently bound to `id` (expired or not).
    pub fn owner(&self, id: PeerId) -> Option<[u8; 32]> {
        lock(&self.inner).map.get(&id).map(|b| b.key)
    }

    /// The live binding of `id` at `now`, if any (an expired binding that
    /// is still held in memory counts as unbound). No I/O.
    pub fn get(&self, id: PeerId, now: u64) -> Option<BindingInfo> {
        let inner = lock(&self.inner);
        let b = inner.map.get(&id)?;
        (!is_expired(b, now, self.ttl_ms)).then_some(BindingInfo {
            key: b.key,
            last_seen_ms: b.last_seen,
            online: b.online > 0,
        })
    }

    /// Number of live (unexpired) bindings at `now`. No I/O, but walks the
    /// whole table under the lock: for occasional admin queries, not hot paths.
    pub fn live_len(&self, now: u64) -> usize {
        let inner = lock(&self.inner);
        inner
            .map
            .values()
            .filter(|b| !is_expired(b, now, self.ttl_ms))
            .count()
    }

    /// Admin release: forget the binding of `id` so the next key to register
    /// it owns it. Refused (`Online`) while any registration of the owner is
    /// live; the check and the removal happen under one lock, so a
    /// registration racing with this call either keeps the ID or binds it
    /// afresh. The release is written to the log as a tombstone and fsync'ed
    /// before this returns `Removed`; on a disk error the binding stays.
    /// Blocking: call from `spawn_blocking`.
    pub fn unbind(&self, id: PeerId, now: u64) -> io::Result<Unbind> {
        let mut inner = lock(&self.inner);
        match inner.map.get(&id) {
            None => return Ok(Unbind::NotBound),
            Some(b) if b.online > 0 => return Ok(Unbind::Online),
            Some(b) if is_expired(b, now, self.ttl_ms) => return Ok(Unbind::NotBound),
            Some(_) => {}
        }
        let tombstone = Tombstone {
            id: id.get(),
            released: now,
        };
        inner.append_record(&tombstone, now, true, true, self.ttl_ms)?;
        inner.map.remove(&id);
        Ok(Unbind::Removed)
    }
}

impl Inner {
    /// Append one record (`seen` doubles as "now"). `sync` = fsync before
    /// returning; `may_compact` = allowed to rewrite the whole file first
    /// (only from blocking contexts).
    fn append(
        &mut self,
        id: PeerId,
        key: &[u8; 32],
        seen: u64,
        sync: bool,
        may_compact: bool,
        ttl_ms: u64,
    ) -> io::Result<()> {
        let record = Record {
            id: id.get(),
            key: to_hex(key),
            seen,
        };
        self.append_record(&record, seen, sync, may_compact, ttl_ms)
    }

    /// Append one log line (a [`Record`] or a [`Tombstone`]); see [`append`](Self::append).
    fn append_record<R: Serialize>(
        &mut self,
        record: &R,
        now: u64,
        sync: bool,
        may_compact: bool,
        ttl_ms: u64,
    ) -> io::Result<()> {
        let Inner { map, log } = self;
        let Some(log) = log.as_mut() else {
            return Ok(());
        };
        let too_long = log.records >= compact_threshold(map.len());
        if log.needs_compaction || (may_compact && too_long) {
            if !may_compact {
                // Can't repair here; the in-memory value is persisted at the next compaction.
                return Ok(());
            }
            compact_into(map, log, now, ttl_ms)?;
        }
        let mut line = serde_json::to_vec(record).map_err(io::Error::other)?;
        line.push(b'\n');
        let result = log
            .file
            .write_all(&line)
            .and_then(|()| if sync { log.file.sync_data() } else { Ok(()) });
        match result {
            Ok(()) => {
                log.records += 1;
                Ok(())
            }
            Err(e) => {
                log.needs_compaction = true;
                Err(e)
            }
        }
    }
}

fn compact_threshold(live: usize) -> usize {
    COMPACT_MIN_RECORDS.max(live.saturating_mul(2))
}

fn compact_into(
    map: &mut HashMap<PeerId, Binding>,
    log: &mut Log,
    now: u64,
    ttl_ms: u64,
) -> io::Result<()> {
    map.retain(|_, b| !is_expired(b, now, ttl_ms));
    for b in map.values_mut() {
        b.persisted_seen = b.last_seen;
    }
    log.file = compact(&log.dir, &log.path, map)?;
    log.records = map.len();
    log.needs_compaction = false;
    Ok(())
}

fn is_expired(b: &Binding, now: u64, ttl_ms: u64) -> bool {
    b.online == 0 && now.saturating_sub(b.last_seen) > ttl_ms
}

fn duration_ms(d: Duration) -> u64 {
    u64::try_from(d.as_millis()).unwrap_or(u64::MAX)
}

fn parse_entry(line: &[u8]) -> Option<Entry> {
    if let Ok(rec) = serde_json::from_slice::<Record>(line) {
        return Some(Entry::Bind {
            id: PeerId::new(rec.id)?,
            key: from_hex32(&rec.key)?,
            seen: rec.seen,
        });
    }
    let tomb: Tombstone = serde_json::from_slice(line).ok()?;
    Some(Entry::Release {
        id: PeerId::new(tomb.id)?,
    })
}

/// Atomically replace the log with the live set and return an append handle.
fn compact(dir: &Path, path: &Path, map: &HashMap<PeerId, Binding>) -> io::Result<File> {
    let tmp = path.with_extension("jsonl.tmp");
    {
        let f = create_private_file(&tmp)?;
        let mut w = BufWriter::new(f);
        for (id, b) in map {
            serde_json::to_writer(
                &mut w,
                &Record {
                    id: id.get(),
                    key: to_hex(&b.key),
                    seen: b.last_seen,
                },
            )
            .map_err(io::Error::other)?;
            w.write_all(b"\n")?;
        }
        let f = w.into_inner().map_err(|e| e.into_error())?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    sync_dir(dir)?;
    OpenOptions::new().append(true).open(path)
}

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn from_hex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 || !s.is_ascii() {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// First 8 hex digits of a key, for logs.
pub fn short_key(key: &[u8; 32]) -> String {
    to_hex(&key[..4])
}

#[cfg(unix)]
fn create_private_file(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
}

#[cfg(not(unix))]
fn create_private_file(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)
}

#[cfg(unix)]
fn create_private_dir_all(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
}

#[cfg(not(unix))]
fn create_private_dir_all(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)
}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
fn sync_dir(_dir: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 24 * 60 * 60 * 1000;

    fn id(n: u32) -> PeerId {
        PeerId::new(n).unwrap()
    }

    #[test]
    fn first_come_owner_offline_conflict_and_ttl_expiry() {
        let store = BindingStore::in_memory(Duration::from_millis(180 * DAY));
        let t0 = 1_000 * DAY;
        assert_eq!(
            store.claim(id(123_456_789), &[1; 32], t0).unwrap(),
            Claim::New
        );
        // Online owner: a different key is refused.
        assert!(matches!(
            store.claim(id(123_456_789), &[2; 32], t0 + 1).unwrap(),
            Claim::Conflict {
                owner_online: true,
                ..
            }
        ));
        store.release(id(123_456_789), &[1; 32], t0 + 10);
        // Owner offline but within the TTL: still refused.
        assert!(matches!(
            store.claim(id(123_456_789), &[2; 32], t0 + 179 * DAY).unwrap(),
            Claim::Conflict { owner_online: false, owner_key, .. } if owner_key == [1; 32]
        ));
        // Owner comes back: fine, and the TTL restarts from now.
        assert_eq!(
            store
                .claim(id(123_456_789), &[1; 32], t0 + 179 * DAY)
                .unwrap(),
            Claim::Owner
        );
        store.release(id(123_456_789), &[1; 32], t0 + 179 * DAY);
        assert!(matches!(
            store
                .claim(id(123_456_789), &[2; 32], t0 + 300 * DAY)
                .unwrap(),
            Claim::Conflict { .. }
        ));
        // TTL expired since last seen: the ID can be re-bound.
        assert_eq!(
            store
                .claim(id(123_456_789), &[2; 32], t0 + 360 * DAY)
                .unwrap(),
            Claim::Rebound
        );
        assert_eq!(store.owner(id(123_456_789)), Some([2; 32]));
    }

    #[test]
    fn online_owner_never_expires() {
        let store = BindingStore::in_memory(Duration::from_millis(DAY));
        assert_eq!(
            store.claim(id(200_000_000), &[1; 32], 0).unwrap(),
            Claim::New
        );
        assert!(matches!(
            store.claim(id(200_000_000), &[2; 32], 10 * DAY).unwrap(),
            Claim::Conflict { .. }
        ));
        // Two live registrations of the owner (reconnect overlap): one release keeps it online.
        assert_eq!(
            store.claim(id(200_000_000), &[1; 32], 10 * DAY).unwrap(),
            Claim::Owner
        );
        store.release(id(200_000_000), &[1; 32], 10 * DAY);
        assert!(matches!(
            store.claim(id(200_000_000), &[2; 32], 20 * DAY).unwrap(),
            Claim::Conflict { .. }
        ));
        store.release(id(200_000_000), &[1; 32], 20 * DAY);
        assert_eq!(
            store.claim(id(200_000_000), &[2; 32], 22 * DAY).unwrap(),
            Claim::Rebound
        );
        assert_eq!(store.prune(22 * DAY), 0);
    }

    #[test]
    fn survives_reopen_and_skips_torn_lines() {
        let dir = tempfile::tempdir().unwrap();
        let ttl = Duration::from_millis(180 * DAY);
        let now = now_ms();
        {
            let store = BindingStore::open(dir.path(), ttl).unwrap();
            assert_eq!(
                store.claim(id(300_000_000), &[3; 32], now).unwrap(),
                Claim::New
            );
            assert_eq!(
                store.claim(id(300_000_001), &[4; 32], now).unwrap(),
                Claim::New
            );
            store.release(id(300_000_000), &[3; 32], now);
        }
        // Simulate a crash in the middle of an append.
        let path = dir.path().join(BINDINGS_FILE);
        let mut f = OpenOptions::new().append(true).open(&path).unwrap();
        f.write_all(b"{\"id\":300000002,\"key\":\"ab").unwrap();
        drop(f);

        let store = BindingStore::open(dir.path(), ttl).unwrap();
        assert_eq!(store.len(), 2);
        assert_eq!(store.owner(id(300_000_000)), Some([3; 32]));
        assert!(matches!(
            store.claim(id(300_000_000), &[9; 32], now).unwrap(),
            Claim::Conflict { .. }
        ));
        assert_eq!(
            store.claim(id(300_000_002), &[5; 32], now).unwrap(),
            Claim::New
        );
        drop(store);
        let store = BindingStore::open(dir.path(), ttl).unwrap();
        assert_eq!(store.len(), 3);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn expired_bindings_dropped_on_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(BINDINGS_FILE);
        let old = now_ms() - 10 * DAY;
        let line = format!(
            "{{\"id\":400000000,\"key\":\"{}\",\"seen\":{old}}}\n",
            to_hex(&[7; 32])
        );
        fs::write(&path, line).unwrap();
        assert_eq!(
            BindingStore::open(dir.path(), Duration::from_millis(DAY))
                .unwrap()
                .len(),
            0
        );
        fs::write(
            &path,
            format!(
                "{{\"id\":400000000,\"key\":\"{}\",\"seen\":{old}}}\n",
                to_hex(&[7; 32])
            ),
        )
        .unwrap();
        assert_eq!(
            BindingStore::open(dir.path(), Duration::from_millis(30 * DAY))
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn log_is_compacted_when_it_grows() {
        let dir = tempfile::tempdir().unwrap();
        let store = BindingStore::open(dir.path(), Duration::from_millis(DAY)).unwrap();
        let mut t = now_ms();
        // Many refreshes of one ID: the log must not grow without bound.
        assert_eq!(
            store.claim(id(500_000_000), &[1; 32], t).unwrap(),
            Claim::New
        );
        for _ in 0..(COMPACT_MIN_RECORDS * 2) {
            t += REFRESH_MS;
            store.release(id(500_000_000), &[1; 32], t);
            assert_eq!(
                store.claim(id(500_000_000), &[1; 32], t).unwrap(),
                Claim::Owner
            );
        }
        // Refreshes written by release() never compact inline; the periodic
        // maintenance pass does.
        assert!(store.needs_maintenance());
        assert!(store.maintain(t).unwrap());
        assert!(!store.needs_maintenance());
        let lines = fs::read_to_string(dir.path().join(BINDINGS_FILE))
            .unwrap()
            .lines()
            .count();
        assert_eq!(lines, 1);
        assert_eq!(store.owner(id(500_000_000)), Some([1; 32]));
    }

    fn log_lines(dir: &Path) -> Vec<String> {
        fs::read_to_string(dir.join(BINDINGS_FILE))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    #[test]
    fn unbind_refuses_online_owner_and_frees_the_id() {
        let store = BindingStore::in_memory(Duration::from_millis(180 * DAY));
        let t0 = 1_000 * DAY;
        assert_eq!(store.unbind(id(600_000_000), t0).unwrap(), Unbind::NotBound);
        assert_eq!(
            store.claim(id(600_000_000), &[1; 32], t0).unwrap(),
            Claim::New
        );
        assert_eq!(
            store.get(id(600_000_000), t0 + 1),
            Some(BindingInfo {
                key: [1; 32],
                last_seen_ms: t0,
                online: true,
            })
        );
        // Never kick a connected owner.
        assert_eq!(
            store.unbind(id(600_000_000), t0 + 1).unwrap(),
            Unbind::Online
        );
        assert_eq!(store.owner(id(600_000_000)), Some([1; 32]));
        store.release(id(600_000_000), &[1; 32], t0 + 5);
        assert_eq!(
            store
                .get(id(600_000_000), t0 + 6)
                .map(|b| (b.online, b.last_seen_ms)),
            Some((false, t0 + 5))
        );
        assert_eq!(store.live_len(t0 + 6), 1);
        assert_eq!(
            store.unbind(id(600_000_000), t0 + 6).unwrap(),
            Unbind::Removed
        );
        assert_eq!(store.get(id(600_000_000), t0 + 6), None);
        assert_eq!(store.live_len(t0 + 6), 0);
        assert_eq!(
            store.unbind(id(600_000_000), t0 + 7).unwrap(),
            Unbind::NotBound
        );
        // A different key now gets the ID as a fresh binding.
        assert_eq!(
            store.claim(id(600_000_000), &[2; 32], t0 + 8).unwrap(),
            Claim::New
        );
        assert_eq!(store.owner(id(600_000_000)), Some([2; 32]));
    }

    #[test]
    fn expired_binding_reads_as_unbound() {
        let store = BindingStore::in_memory(Duration::from_millis(DAY));
        assert_eq!(
            store.claim(id(610_000_000), &[1; 32], 0).unwrap(),
            Claim::New
        );
        store.release(id(610_000_000), &[1; 32], 0);
        assert!(store.get(id(610_000_000), DAY).is_some());
        assert_eq!(store.live_len(DAY), 1);
        // Past the TTL but not yet pruned: not bound, not counted, not removable.
        assert_eq!(store.get(id(610_000_000), 2 * DAY), None);
        assert_eq!(store.live_len(2 * DAY), 0);
        assert_eq!(store.len(), 1);
        assert_eq!(
            store.unbind(id(610_000_000), 2 * DAY).unwrap(),
            Unbind::NotBound
        );
    }

    #[test]
    fn tombstone_survives_reopen_and_compaction_drops_it() {
        let dir = tempfile::tempdir().unwrap();
        let ttl = Duration::from_millis(180 * DAY);
        let now = now_ms();
        {
            let store = BindingStore::open(dir.path(), ttl).unwrap();
            for (n, key) in [(620_000_000, [1; 32]), (620_000_001, [2; 32])] {
                assert_eq!(store.claim(id(n), &key, now).unwrap(), Claim::New);
                store.release(id(n), &key, now);
            }
            assert_eq!(store.unbind(id(620_000_000), now).unwrap(), Unbind::Removed);
            // The release is in the log as a tombstone right away.
            let lines = log_lines(dir.path());
            assert_eq!(lines.len(), 3, "{lines:?}");
            assert_eq!(lines[2], format!("{{\"id\":620000000,\"released\":{now}}}"));
        }
        // Reopen: the tombstone is honoured, and start-up compaction writes
        // only the live binding (no tombstone, no cancelled record).
        let store = BindingStore::open(dir.path(), ttl).unwrap();
        assert_eq!(store.len(), 1);
        assert_eq!(store.owner(id(620_000_000)), None);
        assert_eq!(store.owner(id(620_000_001)), Some([2; 32]));
        let lines = log_lines(dir.path());
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("620000001"), "{lines:?}");
        // Released ID: a new key binds it, and that survives a reopen too.
        assert_eq!(
            store.claim(id(620_000_000), &[3; 32], now).unwrap(),
            Claim::New
        );
        drop(store);
        let store = BindingStore::open(dir.path(), ttl).unwrap();
        assert_eq!(store.owner(id(620_000_000)), Some([3; 32]));
        assert_eq!(store.len(), 2);
    }

    #[test]
    fn last_record_wins_across_bind_release_bind() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(BINDINGS_FILE);
        let now = now_ms();
        let bind = |n: u32, key: [u8; 32]| {
            format!(
                "{{\"id\":{n},\"key\":\"{}\",\"seen\":{now}}}\n",
                to_hex(&key)
            )
        };
        let release = |n: u32| format!("{{\"id\":{n},\"released\":{now}}}\n");
        let log = [
            bind(630_000_000, [1; 32]),
            release(630_000_000),
            bind(630_000_000, [2; 32]), // re-bound after the release
            bind(630_000_001, [3; 32]),
            release(630_000_001),                  // released last
            release(630_000_002),                  // release of an unknown ID: harmless
            "{\"id\":630000003,\"rele".to_owned(), // torn tombstone
        ]
        .concat();
        fs::write(&path, log).unwrap();
        let store = BindingStore::open(dir.path(), Duration::from_millis(180 * DAY)).unwrap();
        assert_eq!(store.owner(id(630_000_000)), Some([2; 32]));
        assert_eq!(store.owner(id(630_000_001)), None);
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn compaction_drops_tombstones_with_their_records() {
        let dir = tempfile::tempdir().unwrap();
        let store = BindingStore::open(dir.path(), Duration::from_millis(DAY)).unwrap();
        let mut t = now_ms();
        let live = id(640_000_000);
        assert_eq!(store.claim(live, &[9; 32], t).unwrap(), Claim::New);
        for n in 640_000_001..640_000_009 {
            assert_eq!(store.claim(id(n), &[1; 32], t).unwrap(), Claim::New);
            store.release(id(n), &[1; 32], t);
            assert_eq!(store.unbind(id(n), t).unwrap(), Unbind::Removed);
        }
        let is_tombstone =
            |line: &String| matches!(parse_entry(line.as_bytes()), Some(Entry::Release { .. }));
        assert_eq!(
            log_lines(dir.path())
                .iter()
                .filter(|l| is_tombstone(l))
                .count(),
            8
        );
        // Grow the log with cheap last-seen refreshes of the live binding
        // until the periodic maintenance pass wants to compact it.
        while !store.needs_maintenance() {
            t += REFRESH_MS;
            store.release(live, &[9; 32], t);
            assert_eq!(store.claim(live, &[9; 32], t).unwrap(), Claim::Owner);
        }
        assert!(store.maintain(t).unwrap());
        let lines = log_lines(dir.path());
        assert_eq!(lines.len(), 1, "only the live binding is left");
        assert!(!is_tombstone(&lines[0]) && lines[0].contains("640000000"));
        drop(store);
        let store = BindingStore::open(dir.path(), Duration::from_millis(DAY)).unwrap();
        assert_eq!(store.owner(live), Some([9; 32]));
        assert_eq!(store.owner(id(640_000_001)), None);
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn hex_roundtrip_and_rejects_garbage() {
        let k = [0xABu8; 32];
        assert_eq!(from_hex32(&to_hex(&k)), Some(k));
        assert_eq!(from_hex32("zz"), None);
        assert_eq!(from_hex32(&"g".repeat(64)), None);
        assert_eq!(short_key(&k), "abababab");
    }
}
