//! Automatic updates (docs/ARCHITECTURE.md §5.5), with tauri-plugin-updater used from
//! Rust only: the web view has no `updater:` permission.
//!
//! * **Manifest**: Tauri's static JSON from `plugins.updater.endpoints` in tauri.conf.json,
//!   tried in order: KOOMPI's admin (`/api/public/remote/latest.json`, where a super admin
//!   imports each release and can pause it), then `updates/latest.json` on the repo's main
//!   branch (raw GitHub), written by `packaging/update-manifest.py`. The plugin (2.14) tries
//!   the next endpoint when one can't be reached, answers with an error status, or sends
//!   JSON that is not a manifest. A manifest it can read ends the check, and so does
//!   `204 No Content` ("no update"); a `200` whose body is not JSON fails the whole check.
//!   When every endpoint fails, the error is the last connection or manifest error, else
//!   `ReleaseNotFound` (`failed`). A download must carry a minisign signature by the
//!   KOOMPI Remote updater key (`plugins.updater.pubkey`) that names the version it was
//!   signed for (`requireSignedVersion`, which `tauri build` writes into the signature);
//!   anything else is refused with `bad_signature`.
//! * **When**: [`FIRST_CHECK`] after start, then every [`CHECK_EVERY`] by the wall clock (a
//!   laptop that slept through the night checks soon after it wakes), plus
//!   `check_for_update`. No check runs while an update is downloading, ready or installing.
//! * **Download**: a newer version ([`is_newer`]: semver, build metadata ignored) is
//!   downloaded at once, into memory, with `update-status` progress at most every
//!   [`PROGRESS_EVERY`]; the plugin verifies the signature, then the state is `ready`.
//!   Nothing installs by itself.
//! * **Install** (`install_update`): only in `ready`, refused with `session_active` while
//!   any session (viewer or host) is connected ([`any_session_connected`]), and only from an
//!   installed app ([`installable`]).
//!   - Windows: the plugin writes the NSIS setup to a temp folder, runs
//!     `cleanup_before_exit` (which hides the window and releases the single-instance
//!     lock), starts the setup with `/P /UPDATE /R /ARGS …` (passive: a progress bar only,
//!     after Windows' administrator prompt, unless this copy is one: the app is in Program
//!     Files from 0.1.8; `/R` starts the app again, as the user, with the same arguments)
//!     and ends this process at once with `std::process::exit(0)`, so `install_update`
//!     only returns there when the user answers No (`failed`, the window comes back).
//!   - macOS: the plugin unpacks the `.app.tar.gz` next to the app and swaps the bundles
//!     (asking for an administrator password only when the user cannot write to the app's
//!     folder); then [`tauri::AppHandle::request_restart`] goes through the normal exit
//!     (`RunEvent::Exit` closes the session service) and relaunches the new bundle.
//!
//!   Refusals leave the status as it was; `install_update` rejects with the bare code
//!   (`session_active`, else `failed`). An installer that fails after the command accepted
//!   gives `error` / `failed` with `version` still set; the next check downloads again.
//! * **Errors** are codes (`UpdateErrorCode`), details only in the log. An automatic check
//!   or download that fails because the network is down is quiet: the status goes back to
//!   the last one without an error (`idle` or `up_to_date`). A check the user asked for
//!   reports `error` / `offline`. `checkedAt` changes only when a check succeeds
//!   (`up_to_date`, or a newer version found).
//! * **Debug builds only**: `KR_UPDATE_ENDPOINT` (a manifest URL; `http://` is allowed in
//!   debug builds) and `KR_UPDATE_PUBKEY` (the contents of a `.pub` file from
//!   `tauri signer generate`) replace the configured ones, to try the whole flow against a
//!   local server ([`DevOverrides`]). Release builds don't contain the code that reads them.
//!
//! The decisions (states, versions, the release-notes URL, progress throttling, the
//! schedule, which errors count as offline) are plain types and functions, tested
//! without Tauri; [`Updates`] wires them to the plugin, the event and the commands.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kr_session::{SessionSnapshot, SessionState};
use semver::{BuildMetadata, Version};
use tauri::AppHandle;
use tauri_plugin_updater::{Update, UpdaterExt};
use tokio::sync::watch;

use crate::dto::{UpdateErrorCode, UpdateState, UpdateStatus, event};
use crate::state::emit;
use crate::store::{lock, now_ms};

/// The first automatic check, after start.
pub const FIRST_CHECK: Duration = Duration::from_secs(10);
/// Automatic checks after the first one.
pub const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// How often the schedule looks at the wall clock.
const TICK: Duration = Duration::from_secs(60);
/// Download progress events at most this often (about 4 per second).
pub const PROGRESS_EVERY: Duration = Duration::from_millis(250);
/// Longest the manifest request may take.
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// A download that receives nothing for this long has stalled (counts as offline).
const READ_TIMEOUT: Duration = Duration::from_secs(60);
/// The GitHub release page of a version, without the version.
const RELEASE_PAGE: &str = "https://github.com/koompi/koompi-remote/releases/tag/v";

// ---------------------------------------------------------------- pure logic

/// Whether `offered` is an update for `current`: a greater semver version, ignoring build
/// metadata (`0.1.5+mac` is still 0.1.5). A pre-release counts as newer than the release
/// before it (`0.1.6-rc.1` > `0.1.5`), and older than its own release.
pub fn is_newer(current: &Version, offered: &Version) -> bool {
    let without_build = |v: &Version| Version { build: BuildMetadata::EMPTY, ..v.clone() };
    without_build(offered) > without_build(current)
}

/// The release page for `version` (the update's, from `UpdateStatus.version`) or, when
/// there is none or it is not a semver version, for `current`. Only a parsed version goes
/// into the URL.
pub fn release_notes_url(version: Option<&str>, current: &str) -> Option<String> {
    [version, Some(current)]
        .into_iter()
        .flatten()
        .find_map(|v| Version::parse(v.trim()).ok())
        .map(|v| format!("{RELEASE_PAGE}{v}"))
}

/// `true` while any session, viewer or host, is connected: installing would restart the
/// app and drop it (a helper must never drop the person they are helping). Sessions still
/// connecting, authenticating or awaiting the host's accept don't count (contract:
/// "while any session is connected").
pub fn any_session_connected(sessions: &[SessionSnapshot]) -> bool {
    sessions.iter().any(|s| s.state == SessionState::Connected)
}

/// Whether the app running from `exe` can be replaced by an update.
/// * macOS: only from inside `<name>.app/Contents/MacOS/`. The plugin swaps the folder two
///   levels above the executable for the new bundle; for a `target/debug` build that
///   would be the build folder.
/// * Windows: the NSIS setup installs into the app's own install folder, never into the
///   running executable's folder, so any build qualifies.
/// * Linux: only from an AppImage, which the plugin replaces with the new one. The .deb,
///   the .rpm and a build folder belong to the package manager or the developer.
pub fn installable(exe: &Path) -> bool {
    if cfg!(target_os = "macos") {
        in_app_bundle(exe)
    } else if cfg!(windows) {
        true
    } else {
        let var = |name| std::env::var_os(name).map(std::path::PathBuf::from);
        in_appimage(exe, var("APPIMAGE").as_deref(), var("APPDIR").as_deref())
    }
}

/// `appimage` and `appdir` are what the AppImage runtime sets: the file itself and where
/// its contents are. A program started *by* some other AppImage inherits them, so the
/// executable must be inside.
pub(crate) fn in_appimage(exe: &Path, appimage: Option<&Path>, appdir: Option<&Path>) -> bool {
    appimage.is_some_and(Path::is_absolute) && appdir.is_some_and(|dir| dir.is_absolute() && exe.starts_with(dir))
}

fn in_app_bundle(exe: &Path) -> bool {
    let mut up = exe.ancestors().skip(1);
    let (Some(macos), Some(contents), Some(bundle)) = (up.next(), up.next(), up.next()) else { return false };
    macos.file_name().is_some_and(|n| n == "MacOS")
        && contents.file_name().is_some_and(|n| n == "Contents")
        && bundle.extension().is_some_and(|e| e == "app")
}

/// The contract's code for an updater error: network trouble (no connection, DNS, TLS, a
/// timeout, a connection dropped during the download) is `offline`; a signature that does
/// not verify with the KOOMPI key or does not name the announced version is
/// `bad_signature`; anything else (no manifest, a manifest that is not JSON, a missing
/// platform, an HTTP error, disk, installer) is `failed`.
pub fn error_code(e: &tauri_plugin_updater::Error) -> UpdateErrorCode {
    use tauri_plugin_updater::Error as E;
    match e {
        E::Reqwest(e) if e.is_connect() || e.is_timeout() || e.is_request() || e.is_body() || connection_lost(e) => {
            UpdateErrorCode::Offline
        }
        E::Minisign(_)
        | E::Base64(_)
        | E::SignatureUtf8(_)
        | E::SignedVersionMismatch { .. }
        | E::MissingSignedVersion => UpdateErrorCode::BadSignature,
        _ => UpdateErrorCode::Failed,
    }
}

/// A network I/O error among `e`'s causes. reqwest reports a connection that broke while
/// the body was being read (the manifest, or the download's stream) as a *decode* error,
/// with the I/O error underneath; a JSON error has none.
fn connection_lost(e: &(dyn std::error::Error + 'static)) -> bool {
    use std::io::ErrorKind as K;
    let mut cause = e.source();
    while let Some(c) = cause {
        if let Some(io) = c.downcast_ref::<std::io::Error>()
            && matches!(
                io.kind(),
                K::UnexpectedEof
                    | K::ConnectionReset
                    | K::ConnectionAborted
                    | K::ConnectionRefused
                    | K::BrokenPipe
                    | K::TimedOut
                    | K::NotConnected
                    | K::HostUnreachable
                    | K::NetworkUnreachable
                    | K::NetworkDown
            )
        {
            return true;
        }
        cause = c.source();
    }
    false
}

/// At most one progress event per `every`.
#[derive(Debug, Clone)]
pub struct Throttle {
    every: Duration,
    last: Instant,
}

impl Throttle {
    /// Counts from `start` (the event that started the download).
    pub fn new(every: Duration, start: Instant) -> Self {
        Self { every, last: start }
    }

    /// Whether an event may go out at `now`; if so, the next one waits `every` from now.
    pub fn due(&mut self, now: Instant) -> bool {
        if now.saturating_duration_since(self.last) < self.every {
            return false;
        }
        self.last = now;
        true
    }
}

/// When automatic checks are due, by the wall clock (ms since the epoch): the monotonic
/// clock stops while a Mac sleeps, so a 6-hour timer could take days.
#[derive(Debug, Clone, Copy, Default)]
pub struct Schedule {
    last: Option<u64>,
}

impl Schedule {
    /// Due before the first check, [`CHECK_EVERY`] after the last one, or when the clock was
    /// set back before it.
    pub fn due(&self, now_ms: u64) -> bool {
        match self.last {
            None => true,
            Some(last) => now_ms < last || now_ms - last >= CHECK_EVERY.as_millis() as u64,
        }
    }

    pub fn ran(&mut self, now_ms: u64) {
        self.last = Some(now_ms);
    }
}

/// What [`Machine::begin_check`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Begin {
    /// A check starts now: run it.
    Started,
    /// A check is already running; a manual call made its errors the user's (not quiet).
    Joined,
    /// Downloading, ready or installing: no check.
    Busy,
}

/// The state machine behind `UpdateStatus`. No I/O: the caller runs the check, the download
/// and the install, and reports what happened.
#[derive(Debug, Clone)]
pub struct Machine {
    status: UpdateStatus,
    /// The last settled status without an error (`idle` or `up_to_date`): where a quiet
    /// failure (automatic, offline) goes back to.
    quiet: UpdateStatus,
    /// The check or download in progress was asked for by the user: its errors are shown.
    manual: bool,
}

impl Machine {
    pub fn new(current_version: impl Into<String>) -> Self {
        let status = UpdateStatus {
            state: UpdateState::Idle,
            current_version: current_version.into(),
            version: None,
            downloaded: 0,
            total: None,
            error_code: None,
            checked_at: None,
        };
        Self { quiet: status.clone(), status, manual: false }
    }

    pub fn status(&self) -> &UpdateStatus {
        &self.status
    }

    /// A check is wanted (`manual`: the user asked for it).
    pub fn begin_check(&mut self, manual: bool) -> Begin {
        match self.status.state {
            UpdateState::Checking | UpdateState::Downloading => {
                self.manual |= manual;
                if self.status.state == UpdateState::Checking { Begin::Joined } else { Begin::Busy }
            }
            UpdateState::Ready | UpdateState::Installing => Begin::Busy,
            UpdateState::Idle | UpdateState::UpToDate | UpdateState::Error => {
                self.manual = manual;
                self.status = UpdateStatus { state: UpdateState::Checking, ..self.cleared() };
                Begin::Started
            }
        }
    }

    /// The check finished: `Ok(None)` nothing newer, `Ok(Some(version))` a newer version
    /// whose download starts now. Only these two set `checkedAt` (to `at_ms`); a check
    /// that failed leaves it as it was.
    pub fn checked(&mut self, result: Result<Option<String>, UpdateErrorCode>, at_ms: u64) {
        if self.status.state != UpdateState::Checking {
            return;
        }
        match result {
            Ok(None) => {
                self.status = UpdateStatus { state: UpdateState::UpToDate, checked_at: Some(at_ms), ..self.cleared() };
                self.quiet = self.status.clone();
                self.manual = false;
            }
            Ok(Some(version)) => {
                self.status = UpdateStatus {
                    state: UpdateState::Downloading,
                    version: Some(version),
                    checked_at: Some(at_ms),
                    ..self.cleared()
                };
            }
            Err(code) => self.fail(code),
        }
    }

    /// `chunk` more bytes arrived; `total` is the size the server announced, if any.
    pub fn progress(&mut self, chunk: usize, total: Option<u64>) {
        if self.status.state != UpdateState::Downloading {
            return;
        }
        self.status.downloaded = self.status.downloaded.saturating_add(chunk as u64);
        self.status.total = total.or(self.status.total);
    }

    /// The download ended: `Ok` downloaded and verified (`ready`), or why it failed.
    pub fn downloaded(&mut self, result: Result<(), UpdateErrorCode>) {
        if self.status.state != UpdateState::Downloading {
            return;
        }
        match result {
            Ok(()) => {
                self.status.state = UpdateState::Ready;
                self.status.total = self.status.total.or(Some(self.status.downloaded));
                self.manual = false;
            }
            Err(code) => self.fail(code),
        }
    }

    /// `install_update`: `Ok` (state `installing`) when the downloaded update may be
    /// installed now. Otherwise the state is left as it was: `session_active` while a
    /// session is connected, `failed` when nothing is ready or this app cannot be
    /// replaced ([`installable`]).
    pub fn begin_install(&mut self, session_active: bool, installable: bool) -> Result<(), UpdateErrorCode> {
        if self.status.state != UpdateState::Ready {
            return Err(UpdateErrorCode::Failed);
        }
        if session_active {
            return Err(UpdateErrorCode::SessionActive);
        }
        if !installable {
            return Err(UpdateErrorCode::Failed);
        }
        self.status.state = UpdateState::Installing;
        Ok(())
    }

    /// The installer failed after `install_update` accepted (it could not start, the
    /// bundle could not be replaced); the app keeps running this version. `error` /
    /// `failed` with `version` still set. The download is gone: the next check fetches
    /// it again.
    pub fn install_failed(&mut self) {
        if self.status.state == UpdateState::Installing {
            self.status = UpdateStatus {
                state: UpdateState::Error,
                error_code: Some(UpdateErrorCode::Failed),
                version: self.status.version.clone(),
                ..self.cleared()
            };
            self.manual = false;
        }
    }

    /// `error` with `code` (`version` cleared, `checkedAt` kept), except an automatic check
    /// or download that failed offline, which goes back quietly to the last status without
    /// an error (`idle` or `up_to_date`), keeping the `checkedAt` of the last check that
    /// succeeded.
    fn fail(&mut self, code: UpdateErrorCode) {
        if code == UpdateErrorCode::Offline && !self.manual {
            self.status = UpdateStatus { checked_at: self.status.checked_at, ..self.quiet.clone() };
        } else {
            self.status = UpdateStatus { state: UpdateState::Error, error_code: Some(code), ..self.cleared() };
        }
        self.manual = false;
    }

    /// The current status without update, progress or error.
    fn cleared(&self) -> UpdateStatus {
        UpdateStatus { version: None, downloaded: 0, total: None, error_code: None, ..self.status.clone() }
    }
}

/// Debug builds only: `KR_UPDATE_ENDPOINT` and `KR_UPDATE_PUBKEY` replace the manifest
/// URL and the public key of tauri.conf.json, to test the flow against a local server.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DevOverrides {
    pub endpoint: Option<String>,
    pub pubkey: Option<String>,
}

impl DevOverrides {
    pub fn from_env() -> Self {
        Self::read(|name| std::env::var(name).ok())
    }

    /// Always empty in release builds, which don't contain the variable names at all.
    fn read(var: impl Fn(&str) -> Option<String>) -> Self {
        #[cfg(debug_assertions)]
        {
            let get = |name: &str| var(name).map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
            Self { endpoint: get("KR_UPDATE_ENDPOINT"), pubkey: get("KR_UPDATE_PUBKEY") }
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = var;
            Self::default()
        }
    }
}

// ---------------------------------------------------------------- runtime

/// The updates of this run: shared by the schedule, the commands and the download task.
/// Cheap to clone; registered with `app.manage`.
#[derive(Clone)]
pub struct Updates(Arc<Shared>);

struct Shared {
    app: AppHandle,
    overrides: DevOverrides,
    inner: Mutex<Inner>,
    /// The last published status, for `check_for_update` to wait on.
    published: watch::Sender<UpdateStatus>,
}

struct Inner {
    machine: Machine,
    schedule: Schedule,
    /// The verified download while `ready`.
    pending: Option<(Update, Vec<u8>)>,
}

impl Updates {
    /// Starts the schedule (first check after [`FIRST_CHECK`]).
    pub fn start(app: &AppHandle) -> Self {
        let machine = Machine::new(app.package_info().version.to_string());
        let overrides = DevOverrides::from_env();
        if overrides != DevOverrides::default() {
            log::warn!("update: debug overrides in use: {overrides:?}");
        }
        let (published, _) = watch::channel(machine.status().clone());
        let updates = Self(Arc::new(Shared {
            app: app.clone(),
            overrides,
            inner: Mutex::new(Inner { machine, schedule: Schedule::default(), pending: None }),
            published,
        }));
        let schedule = updates.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(FIRST_CHECK).await;
            loop {
                if schedule.due() && schedule.begin(false) == Begin::Started {
                    schedule.run().await;
                }
                tokio::time::sleep(TICK).await;
            }
        });
        updates
    }

    pub fn status(&self) -> UpdateStatus {
        lock(&self.0.inner).machine.status().clone()
    }

    /// `check_for_update`: check now; resolves with the status once the check is over
    /// (`downloading` when a newer version was found; `ready` follows later).
    pub async fn check_now(&self) -> UpdateStatus {
        match self.begin(true) {
            Begin::Started => {
                let run = self.clone();
                tauri::async_runtime::spawn(async move { run.run().await });
            }
            Begin::Joined => {}
            Begin::Busy => return self.status(),
        }
        // Subscribed after `begin` published `checking`, so this waits for the end of this check.
        let mut rx = self.0.published.subscribe();
        match rx.wait_for(|s| s.state != UpdateState::Checking).await {
            Ok(status) => status.clone(),
            Err(_) => self.status(),
        }
    }

    /// `install_update`. macOS: resolves, then the app restarts. Windows: the process ends
    /// inside the plugin before this returns.
    pub async fn install(&self, session_active: bool) -> Result<(), UpdateErrorCode> {
        let exe_installable = std::env::current_exe().is_ok_and(|exe| installable(&exe));
        let pending = self.change(|inner| {
            inner.machine.begin_install(session_active, exe_installable).map(|()| inner.pending.take())
        });
        let pending = match pending {
            Ok(pending) => pending,
            Err(code) => {
                log::info!("update: install refused ({})", code.as_str());
                return Err(code);
            }
        };
        let Some((update, bytes)) = pending else {
            log::error!("update: ready without a download");
            self.change(|inner| inner.machine.install_failed());
            return Err(UpdateErrorCode::Failed);
        };
        log::info!("update: installing {}", update.version);
        // Blocking work (unpacking, the macOS password prompt waits on the main thread).
        let installed = tauri::async_runtime::spawn_blocking(move || update.install(bytes)).await;
        match installed {
            Ok(Ok(())) => {
                log::info!("update: installed; restarting");
                self.0.app.request_restart();
                Ok(())
            }
            Ok(Err(e)) => self.install_error(&e),
            Err(e) => self.install_error(&e),
        }
    }

    fn install_error(&self, e: &dyn std::fmt::Display) -> Result<(), UpdateErrorCode> {
        log::error!("update: install failed: {e}");
        // On Windows the plugin hid the window before starting the setup.
        crate::events::show_window(&self.0.app);
        self.change(|inner| inner.machine.install_failed());
        Err(UpdateErrorCode::Failed)
    }

    /// `open_release_notes`: the page of the downloaded version, else of this one.
    pub fn release_notes_url(&self) -> Option<String> {
        let status = self.status();
        release_notes_url(status.version.as_deref(), &status.current_version)
    }

    fn due(&self) -> bool {
        lock(&self.0.inner).schedule.due(now_ms())
    }

    fn begin(&self, manual: bool) -> Begin {
        self.change(|inner| {
            inner.schedule.ran(now_ms());
            let begin = inner.machine.begin_check(manual);
            if begin == Begin::Started {
                log::info!("update: checking ({})", if manual { "asked by the user" } else { "automatic" });
            }
            begin
        })
    }

    /// One check, and the download when it finds a newer version.
    async fn run(&self) {
        let found = match self.updater() {
            Ok(updater) => updater.check().await,
            Err(e) => Err(e),
        };
        let update = match found {
            Ok(Some(update)) => update,
            Ok(None) => {
                log::info!("update: up to date");
                self.change(|inner| inner.machine.checked(Ok(None), now_ms()));
                return;
            }
            Err(e) => {
                let code = error_code(&e);
                log::warn!("update: check failed ({}): {e}", code.as_str());
                self.change(|inner| inner.machine.checked(Err(code), now_ms()));
                return;
            }
        };
        log::info!("update: {} available, downloading {}", update.version, update.download_url);
        let version = update.version.clone();
        self.change(|inner| inner.machine.checked(Ok(Some(version)), now_ms()));

        let mut throttle = Throttle::new(PROGRESS_EVERY, Instant::now());
        let downloaded = update
            .download(
                |chunk, total| {
                    let publish = throttle.due(Instant::now());
                    self.progress(chunk, total, publish);
                },
                || {},
            )
            .await;
        match downloaded {
            Ok(bytes) => {
                log::info!("update: {} downloaded ({} bytes), signature verified: ready", update.version, bytes.len());
                self.change(|inner| {
                    inner.machine.downloaded(Ok(()));
                    if inner.machine.status().state == UpdateState::Ready {
                        inner.pending = Some((update, bytes));
                    }
                });
            }
            Err(e) => {
                let code = error_code(&e);
                log::warn!("update: download of {} refused or failed ({}): {e}", update.version, code.as_str());
                self.change(|inner| inner.machine.downloaded(Err(code)));
            }
        }
    }

    /// An updater from the plugin's configuration, with this app's version rule, timeouts
    /// and (debug builds) the overrides.
    fn updater(&self) -> tauri_plugin_updater::Result<tauri_plugin_updater::Updater> {
        let mut builder = self
            .0
            .app
            .updater_builder()
            .version_comparator(|current, release| is_newer(&current, &release.version))
            .timeout(CHECK_TIMEOUT)
            .configure_client(|client| client.connect_timeout(CONNECT_TIMEOUT).read_timeout(READ_TIMEOUT));
        if let Some(endpoint) = &self.0.overrides.endpoint {
            builder = builder.endpoints(vec![endpoint.parse::<tauri::Url>()?])?;
        }
        if let Some(pubkey) = &self.0.overrides.pubkey {
            builder = builder.pubkey(pubkey.clone());
        }
        builder.build()
    }

    fn progress(&self, chunk: usize, total: Option<u64>, publish: bool) {
        let mut inner = lock(&self.0.inner);
        inner.machine.progress(chunk, total);
        if publish {
            self.publish(inner.machine.status().clone());
        }
    }

    /// Change the state and publish the status if it changed. The lock is held while
    /// publishing, so events go out in the order of the changes.
    fn change<T>(&self, f: impl FnOnce(&mut Inner) -> T) -> T {
        let mut inner = lock(&self.0.inner);
        let before = inner.machine.status().clone();
        let out = f(&mut inner);
        if *inner.machine.status() != before {
            let after = inner.machine.status();
            if after.state != before.state || after.error_code != before.error_code {
                log::info!("update: state {:?} -> {:?} (error {:?})", before.state, after.state, after.error_code);
            }
            if after.state != UpdateState::Ready {
                inner.pending = None;
            }
            self.publish(inner.machine.status().clone());
        }
        out
    }

    fn publish(&self, status: UpdateStatus) {
        self.0.published.send_replace(status.clone());
        emit(&self.0.app, event::UPDATE_STATUS, status);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kr_session::{PeerId, Role};

    const AT: u64 = 1_765_440_000_000;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn newer_versions() {
        assert!(is_newer(&v("0.1.5"), &v("0.1.6")));
        assert!(is_newer(&v("0.1.9"), &v("0.1.10")), "numeric, not text, comparison");
        assert!(is_newer(&v("0.1.5"), &v("0.2.0")));
        assert!(is_newer(&v("0.9.9"), &v("1.0.0")));
        assert!(!is_newer(&v("0.1.5"), &v("0.1.5")));
        assert!(!is_newer(&v("0.1.5"), &v("0.1.4")), "never a downgrade");
        assert!(!is_newer(&v("0.2.0"), &v("0.1.99")));
        // pre-releases sort before their release
        assert!(is_newer(&v("0.1.5"), &v("0.1.6-rc.1")));
        assert!(!is_newer(&v("0.1.6"), &v("0.1.6-rc.1")));
        assert!(is_newer(&v("0.1.6-rc.1"), &v("0.1.6")));
        assert!(is_newer(&v("0.1.6-rc.1"), &v("0.1.6-rc.2")));
        // build metadata is not a version
        assert!(!is_newer(&v("0.1.5"), &v("0.1.5+mac")));
        assert!(!is_newer(&v("0.1.5+b2"), &v("0.1.5+b1")));
        assert!(is_newer(&v("0.1.5+b9"), &v("0.1.6+b1")));
    }

    #[test]
    fn release_notes_link_is_built_from_the_version_only() {
        let page = |version: Option<&str>, current: &str| release_notes_url(version, current);
        assert_eq!(
            page(Some("0.1.6"), "0.1.5").as_deref(),
            Some("https://github.com/koompi/koompi-remote/releases/tag/v0.1.6")
        );
        assert_eq!(
            page(None, "0.1.5").as_deref(),
            Some("https://github.com/koompi/koompi-remote/releases/tag/v0.1.5")
        );
        assert_eq!(
            page(Some(" 1.0.0-rc.1 "), "0.1.5").as_deref(),
            Some("https://github.com/koompi/koompi-remote/releases/tag/v1.0.0-rc.1")
        );
        // anything that is not a version never reaches the URL
        for junk in ["0.1.6/../../evil", "v0.1.6", "0.1.6?x=1", "https://evil.example", ""] {
            assert_eq!(
                page(Some(junk), "0.1.5").as_deref(),
                Some("https://github.com/koompi/koompi-remote/releases/tag/v0.1.5"),
                "{junk:?}"
            );
        }
        assert_eq!(page(Some("x"), "dev"), None);
    }

    fn session(role: Role, state: SessionState) -> SessionSnapshot {
        SessionSnapshot {
            id: "s".into(),
            role,
            peer_id: PeerId::new(731_554_208).unwrap(),
            peer_name: None,
            peer_os: None,
            state,
            reason: None,
            reason_code: None,
            attempts_left: None,
            peer_key: None,
            peer_fingerprint: None,
            granted: None,
            started_ms: 1,
        }
    }

    #[test]
    fn connected_sessions_block_installing() {
        assert!(!any_session_connected(&[]));
        let others: Vec<SessionSnapshot> = [
            SessionState::Closed,
            SessionState::Failed,
            SessionState::Connecting,
            SessionState::Authenticating,
            SessionState::AwaitingAccept,
        ]
        .into_iter()
        .flat_map(|state| [session(Role::Viewer, state), session(Role::Host, state)])
        .collect();
        assert!(!any_session_connected(&others), "only a connected session counts");
        for role in [Role::Viewer, Role::Host] {
            let mut list = others.clone();
            list.push(session(role, SessionState::Connected));
            assert!(any_session_connected(&list), "{role:?}");
        }
    }

    #[test]
    fn install_is_refused_with_the_bare_codes() {
        let mut ready = Machine::new("0.1.5");
        ready.begin_check(false);
        ready.checked(Ok(Some("0.1.6".into())), AT);
        ready.downloaded(Ok(()));
        // a connected session: "session_active", even when the build couldn't install anyway
        for installable in [true, false] {
            let mut m = ready.clone();
            let refused = m.begin_install(true, installable).unwrap_err();
            assert_eq!(refused.as_str(), "session_active");
            assert_eq!(*m.status(), *ready.status(), "nothing changes");
        }
        // otherwise "failed": a build that cannot be replaced, or nothing ready
        let mut m = ready.clone();
        assert_eq!(m.begin_install(false, false).unwrap_err().as_str(), "failed");
        assert_eq!(*m.status(), *ready.status());
        let mut idle = Machine::new("0.1.5");
        assert_eq!(idle.begin_install(true, true).unwrap_err().as_str(), "failed");
        assert_eq!(idle.begin_install(false, true).unwrap_err().as_str(), "failed");
    }

    #[test]
    fn only_an_installed_mac_app_can_be_replaced() {
        assert!(in_app_bundle(Path::new("/Applications/KOOMPI Remote.app/Contents/MacOS/koompi-remote")));
        assert!(in_app_bundle(Path::new("/Users/dara/Applications/KOOMPI Remote.app/Contents/MacOS/koompi-remote")));
        // a build folder would be swapped for the new bundle
        assert!(!in_app_bundle(Path::new("/src/koompi-remote/target/debug/koompi-remote")));
        assert!(!in_app_bundle(Path::new("/src/target/release/bundle/Contents/MacOS/koompi-remote")));
        assert!(!in_app_bundle(Path::new("/x/KOOMPI Remote.app/Contents/Resources/koompi-remote")));
        assert!(!in_app_bundle(Path::new("koompi-remote")));
        if cfg!(target_os = "macos") {
            assert!(!installable(Path::new("/src/target/debug/koompi-remote")));
            assert!(installable(Path::new("/Applications/KOOMPI Remote.app/Contents/MacOS/koompi-remote")));
        } else if cfg!(windows) {
            assert!(installable(Path::new(r"C:\src\target\debug\koompi-remote.exe")));
        } else {
            assert!(!installable(Path::new("/usr/bin/koompi-remote")));
        }
    }

    #[test]
    fn only_the_appimage_it_runs_from_can_be_replaced() {
        let exe = Path::new("/tmp/.mount_KOOMPIabc/usr/bin/koompi-remote");
        let (file, dir) = (Path::new("/home/dara/Apps/KOOMPI.AppImage"), Path::new("/tmp/.mount_KOOMPIabc"));
        // is_absolute() reads these as Windows paths there, where this isn't used
        assert_eq!(in_appimage(exe, Some(file), Some(dir)), !cfg!(windows));
        // the .deb, and the .deb started from another program's AppImage
        assert!(!in_appimage(Path::new("/usr/bin/koompi-remote"), None, None));
        assert!(!in_appimage(Path::new("/usr/bin/koompi-remote"), Some(file), Some(dir)));
        assert!(!in_appimage(exe, None, Some(dir)));
    }

    #[test]
    fn signature_errors_are_bad_signature_and_the_rest_failed() {
        use tauri_plugin_updater::Error as E;
        for e in [
            E::SignatureUtf8("x".into()),
            E::SignedVersionMismatch { signed: "0.1.5".into(), announced: "9.9.9".into() },
            E::MissingSignedVersion,
        ] {
            assert_eq!(error_code(&e), UpdateErrorCode::BadSignature, "{e}");
        }
        for e in [
            E::ReleaseNotFound,
            E::EmptyEndpoints,
            E::TargetsNotFound(vec!["darwin-aarch64-app".into(), "darwin-aarch64".into()]),
            E::Network("Download request failed with status: 404 Not Found".into()),
            E::Io(std::io::Error::other("disk full")),
            E::InvalidUpdaterFormat,
        ] {
            assert_eq!(error_code(&e), UpdateErrorCode::Failed, "{e}");
        }
    }

    /// An HTTP server on 127.0.0.1 that writes `reply` to every connection, then closes
    /// it, or with `hang` keeps it open without writing anything more.
    async fn server(reply: &'static str, hang: bool) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/latest.json", listener.local_addr().unwrap());
        tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            while let Ok((mut socket, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut buf = [0u8; 1024];
                    let _ = socket.read(&mut buf).await;
                    let _ = socket.write_all(reply.as_bytes()).await;
                    if hang {
                        tokio::time::sleep(Duration::from_secs(30)).await;
                    }
                });
            }
        });
        url
    }

    /// A client like the plugin's: the TLS provider it installs before each request, and
    /// the read timeout of [`Updates::updater`] (shortened).
    fn client() -> reqwest::Client {
        #[allow(deprecated)] // the provider the plugin itself installs (rustls 0.23.48 deprecates it)
        let _ = rustls::crypto::ring::default_provider().install_default();
        reqwest::Client::builder().read_timeout(Duration::from_millis(300)).build().unwrap()
    }

    /// Reads the body chunk by chunk, as the plugin's download does.
    async fn read_body(url: &str) -> reqwest::Error {
        let mut response = client().get(url).send().await.unwrap();
        loop {
            match response.chunk().await {
                Ok(Some(_)) => continue,
                Ok(None) => panic!("the body was complete"),
                Err(e) => return e,
            }
        }
    }

    #[tokio::test]
    async fn network_trouble_is_offline() {
        use tauri_plugin_updater::Error as E;
        let offline = |e: reqwest::Error| error_code(&E::Reqwest(e)) == UpdateErrorCode::Offline;
        // connection refused: a port nobody listens on any more
        let closed = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}/latest.json", listener.local_addr().unwrap())
        };
        assert!(offline(client().get(&closed).send().await.unwrap_err()), "refused");
        // a server that accepts and never answers
        let silent = server("", true).await;
        assert!(offline(client().get(&silent).send().await.unwrap_err()), "no answer");
        // the connection drops in the middle of the body (reqwest calls this a decode error)
        let cut = server("HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\npartial", false).await;
        let e = read_body(&cut).await;
        assert!(e.is_decode() && !e.is_body(), "{e:?}");
        assert!(offline(e), "cut off");
        let e = client().get(&cut).send().await.unwrap().bytes().await.unwrap_err();
        assert!(offline(e), "cut off, whole body");
        let e = client().get(&cut).send().await.unwrap().json::<serde_json::Value>().await.unwrap_err();
        assert!(offline(e), "cut off, manifest");
        // the body stalls half way: the read timeout
        let stalled = server("HTTP/1.1 200 OK\r\nContent-Length: 1000\r\n\r\nslow", true).await;
        assert!(offline(read_body(&stalled).await), "stalled");
    }

    #[tokio::test]
    async fn a_manifest_that_is_not_json_is_failed_not_offline() {
        let html = server("HTTP/1.1 200 OK\r\nContent-Length: 15\r\n\r\n<html>hi</html>", false).await;
        let response = client().get(&html).send().await.unwrap();
        let decode = response.json::<serde_json::Value>().await.unwrap_err();
        assert!(decode.is_decode());
        assert_eq!(error_code(&tauri_plugin_updater::Error::Reqwest(decode)), UpdateErrorCode::Failed);
    }

    #[test]
    fn progress_events_are_throttled_to_about_four_per_second() {
        let start = Instant::now();
        let mut throttle = Throttle::new(PROGRESS_EVERY, start);
        let ms = |n: u64| start + Duration::from_millis(n);
        // the `downloading` event itself just went out
        assert!(!throttle.due(ms(0)));
        assert!(!throttle.due(ms(100)));
        assert!(!throttle.due(ms(249)));
        assert!(throttle.due(ms(250)));
        assert!(!throttle.due(ms(400)));
        assert!(throttle.due(ms(520)));
        // 10 s of chunks every 10 ms: about 4 events per second
        let mut throttle = Throttle::new(PROGRESS_EVERY, start);
        let events = (1..=1000).filter(|n| throttle.due(ms(n * 10))).count();
        assert_eq!(events, 40);
    }

    #[test]
    fn schedule_by_the_wall_clock() {
        let hour = 60 * 60 * 1000;
        let mut schedule = Schedule::default();
        assert!(schedule.due(AT), "before the first check");
        schedule.ran(AT);
        assert!(!schedule.due(AT + 1));
        assert!(!schedule.due(AT + 6 * hour - 1));
        assert!(schedule.due(AT + 6 * hour));
        assert!(schedule.due(AT + 40 * hour), "after a night asleep");
        assert!(schedule.due(AT - 1), "the clock was set back");
        assert_eq!(CHECK_EVERY, Duration::from_secs(6 * 60 * 60));
        assert_eq!(FIRST_CHECK, Duration::from_secs(10));
    }

    fn state(m: &Machine) -> UpdateState {
        m.status().state
    }

    #[test]
    fn machine_check_download_ready_install() {
        let mut m = Machine::new("0.1.5");
        assert_eq!(state(&m), UpdateState::Idle);
        assert_eq!(m.status().current_version, "0.1.5");
        assert_eq!(m.status().checked_at, None);

        assert_eq!(m.begin_check(false), Begin::Started);
        assert_eq!(state(&m), UpdateState::Checking);
        // a second check joins the running one
        assert_eq!(m.begin_check(false), Begin::Joined);

        m.checked(Ok(Some("0.1.6".into())), AT);
        let s = m.status().clone();
        assert_eq!(s.state, UpdateState::Downloading);
        assert_eq!(s.version.as_deref(), Some("0.1.6"));
        assert_eq!((s.downloaded, s.total, s.checked_at), (0, None, Some(AT)));
        assert_eq!(m.begin_check(true), Begin::Busy, "no check while downloading");

        m.progress(1_000, Some(3_000));
        m.progress(1_500, None);
        assert_eq!((m.status().downloaded, m.status().total), (2_500, Some(3_000)));
        m.progress(500, Some(3_000));
        m.downloaded(Ok(()));
        let s = m.status().clone();
        assert_eq!(s.state, UpdateState::Ready);
        assert_eq!(s.version.as_deref(), Some("0.1.6"));
        assert_eq!((s.downloaded, s.total, s.error_code), (3_000, Some(3_000), None));
        assert_eq!(m.begin_check(true), Begin::Busy, "no check while ready");
        m.progress(5, None);
        assert_eq!(m.status().downloaded, 3_000, "progress only counts while downloading");

        assert_eq!(m.begin_install(true, true), Err(UpdateErrorCode::SessionActive));
        assert_eq!(state(&m), UpdateState::Ready, "a refusal leaves the update ready");
        assert_eq!(m.begin_install(false, false), Err(UpdateErrorCode::Failed));
        assert_eq!(state(&m), UpdateState::Ready);
        assert_eq!(m.begin_install(false, true), Ok(()));
        assert_eq!(state(&m), UpdateState::Installing);
        assert_eq!(m.status().version.as_deref(), Some("0.1.6"));
        assert_eq!(m.begin_check(false), Begin::Busy);
        assert_eq!(m.begin_install(false, true), Err(UpdateErrorCode::Failed), "only from ready");

        // the installer could not start: error / failed, the version still named
        m.install_failed();
        let s = m.status().clone();
        assert_eq!(s.state, UpdateState::Error);
        assert_eq!(s.error_code, Some(UpdateErrorCode::Failed));
        assert_eq!(s.version.as_deref(), Some("0.1.6"));
        assert_eq!((s.downloaded, s.total, s.checked_at), (0, None, Some(AT)));
        // the next check starts over and downloads again
        assert_eq!(m.begin_check(false), Begin::Started);
        assert_eq!((m.status().error_code, m.status().version.as_deref()), (None, None));
        m.checked(Ok(Some("0.1.6".into())), AT + 1);
        assert_eq!(state(&m), UpdateState::Downloading);
    }

    #[test]
    fn install_needs_a_ready_update() {
        let mut m = Machine::new("0.1.5");
        assert_eq!(m.begin_install(false, true), Err(UpdateErrorCode::Failed));
        assert_eq!(state(&m), UpdateState::Idle);
        m.install_failed();
        assert_eq!(state(&m), UpdateState::Idle, "nothing was installing");
    }

    #[test]
    fn up_to_date() {
        let mut m = Machine::new("0.1.5");
        m.begin_check(true);
        m.checked(Ok(None), AT);
        let s = m.status().clone();
        assert_eq!((s.state, s.version, s.error_code, s.checked_at), (UpdateState::UpToDate, None, None, Some(AT)));
        assert_eq!(m.begin_check(false), Begin::Started);
        assert_eq!(m.status().checked_at, Some(AT), "checkedAt is the last finished check");
    }

    #[test]
    fn automatic_checks_offline_are_quiet() {
        let mut m = Machine::new("0.1.5");
        m.begin_check(false);
        m.checked(Err(UpdateErrorCode::Offline), AT);
        assert_eq!(*m.status(), Machine::new("0.1.5").status().clone(), "back to idle");

        m.begin_check(false);
        m.checked(Ok(None), AT);
        let up_to_date = m.status().clone();
        m.begin_check(false);
        m.checked(Err(UpdateErrorCode::Offline), AT + 10);
        assert_eq!(*m.status(), up_to_date, "back to up_to_date with its checkedAt");

        // a download that loses the network goes back too; its check did succeed, so
        // checkedAt is that check's
        m.begin_check(false);
        m.checked(Ok(Some("0.1.6".into())), AT + 20);
        m.progress(10, Some(100));
        m.downloaded(Err(UpdateErrorCode::Offline));
        assert_eq!(*m.status(), UpdateStatus { checked_at: Some(AT + 20), ..up_to_date.clone() });

        // from an earlier error: back to the last status without one
        m.begin_check(false);
        m.checked(Err(UpdateErrorCode::Failed), AT + 30);
        assert_eq!(state(&m), UpdateState::Error);
        m.begin_check(false);
        m.checked(Err(UpdateErrorCode::Offline), AT + 40);
        assert_eq!(*m.status(), UpdateStatus { checked_at: Some(AT + 20), ..up_to_date });
    }

    #[test]
    fn checked_at_changes_only_when_a_check_succeeds() {
        let mut m = Machine::new("0.1.5");
        for (manual, code) in [(true, UpdateErrorCode::Offline), (false, UpdateErrorCode::Failed)] {
            m.begin_check(manual);
            m.checked(Err(code), AT);
            assert_eq!(m.status().checked_at, None, "{code:?}");
        }
        m.begin_check(false);
        m.checked(Ok(None), AT + 1);
        assert_eq!(m.status().checked_at, Some(AT + 1), "up_to_date");
        for (manual, code) in [
            (true, UpdateErrorCode::Offline),
            (false, UpdateErrorCode::Offline),
            (false, UpdateErrorCode::Failed),
            (true, UpdateErrorCode::Failed),
        ] {
            m.begin_check(manual);
            assert_eq!(m.status().checked_at, Some(AT + 1), "while checking");
            m.checked(Err(code), AT + 2);
            assert_eq!(m.status().checked_at, Some(AT + 1), "{manual} {code:?}");
        }
        m.begin_check(false);
        m.checked(Ok(Some("0.1.6".into())), AT + 3);
        assert_eq!(m.status().checked_at, Some(AT + 3), "a newer version found");
        m.downloaded(Err(UpdateErrorCode::BadSignature));
        assert_eq!(m.status().checked_at, Some(AT + 3), "the download failing is not a check");
    }

    #[test]
    fn checks_the_user_asked_for_report_offline() {
        let mut m = Machine::new("0.1.5");
        m.begin_check(true);
        m.checked(Err(UpdateErrorCode::Offline), AT);
        let s = m.status().clone();
        assert_eq!((s.state, s.error_code, s.version), (UpdateState::Error, Some(UpdateErrorCode::Offline), None));
        assert_eq!(s.checked_at, None, "a failed check is not a check time");

        // joining an automatic check makes it the user's
        let mut m = Machine::new("0.1.5");
        assert_eq!(m.begin_check(false), Begin::Started);
        assert_eq!(m.begin_check(true), Begin::Joined);
        m.checked(Err(UpdateErrorCode::Offline), AT);
        assert_eq!(m.status().error_code, Some(UpdateErrorCode::Offline));

        // and so does asking while it downloads
        let mut m = Machine::new("0.1.5");
        m.begin_check(false);
        m.checked(Ok(Some("0.1.6".into())), AT);
        assert_eq!(m.begin_check(true), Begin::Busy);
        m.downloaded(Err(UpdateErrorCode::Offline));
        assert_eq!(m.status().error_code, Some(UpdateErrorCode::Offline));

        // the next automatic check is quiet again
        m.begin_check(false);
        m.checked(Err(UpdateErrorCode::Offline), AT + 1);
        assert_eq!(state(&m), UpdateState::Idle);
    }

    #[test]
    fn other_errors_are_reported_even_when_automatic() {
        let mut m = Machine::new("0.1.5");
        m.begin_check(false);
        m.checked(Err(UpdateErrorCode::Failed), AT);
        assert_eq!(m.status().error_code, Some(UpdateErrorCode::Failed));
        assert_eq!(state(&m), UpdateState::Error);

        m.begin_check(false);
        m.checked(Ok(Some("0.1.6".into())), AT + 1);
        m.progress(100, Some(100));
        m.downloaded(Err(UpdateErrorCode::BadSignature));
        let s = m.status().clone();
        assert_eq!(s.state, UpdateState::Error);
        assert_eq!(s.error_code, Some(UpdateErrorCode::BadSignature));
        assert_eq!((s.version, s.downloaded, s.total), (None, 0, None));
        assert_eq!(s.checked_at, Some(AT + 1), "checkedAt stays the check's");
    }

    #[test]
    fn late_reports_are_ignored() {
        let mut m = Machine::new("0.1.5");
        m.checked(Ok(Some("0.1.6".into())), AT);
        m.downloaded(Ok(()));
        assert_eq!(state(&m), UpdateState::Idle);
    }

    #[test]
    fn dev_overrides_are_read_in_debug_builds_only() {
        let read = DevOverrides::read(|name| Some(format!(" {name} value ")));
        #[cfg(debug_assertions)]
        assert_eq!(
            read,
            DevOverrides {
                endpoint: Some("KR_UPDATE_ENDPOINT value".into()),
                pubkey: Some("KR_UPDATE_PUBKEY value".into()),
            }
        );
        #[cfg(not(debug_assertions))]
        assert_eq!(read, DevOverrides::default());
        assert_eq!(DevOverrides::read(|_| Some("  ".into())), DevOverrides::default());
        assert_eq!(DevOverrides::read(|_| None), DevOverrides::default());
    }

    #[test]
    fn the_config_points_at_the_manifest_with_passive_windows_installs() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json is JSON");
        let updater = &conf["plugins"]["updater"];
        // KOOMPI's admin first (it can pause a release), then the file on GitHub, which
        // 0.1.5 and older installs read alone
        assert_eq!(
            updater["endpoints"],
            serde_json::json!([
                "https://dash.lab.koompi.com/api/public/remote/latest.json",
                "https://raw.githubusercontent.com/koompi/koompi-remote/main/updates/latest.json"
            ])
        );
        assert_eq!(updater["windows"]["installMode"], "passive");
        assert_eq!(updater["requireSignedVersion"], true);
        // the KOOMPI Remote updater key itself (a `.pub` file's contents), not a placeholder
        use base64::Engine as _;
        let pubkey = updater["pubkey"].as_str().expect("pubkey is set");
        let decoded = base64::engine::general_purpose::STANDARD.decode(pubkey).expect("pubkey is base64");
        let text = String::from_utf8(decoded).expect("pubkey is text");
        assert!(text.starts_with("untrusted comment: minisign public key: "), "{text}");
        assert_eq!(text.lines().count(), 2);
        assert_eq!(conf["bundle"]["createUpdaterArtifacts"], true);
        // the web view gets no updater permission (§5.5: used from Rust only)
        let caps = include_str!("../capabilities/default.json");
        assert!(!caps.contains("updater"), "no updater permission for the web view");
    }
}
