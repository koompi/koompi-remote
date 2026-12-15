//! Anonymous usage counts (docs/ARCHITECTURE.md §5.6): how many installs are active, which
//! versions and systems they run, how much they are used and why outgoing connections fail.
//! Sent from Rust only, about once a week, to KOOMPI's admin (the onelab repository).
//!
//! * **What**: per local calendar day, whole minutes the app ran, sessions hosted / viewed
//!   and their minutes, how many went through the relay, and failed outgoing attempts by
//!   their [`ReasonCode`]. Plus a random install id ([`new_install_id`], used for nothing
//!   else), the app version, `windows` / `macos` / `linux` and the UI language. Never peer
//!   IDs, names, keys, addresses, file names, anything typed, or a time finer than a day.
//! * **Where**: [`DESTINATION`], fixed at compile time. Release builds send to
//!   [`DEFAULT_URL`]; development builds (`debug_assertions`) count nothing and send nothing
//!   unless `KR_USAGE_URL` was set when they were built (to try a local admin). An empty
//!   `KR_USAGE_URL` turns counting off in any build.
//! * **Counting**: the event pump hands every session snapshot to [`Usage::session_updated`]
//!   (a session counts once it is connected, on the day it connected, its minutes go to that
//!   day; a viewer session that ends `failed` before it connected is a failed attempt), the
//!   connect paths report attempts refused before a session exists
//!   ([`Usage::connect_failed`]), and a one-minute ticker adds the app's running minutes.
//!   Pending days live in `usage.json` in the data dir (atomic writes), at most
//!   [`KEEP_DAYS`] finished days plus today.
//! * **Sending**: [`FIRST_SEND_AFTER`] after start at the earliest, when [`SEND_EVERY_DAYS`]
//!   have passed since the last report (or since the first counted day) and a finished day
//!   is waiting ([`due`], [`build_report`]). After a failure, no other attempt that local
//!   day. `204` (any 2xx) drops the sent days, `400` drops them too (logged, so a bad report
//!   never loops), `429` / `5xx` / no answer keep them ([`answer`], [`settle`]).
//! * **Off**: the Settings switch (`usageCounts`, on by default). Turning it off stops
//!   counting and sending at once and deletes `usage.json`, install id included, so turning
//!   it on again starts a new install id.
//! * **Problem reports** (problems.rs, ARCHITECTURE §5.7) read the last [`RECENT_DAYS`] days
//!   of failure reasons and session counts from here ([`Usage::recent`]). So that a report
//!   sent this week doesn't empty them, the failure reasons and session counts of sent days
//!   stay in `usage.json` for those days ([`Pending::sent`]); nothing else of a sent day does.
//!
//! The decisions are plain functions over [`Pending`], tested without a network or Tauri;
//! [`Usage`] holds the state and [`spawn`] runs the ticker and the sending.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use chrono::{Days, Local, NaiveDate, Utc};
use kr_session::{ReasonCode, Role, SessionError, SessionId, SessionSnapshot, SessionState};
use serde::{Deserialize, Serialize};

use crate::dto::{Language, UsagePreview};
use crate::state::AppState;
use crate::store::{lock, now_ms, write_atomic};

/// Where release builds send reports: KOOMPI's admin (the onelab repository).
pub const DEFAULT_URL: &str = "https://dash.lab.koompi.com/api/public/remote/usage";
/// Where this build sends reports, if anywhere (see [`destination`]).
pub const DESTINATION: Option<&str> = destination(option_env!("KR_USAGE_URL"), cfg!(debug_assertions));
/// The report's `os`: only these three systems send.
pub const OS: Option<&str> = if cfg!(target_os = "windows") {
    Some("windows")
} else if cfg!(target_os = "macos") {
    Some("macos")
} else if cfg!(target_os = "linux") {
    Some("linux")
} else {
    None
};
/// The report's `schema`.
pub const SCHEMA: u32 = 1;
/// Finished days kept besides today. The admin takes days up to 35 days old; the local date
/// can be a day behind UTC, so 34 local days are at most 35 in UTC.
pub const KEEP_DAYS: u64 = 34;
/// Largest request body.
pub const MAX_BODY: usize = 16 * 1024;
/// A report goes out when this many days have passed since the last one.
pub const SEND_EVERY_DAYS: i64 = 7;
/// No report before this long after start (never while the app is being set up).
pub const FIRST_SEND_AFTER: Duration = Duration::from_secs(5 * 60);
/// The ticker: one app minute per tick.
pub const TICK: Duration = Duration::from_secs(60);
/// Longest a report request may take, connection included.
pub const SEND_TIMEOUT: Duration = Duration::from_secs(10);
/// Ticks between saves when only minutes changed (sessions and failures save at once).
const SAVE_EVERY_TICKS: u32 = 5;
/// Longest one step may add to a session's minutes; more means the computer slept.
const MAX_STEP: Duration = Duration::from_secs(120);
/// A `Retry-After` longer than this is shortened to it.
const MAX_RETRY_AFTER_SECS: u64 = 7 * 24 * 60 * 60;
/// Reports in one go (a stored report that left days out for size sends the rest at once).
const MAX_REPORTS_IN_A_ROW: usize = 4;
/// Days of failure reasons and session counts a problem report shows ([`Usage::recent`]),
/// today included.
pub const RECENT_DAYS: u64 = 7;
/// Contract limits.
const MAX_COUNT: u32 = 1_000_000;
const MAX_APP_MINUTES: u32 = 1_440;
const MAX_SESSION_MINUTES: u64 = 14_400;
const MAX_FAILED_KEYS: usize = 16;
const MAX_FAILED_COUNT: u32 = 10_000;
const MAX_CODE_LEN: usize = 32;

/// The destination for a build: `KR_USAGE_URL` from the build environment when it was set
/// (empty = never send), else [`DEFAULT_URL`] for release builds and nothing for debug ones.
pub const fn destination(build_env: Option<&'static str>, debug_build: bool) -> Option<&'static str> {
    match build_env {
        Some(url) if url.is_empty() => None,
        Some(url) => Some(url),
        None if debug_build => None,
        None => Some(DEFAULT_URL),
    }
}

// ---------------------------------------------------------------- pending counts

/// One local day's counts as `usage.json` keeps them (seconds, not minutes, so short
/// sessions add up).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DayCounts {
    pub app_minutes: u32,
    pub hosted: u32,
    pub hosted_seconds: u64,
    pub viewed: u32,
    pub viewed_seconds: u64,
    pub relayed: u32,
    /// Failed outgoing attempts by reason code.
    pub failed: BTreeMap<String, u32>,
}

impl DayCounts {
    fn count_failure(&mut self, code: &str) {
        let n = self.failed.entry(code.to_string()).or_default();
        *n = n.saturating_add(1);
    }
}

/// `usage.json`: what has been counted and not sent yet.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Pending {
    /// 32 lowercase hex digits from the OS's CSPRNG ([`new_install_id`]); empty until the
    /// first count. Used for nothing but these reports.
    pub install: String,
    /// The weekly schedule counts from this day: the first counted day, then the day of the
    /// last report that settled every finished day.
    pub since: Option<NaiveDate>,
    /// From a `429`'s `Retry-After`: no report before this (ms since the epoch).
    pub not_before_ms: u64,
    /// Local calendar day → counts.
    pub days: BTreeMap<NaiveDate, DayCounts>,
    /// Days already sent (or refused), for problem reports only: their failure reasons and
    /// session counts, kept [`RECENT_DAYS`] days. Never sent again.
    pub sent: BTreeMap<NaiveDate, SentDay>,
}

/// What [`Pending::sent`] keeps of a sent day.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SentDay {
    pub failed: BTreeMap<String, u32>,
    /// Sessions both ways that connected that day.
    pub sessions: u32,
    pub relayed: u32,
}

impl Pending {
    /// Today's counts, starting the install (id, schedule) on its first count.
    fn day_mut(&mut self, today: NaiveDate) -> &mut DayCounts {
        if !is_install_id(&self.install) {
            match new_install_id() {
                Ok(id) => self.install = id,
                Err(e) => log::warn!("usage: no install id yet ({e})"),
            }
        }
        if self.since.is_none() {
            self.since = Some(today);
        }
        self.days.entry(today).or_default()
    }

    /// Session time for the day the session connected (gone if that day was dropped).
    fn add_seconds(&mut self, role: Role, day: NaiveDate, seconds: u64) {
        if let Some(counts) = self.days.get_mut(&day) {
            let total = match role {
                Role::Host => &mut counts.hosted_seconds,
                Role::Viewer => &mut counts.viewed_seconds,
            };
            *total = total.saturating_add(seconds);
        }
    }

    /// Drop days older than [`KEEP_DAYS`] or after today (the clock was set back), so at most
    /// 35 days are kept.
    pub fn prune(&mut self, today: NaiveDate) {
        let oldest = oldest_kept(today);
        self.days.retain(|day, _| *day >= oldest && *day <= today);
        let recent = first_recent(today);
        self.sent.retain(|day, _| *day >= recent && *day <= today);
        if self.since.is_some_and(|since| since > today) {
            self.since = Some(today);
        }
    }

    /// A sent (or refused) day leaves `days`; its failure reasons and session counts stay in
    /// `sent` for problem reports.
    fn take_sent(&mut self, day: NaiveDate) {
        if let Some(counts) = self.days.remove(&day) {
            let sent = SentDay {
                failed: counts.failed,
                sessions: counts.hosted.saturating_add(counts.viewed),
                relayed: counts.relayed,
            };
            self.sent.insert(day, sent);
        }
    }

    /// Repair a file from an older build or a hand edit: a malformed install id is replaced
    /// at the next count, codes the contract does not allow are dropped.
    fn repaired(mut self, today: NaiveDate) -> Self {
        if !self.install.is_empty() && !is_install_id(&self.install) {
            self.install.clear();
        }
        for counts in self.days.values_mut() {
            counts.failed.retain(|code, n| is_code(code) && *n > 0);
        }
        for counts in self.sent.values_mut() {
            counts.failed.retain(|code, n| is_code(code) && *n > 0);
        }
        self.prune(today);
        self
    }
}

/// The first day still kept on `today`.
fn oldest_kept(today: NaiveDate) -> NaiveDate {
    today.checked_sub_days(Days::new(KEEP_DAYS)).unwrap_or(NaiveDate::MIN)
}

/// The first of the [`RECENT_DAYS`] days a problem report shows on `today`.
fn first_recent(today: NaiveDate) -> NaiveDate {
    today.checked_sub_days(Days::new(RECENT_DAYS - 1)).unwrap_or(NaiveDate::MIN)
}

/// What a problem report says about this computer's connections ([`Usage::recent`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recent {
    /// The last [`RECENT_DAYS`] local days, today included: failed outgoing attempts by reason
    /// code, sessions both ways that connected, and how many of them went through the relay.
    Counted { failed: BTreeMap<String, u32>, sessions: u32, relayed: u32 },
    /// The Settings switch is off: nothing is counted.
    Off,
    /// This build counts nothing (a development build, or another operating system).
    NotCounted,
}

/// The [`RECENT_DAYS`] days up to `today` of `pending` (days waiting and days sent).
pub fn recent(pending: &Pending, today: NaiveDate) -> Recent {
    let first = first_recent(today);
    let window = |day: &&NaiveDate| **day >= first && **day <= today;
    let mut failed: BTreeMap<String, u32> = BTreeMap::new();
    let (mut sessions, mut relayed) = (0u32, 0u32);
    let mut add = |codes: &BTreeMap<String, u32>, s: u32, r: u32| {
        for (code, n) in codes.iter().filter(|(code, n)| **n > 0 && is_code(code)) {
            let total = failed.entry(code.clone()).or_default();
            *total = total.saturating_add(*n);
        }
        sessions = sessions.saturating_add(s);
        relayed = relayed.saturating_add(r);
    };
    for (_, counts) in pending.days.iter().filter(|(day, _)| window(day)) {
        add(&counts.failed, counts.hosted.saturating_add(counts.viewed), counts.relayed);
    }
    for (_, counts) in pending.sent.iter().filter(|(day, _)| window(day)) {
        add(&counts.failed, counts.sessions, counts.relayed);
    }
    Recent::Counted { failed, sessions, relayed: relayed.min(sessions) }
}

/// A new install id: 16 bytes from the OS's CSPRNG as 32 lowercase hex digits. Never
/// derived from the device key, the Remote ID or anything about the computer.
pub fn new_install_id() -> Result<String, getrandom::Error> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn is_install_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A reason code the contract allows as a `failed` key: `^[a-z_]{1,32}$`.
fn is_code(s: &str) -> bool {
    (1..=MAX_CODE_LEN).contains(&s.len()) && s.bytes().all(|b| b == b'_' || b.is_ascii_lowercase())
}

// ---------------------------------------------------------------- the report

/// The body of `POST <url>`, field for field the admin's contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    pub schema: u32,
    pub install: String,
    pub version: String,
    pub os: &'static str,
    pub language: &'static str,
    pub days: Vec<ReportDay>,
}

/// One entry of `days`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReportDay {
    /// `YYYY-MM-DD`, the computer's own date.
    pub day: String,
    pub app_minutes: u32,
    pub hosted: u32,
    pub hosted_minutes: u32,
    pub viewed: u32,
    pub viewed_minutes: u32,
    pub relayed: u32,
    /// Reason code → count, zero counts left out; `{}` when none.
    pub failed: BTreeMap<String, u32>,
}

impl ReportDay {
    /// The contract's form of a day, every value inside its limits.
    pub fn new(day: NaiveDate, counts: &DayCounts) -> Self {
        let minutes = |seconds: u64| (seconds.saturating_add(30) / 60).min(MAX_SESSION_MINUTES) as u32;
        let hosted = counts.hosted.min(MAX_COUNT);
        let viewed = counts.viewed.min(MAX_COUNT);
        let mut failed: Vec<(&String, u32)> =
            counts.failed.iter().filter(|(code, n)| **n > 0 && is_code(code)).map(|(c, n)| (c, *n)).collect();
        // The most frequent reasons when there are more than the contract takes.
        failed.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        failed.truncate(MAX_FAILED_KEYS);
        Self {
            day: day.format("%Y-%m-%d").to_string(),
            app_minutes: counts.app_minutes.min(MAX_APP_MINUTES),
            hosted,
            hosted_minutes: minutes(counts.hosted_seconds),
            viewed,
            viewed_minutes: minutes(counts.viewed_seconds),
            relayed: counts.relayed.min(hosted + viewed),
            failed: failed.into_iter().map(|(code, n)| (code.clone(), n.min(MAX_FAILED_COUNT))).collect(),
        }
    }
}

/// What the report says about this app, read when it is built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meta {
    pub version: String,
    pub os: &'static str,
    pub language: Language,
}

impl Meta {
    fn language(&self) -> &'static str {
        match self.language {
            Language::Km => "km",
            Language::En => "en",
        }
    }
}

/// Today on this computer and in UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Clock {
    pub local: NaiveDate,
    pub utc: NaiveDate,
}

impl Clock {
    pub fn now() -> Self {
        Self { local: Local::now().date_naive(), utc: Utc::now().date_naive() }
    }
}

/// A report ready to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    pub report: Report,
    /// The exact body: compact JSON, at most [`MAX_BODY`] bytes.
    pub body: Vec<u8>,
    /// The days in it, oldest first.
    pub days: Vec<NaiveDate>,
    /// Every sendable day is in it (none left out for size).
    pub complete: bool,
}

/// The report `pending` would send now: finished days (before today on this computer, and
/// before today in UTC so the admin never gets its own today), inside the kept window, not
/// `held` (a session that connected that day is still running, so its minutes still grow),
/// oldest first, as many as fit in [`MAX_BODY`]. `None` without such a day or install id.
pub fn build_report(pending: &Pending, clock: Clock, held: &BTreeSet<NaiveDate>, meta: &Meta) -> Option<Built> {
    if !is_install_id(&pending.install) {
        return None;
    }
    let oldest = oldest_kept(clock.local);
    let (mut days, mut entries): (Vec<NaiveDate>, Vec<ReportDay>) = pending
        .days
        .iter()
        .filter(|(day, _)| **day >= oldest && **day < clock.local && **day < clock.utc && !held.contains(day))
        .map(|(day, counts)| (*day, ReportDay::new(*day, counts)))
        .unzip();
    let sendable = days.len();
    while !entries.is_empty() {
        let report = Report {
            schema: SCHEMA,
            install: pending.install.clone(),
            version: meta.version.clone(),
            os: meta.os,
            language: meta.language(),
            days: entries.clone(),
        };
        let body = serde_json::to_vec(&report).ok()?;
        if body.len() <= MAX_BODY {
            return Some(Built { complete: days.len() == sendable, report, body, days });
        }
        // Too big: the newest days wait for the next report.
        entries.pop();
        days.pop();
    }
    None
}

/// Whether a report is due on `today`: [`SEND_EVERY_DAYS`] since `since`, and any
/// `Retry-After` has passed. (A report also needs a finished day: [`build_report`].)
pub fn due(pending: &Pending, today: NaiveDate, now_ms: u64) -> bool {
    now_ms >= pending.not_before_ms && pending.since.is_some_and(|since| (today - since).num_days() >= SEND_EVERY_DAYS)
}

/// What the admin's answer means for the days sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// `204` (any 2xx): stored; re-sending a day replaces it, so a retry is safe.
    Stored,
    /// `400`: the report is wrong; its `error`, for the log. The days are dropped.
    Refused(String),
    /// `429`, `5xx`, any other status or no answer: keep the days, try again later
    /// (not before `Retry-After`, when a `429` gave one in seconds).
    Later(Option<Duration>),
}

/// The meaning of an HTTP answer (`status` `None`: no answer at all).
pub fn answer(status: Option<u16>, retry_after: Option<&str>, body: &[u8]) -> Answer {
    match status {
        Some(200..=299) => Answer::Stored,
        Some(400) => Answer::Refused(refusal(body)),
        Some(429) => Answer::Later(
            retry_after
                .and_then(|v| v.trim().parse::<u64>().ok())
                .map(|secs| Duration::from_secs(secs.min(MAX_RETRY_AFTER_SECS))),
        ),
        _ => Answer::Later(None),
    }
}

/// The `error` of a `400 {"error":"…"}`, as printable ASCII for the log.
fn refusal(body: &[u8]) -> String {
    #[derive(Deserialize)]
    struct Body {
        error: String,
    }
    serde_json::from_slice::<Body>(body)
        .ok()
        .map(|b| b.error.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').take(120).collect::<String>())
        .filter(|e| !e.trim().is_empty())
        .unwrap_or_else(|| "bad_request".into())
}

/// After an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settled {
    /// Nothing more to send now.
    Done,
    /// Stored, but days were left out for size: send them now.
    More,
    /// Not sent: the days stay; no other attempt today.
    Failed,
}

/// Apply `answer` to the report's `days`: stored or refused days are dropped (refused ones
/// so a bad report never loops; their failure reasons and session counts move to
/// [`Pending::sent`]), the others kept.
pub fn settle(
    pending: &mut Pending,
    days: &[NaiveDate],
    complete: bool,
    answer: &Answer,
    today: NaiveDate,
    now_ms: u64,
) -> Settled {
    match answer {
        Answer::Stored | Answer::Refused(_) => {
            for day in days {
                pending.take_sent(*day);
            }
            pending.prune(today);
            pending.not_before_ms = 0;
            if complete || matches!(answer, Answer::Refused(_)) {
                pending.since = Some(today);
                Settled::Done
            } else {
                Settled::More
            }
        }
        Answer::Later(retry_after) => {
            if let Some(wait) = retry_after {
                pending.not_before_ms = now_ms.saturating_add(wait.as_millis() as u64);
            }
            Settled::Failed
        }
    }
}

// ---------------------------------------------------------------- runtime

/// A session seen since counting started.
#[derive(Debug, Clone, Copy)]
struct Track {
    role: Role,
    /// Set once the session connected.
    connected: Option<Connected>,
}

#[derive(Debug, Clone, Copy)]
struct Connected {
    /// The local day it connected: its minutes go there.
    day: NaiveDate,
    /// Up to here its time is already counted.
    mark: Instant,
}

impl Connected {
    /// Whole seconds since the mark, then the mark moves on by that much (the fraction waits
    /// for the next step). A gap over [`MAX_STEP`] (the computer slept) adds [`MAX_STEP`].
    fn take_seconds(&mut self, now: Instant) -> u64 {
        let elapsed = now.saturating_duration_since(self.mark);
        if elapsed > MAX_STEP {
            self.mark = now;
            return MAX_STEP.as_secs();
        }
        let seconds = elapsed.as_secs();
        self.mark += Duration::from_secs(seconds);
        seconds
    }
}

/// The report a send is waiting on.
#[derive(Debug, Clone)]
pub struct Job {
    pub url: &'static str,
    pub body: Vec<u8>,
    pub days: Vec<NaiveDate>,
    pub complete: bool,
    /// [`Inner::epoch`] when it was built.
    epoch: u64,
}

#[derive(Debug, Default)]
struct Inner {
    /// The Settings switch.
    on: bool,
    pending: Pending,
    sessions: HashMap<SessionId, Track>,
    /// Ticks since start (every [`SAVE_EVERY_TICKS`]th saves).
    ticks: u32,
    /// A report failed on this local day: no other attempt that day.
    failed_on: Option<NaiveDate>,
    /// A report is on its way.
    sending: bool,
    /// Changes with the switch, so an answer to a report sent before cannot bring deleted
    /// counts back.
    epoch: u64,
}

/// The usage counts of this run. Lives in [`crate::state::Shared`].
pub struct Usage {
    path: PathBuf,
    /// This build counts and sends ([`DESTINATION`] and [`OS`] are set).
    built: bool,
    inner: Mutex<Inner>,
}

impl Usage {
    /// `path` is `usage.json` in the data dir; `on` the Settings switch.
    pub fn open(path: PathBuf, on: bool) -> Self {
        Self::open_with(path, on, DESTINATION.is_some() && OS.is_some(), Clock::now().local)
    }

    fn open_with(path: PathBuf, on: bool, built: bool, today: NaiveDate) -> Self {
        let pending = if !on {
            // Off means no counts kept (the file goes even if a crash left it).
            remove(&path);
            Pending::default()
        } else if built {
            load(&path, today)
        } else {
            // A development build leaves the installed app's counts alone.
            Pending::default()
        };
        Self { path, built, inner: Mutex::new(Inner { on, pending, ..Inner::default() }) }
    }

    /// Whether this build ever sends (false in development builds and on other systems).
    pub fn built(&self) -> bool {
        self.built
    }

    fn counting(&self, inner: &Inner) -> bool {
        self.built && inner.on
    }

    /// The Settings switch changed. Off: nothing more is counted or sent, and the pending
    /// counts and install id are deleted at once. On: counting starts over with a new id.
    pub fn set_enabled(&self, on: bool) {
        let mut inner = lock(&self.inner);
        if inner.on == on {
            return;
        }
        let epoch = inner.epoch.wrapping_add(1);
        *inner = Inner { on, epoch, ..Inner::default() };
        if on {
            log::info!("usage counts turned on");
        } else {
            remove(&self.path);
            log::info!("usage counts turned off; pending counts deleted");
        }
    }

    /// Every `SessionUpdated` snapshot, in order (from the event pump).
    pub fn session_updated(&self, snap: &SessionSnapshot) {
        self.session_updated_at(snap, Clock::now().local, Instant::now());
    }

    fn session_updated_at(&self, snap: &SessionSnapshot, today: NaiveDate, now: Instant) {
        let mut guard = lock(&self.inner);
        if !self.counting(&guard) {
            return;
        }
        let inner = &mut *guard;
        if snap.state.is_ended() {
            let Some(track) = inner.sessions.remove(&snap.id) else { return };
            match track.connected {
                Some(mut connected) => {
                    inner.pending.add_seconds(track.role, connected.day, connected.take_seconds(now));
                }
                // An outgoing attempt that never connected and ended in failure. (Closed
                // before connecting is the user cancelling: not a failure.)
                None if track.role == Role::Viewer && snap.state == SessionState::Failed => {
                    let code = snap.reason_code.map_or("other", ReasonCode::as_str);
                    inner.pending.day_mut(today).count_failure(code);
                }
                None => return,
            }
            self.save(inner);
        } else if snap.state == SessionState::Connected {
            // Sessions that started before counting did are left out entirely.
            let Some(track) = inner.sessions.get_mut(&snap.id) else { return };
            if track.connected.is_some() {
                return;
            }
            track.connected = Some(Connected { day: today, mark: now });
            let role = track.role;
            let counts = inner.pending.day_mut(today);
            let n = match role {
                Role::Host => &mut counts.hosted,
                Role::Viewer => &mut counts.viewed,
            };
            *n = n.saturating_add(1);
            if via_relay(snap) {
                counts.relayed = counts.relayed.saturating_add(1);
            }
            self.save(inner);
        } else {
            inner.sessions.entry(snap.id.clone()).or_insert(Track { role: snap.role, connected: None });
        }
    }

    /// An outgoing attempt refused before any session existed (this device's own ID, not
    /// registered with the server).
    pub fn connect_failed(&self, code: ReasonCode) {
        self.connect_failed_at(code, Clock::now().local);
    }

    fn connect_failed_at(&self, code: ReasonCode, today: NaiveDate) {
        let mut guard = lock(&self.inner);
        if !self.counting(&guard) {
            return;
        }
        guard.pending.day_mut(today).count_failure(code.as_str());
        self.save(&mut guard);
    }

    /// One minute of the app running (the ticker). Also moves the time of connected
    /// sessions into their days, so a crash loses little.
    pub fn tick(&self) {
        self.tick_at(Clock::now().local, Instant::now());
    }

    fn tick_at(&self, today: NaiveDate, now: Instant) {
        let mut guard = lock(&self.inner);
        if !self.counting(&guard) {
            return;
        }
        let inner = &mut *guard;
        let counts = inner.pending.day_mut(today);
        counts.app_minutes = counts.app_minutes.saturating_add(1).min(MAX_APP_MINUTES);
        for track in inner.sessions.values_mut() {
            if let Some(connected) = &mut track.connected {
                inner.pending.add_seconds(track.role, connected.day, connected.take_seconds(now));
            }
        }
        inner.pending.prune(today);
        inner.ticks = inner.ticks.wrapping_add(1);
        if inner.ticks.is_multiple_of(SAVE_EVERY_TICKS) {
            self.save(inner);
        }
    }

    /// App exit: count the running sessions' time so far and save.
    pub fn shutdown(&self) {
        let mut guard = lock(&self.inner);
        if !self.counting(&guard) {
            return;
        }
        let inner = &mut *guard;
        let now = Instant::now();
        for track in inner.sessions.values_mut() {
            if let Some(connected) = &mut track.connected {
                inner.pending.add_seconds(track.role, connected.day, connected.take_seconds(now));
            }
        }
        self.save(inner);
    }

    /// Settings: the next report exactly as it would be sent, and today's counts so far.
    pub fn preview(&self, meta: &Meta) -> UsagePreview {
        self.preview_at(meta, Clock::now())
    }

    fn preview_at(&self, meta: &Meta, clock: Clock) -> UsagePreview {
        let inner = lock(&self.inner);
        let counting = self.counting(&inner);
        let report = counting
            .then(|| build_report(&inner.pending, clock, &held_days(&inner), meta))
            .flatten()
            .and_then(|built| pretty(&built.report));
        let today = counting
            .then(|| inner.pending.days.get(&clock.local))
            .flatten()
            .and_then(|counts| pretty(&ReportDay::new(clock.local, counts)));
        let destination = DESTINATION.filter(|_| self.built).map(Into::into);
        UsagePreview { sends: self.built, destination, report, today }
    }

    /// For a problem report (problems.rs): the last [`RECENT_DAYS`] days of failure reasons
    /// and session counts, or why there are none. Read whatever the switch says about
    /// sending, but nothing is counted while it is off or in a build that counts nothing.
    pub fn recent(&self) -> Recent {
        self.recent_at(Clock::now().local)
    }

    fn recent_at(&self, today: NaiveDate) -> Recent {
        let inner = lock(&self.inner);
        if !self.built {
            Recent::NotCounted
        } else if !inner.on {
            Recent::Off
        } else {
            recent(&inner.pending, today)
        }
    }

    /// The report to send now, if one is due and allowed (switch on, a release build, not
    /// already sending, no failed attempt today). The caller sends it and calls [`Self::finish`].
    pub fn take_job(&self, meta: &Meta, clock: Clock, now_ms: u64) -> Option<Job> {
        let url = DESTINATION.filter(|url| url.starts_with("https://") || url.starts_with("http://"))?;
        self.take_job_for(&mut lock(&self.inner), url, meta, clock, now_ms)
    }

    fn take_job_for(
        &self,
        inner: &mut Inner,
        url: &'static str,
        meta: &Meta,
        clock: Clock,
        now_ms: u64,
    ) -> Option<Job> {
        if !self.counting(inner)
            || inner.sending
            || inner.failed_on == Some(clock.local)
            || !due(&inner.pending, clock.local, now_ms)
        {
            return None;
        }
        let built = build_report(&inner.pending, clock, &held_days(inner), meta)?;
        inner.sending = true;
        Some(Job { url, body: built.body, days: built.days, complete: built.complete, epoch: inner.epoch })
    }

    /// The answer to `job`. Ignored if the switch changed meanwhile (the counts it was built
    /// from are gone).
    pub fn finish(&self, job: &Job, answer: &Answer, clock: Clock, now_ms: u64) -> Settled {
        let mut guard = lock(&self.inner);
        let inner = &mut *guard;
        if inner.epoch != job.epoch {
            return Settled::Done;
        }
        inner.sending = false;
        if !self.counting(inner) {
            return Settled::Done;
        }
        let settled = settle(&mut inner.pending, &job.days, job.complete, answer, clock.local, now_ms);
        if settled == Settled::Failed {
            inner.failed_on = Some(clock.local);
        }
        self.save(inner);
        settled
    }

    /// Write `usage.json` (only while counting: off means no file).
    fn save(&self, inner: &mut Inner) {
        if !self.counting(inner) {
            return;
        }
        let written = serde_json::to_vec_pretty(&inner.pending).map_err(io::Error::other).and_then(|mut bytes| {
            bytes.push(b'\n');
            write_atomic(&self.path, &bytes)
        });
        if let Err(e) = written {
            log::warn!("usage counts not saved: {e}");
        }
    }
}

/// Days a still-connected session started on: not sent until it ends.
fn held_days(inner: &Inner) -> BTreeSet<NaiveDate> {
    inner.sessions.values().filter_map(|track| track.connected.map(|c| c.day)).collect()
}

/// Whether a connected session goes through the relay. Every session does today: kr-session
/// has no direct (LAN / hole-punched) path yet (ARCHITECTURE §8, M2). When one lands, the
/// snapshot must say which path a session took and this must read it.
fn via_relay(_snap: &SessionSnapshot) -> bool {
    true
}

/// The reason code of a `connect` refused before a session existed, if it is an attempt
/// that failed (not a misuse such as a shut-down service).
pub fn connect_error_code(e: &SessionError) -> Option<ReasonCode> {
    match e {
        SessionError::SelfConnect => Some(ReasonCode::SelfConnect),
        SessionError::Offline => Some(ReasonCode::ServerUnreachable),
        _ => None,
    }
}

fn load(path: &Path, today: NaiveDate) -> Pending {
    match std::fs::read(path) {
        Ok(bytes) => match serde_json::from_slice::<Pending>(&bytes) {
            Ok(pending) => pending.repaired(today),
            Err(e) => {
                // Counts are disposable: start over rather than keep a damaged file.
                log::warn!("{} is damaged ({e}); starting the usage counts over", path.display());
                remove(path);
                Pending::default()
            }
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => Pending::default(),
        Err(e) => {
            log::warn!("could not read {}: {e}", path.display());
            Pending::default()
        }
    }
}

fn remove(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => log::warn!("could not delete {}: {e}", path.display()),
    }
}

/// Pretty JSON for the Settings preview.
fn pretty<T: Serialize>(value: &T) -> Option<String> {
    serde_json::to_string_pretty(value).ok()
}

// ---------------------------------------------------------------- sending

/// Starts the ticker: a minute of app time every [`TICK`], and the weekly report once the
/// app has run [`FIRST_SEND_AFTER`].
pub fn spawn(state: AppState) {
    match (DESTINATION, OS, state.settings.read(|s| s.usage_counts)) {
        (None, _, _) => log::info!("usage counts: this build never sends them (development build)"),
        (_, None, _) => log::info!("usage counts: not sent from this operating system"),
        (Some(url), Some(_), on) => {
            log::info!("usage counts: {} (reports go to {url})", if on { "on" } else { "off in Settings" })
        }
    }
    if !state.usage.built() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let started = Instant::now();
        let mut client = None;
        loop {
            tokio::time::sleep(TICK).await;
            state.usage.tick();
            if started.elapsed() >= FIRST_SEND_AFTER {
                send_due(&state, &mut client).await;
            }
        }
    });
}

/// Sends what is due, if anything. Never blocks the UI; failures are a log line.
async fn send_due(state: &AppState, client: &mut Option<reqwest::Client>) {
    for _ in 0..MAX_REPORTS_IN_A_ROW {
        let meta = Meta {
            version: state.app_version.clone(),
            os: OS.unwrap_or_default(),
            language: state.settings.read(|s| s.language),
        };
        let Some(job) = state.usage.take_job(&meta, Clock::now(), now_ms()) else { return };
        let answer = match client_for(client, &meta.version) {
            Ok(http) => {
                log::info!("usage: sending {} day(s) of counts", job.days.len());
                post(http, job.url, job.body.clone()).await
            }
            Err(e) => {
                log::warn!("usage: no HTTP client ({e})");
                Answer::Later(None)
            }
        };
        match &answer {
            Answer::Stored => log::info!("usage: counts stored"),
            Answer::Refused(error) => log::warn!("usage: counts refused ({error}); those days are dropped"),
            Answer::Later(Some(wait)) => {
                log::info!("usage: counts not sent; next try in {} s or later", wait.as_secs())
            }
            Answer::Later(None) => log::info!("usage: counts not sent; trying again another day"),
        }
        if state.usage.finish(&job, &answer, Clock::now(), now_ms()) != Settled::More {
            return;
        }
    }
}

fn client_for<'a>(client: &'a mut Option<reqwest::Client>, version: &str) -> reqwest::Result<&'a reqwest::Client> {
    if client.is_none() {
        *client = Some(admin_client(version)?);
    }
    Ok(client.as_ref().expect("set above"))
}

/// The HTTP client for KOOMPI's admin, shared with problem reports (problems.rs): rustls with
/// the ring provider, [`SEND_TIMEOUT`] for the whole request, no redirects followed, no
/// cookies (reqwest keeps none), `User-Agent: KOOMPI-Remote/<version>`.
pub(crate) fn admin_client(version: &str) -> reqwest::Result<reqwest::Client> {
    // The TLS provider the updater plugin installs too (whichever comes first wins).
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .timeout(SEND_TIMEOUT)
        .connect_timeout(SEND_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(format!("KOOMPI-Remote/{version}"))
        .build()
}

/// The admin's answer to a POST: its status, `Retry-After`, and up to [`MAX_REPLY_BODY`]
/// bytes of its body when the caller asked for the body of that status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reply {
    pub status: u16,
    pub retry_after: Option<String>,
    pub body: Vec<u8>,
}

/// Most of an answer's body that is read.
const MAX_REPLY_BODY: usize = 4096;

/// One POST of a JSON body: no cookies, no other identifying headers. `Err` when no answer
/// came (offline, timed out, TLS…). The body is read only when `want_body(status)`.
pub(crate) async fn post_json(
    client: &reqwest::Client,
    url: &str,
    body: Vec<u8>,
    want_body: fn(u16) -> bool,
) -> reqwest::Result<Reply> {
    use reqwest::header::{CONTENT_TYPE, RETRY_AFTER};
    let mut response = client.post(url).header(CONTENT_TYPE, "application/json").body(body).send().await?;
    let status = response.status().as_u16();
    let retry_after = response.headers().get(RETRY_AFTER).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let mut body = Vec::new();
    if want_body(status) {
        while body.len() < MAX_REPLY_BODY {
            match response.chunk().await {
                Ok(Some(chunk)) => body.extend_from_slice(&chunk),
                _ => break,
            }
        }
        body.truncate(MAX_REPLY_BODY);
    }
    Ok(Reply { status, retry_after, body })
}

/// Why no answer came, for the log.
pub(crate) fn no_answer(e: &reqwest::Error) -> String {
    if e.is_timeout() { "timed out".to_string() } else { e.to_string() }
}

/// One usage report.
async fn post(client: &reqwest::Client, url: &str, body: Vec<u8>) -> Answer {
    match post_json(client, url, body, |status| status == 400).await {
        Ok(reply) => answer(Some(reply.status), reply.retry_after.as_deref(), &reply.body),
        Err(e) => {
            log::info!("usage: no answer ({})", no_answer(&e));
            Answer::Later(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kr_session::PeerId;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn clock(local: &str, utc: &str) -> Clock {
        Clock { local: d(local), utc: d(utc) }
    }

    fn meta() -> Meta {
        Meta { version: "0.1.6".into(), os: "windows", language: Language::Km }
    }

    const INSTALL: &str = "9f2c4e8a1b3d5f7092e4c6a8b0d2f416";

    fn none() -> BTreeSet<NaiveDate> {
        BTreeSet::new()
    }

    /// A counting `Usage` in `dir`, as a release build opens it on `today`.
    fn usage(dir: &Path, today: &str) -> Usage {
        Usage::open_with(dir.join("usage.json"), true, true, d(today))
    }

    fn snap(id: &str, role: Role, state: SessionState, code: Option<ReasonCode>) -> SessionSnapshot {
        SessionSnapshot {
            id: id.into(),
            role,
            peer_id: PeerId::new(731_554_208).unwrap(),
            peer_name: Some("Office iMac".into()),
            peer_os: Some("macOS 15.2".into()),
            state,
            reason: code.map(|c| format!("diagnostic text for {c}")),
            reason_code: code,
            attempts_left: None,
            peer_key: Some([9; 32]),
            peer_fingerprint: Some("abcd ef01".into()),
            granted: None,
            started_ms: 1_765_440_000_000,
        }
    }

    fn pending(u: &Usage) -> Pending {
        lock(&u.inner).pending.clone()
    }

    #[test]
    fn the_report_matches_the_contract() {
        let mut p = Pending { install: INSTALL.into(), since: Some(d("2026-12-03")), ..Pending::default() };
        p.days.insert(
            d("2026-12-10"),
            DayCounts {
                app_minutes: 95,
                hosted: 2,
                hosted_seconds: 30 * 60,
                viewed: 1,
                viewed_seconds: 12 * 60,
                relayed: 1,
                failed: [("peer_offline".to_string(), 2), ("handshake_timeout".to_string(), 1)].into(),
            },
        );
        let built = build_report(&p, clock("2026-12-11", "2026-12-11"), &none(), &meta()).unwrap();
        let body = String::from_utf8(built.body.clone()).unwrap();
        println!("usage report body ({} bytes):\n{body}", body.len());
        assert_eq!(
            body,
            concat!(
                r#"{"schema":1,"install":"9f2c4e8a1b3d5f7092e4c6a8b0d2f416","version":"0.1.6","os":"windows","#,
                r#""language":"km","days":[{"day":"2026-12-10","app_minutes":95,"hosted":2,"hosted_minutes":30,"#,
                r#""viewed":1,"viewed_minutes":12,"relayed":1,"failed":{"handshake_timeout":1,"peer_offline":2}}]}"#
            )
        );
        // Same keys and values as the contract's example (its failure codes aside).
        let value: serde_json::Value = serde_json::from_slice(&built.body).unwrap();
        let contract: serde_json::Value = serde_json::from_str(
            r#"{"schema":1,"install":"9f2c4e8a1b3d5f7092e4c6a8b0d2f416","version":"0.1.6","os":"windows",
                "language":"km","days":[{"day":"2026-12-10","app_minutes":95,"hosted":2,"hosted_minutes":30,
                "viewed":1,"viewed_minutes":12,"relayed":1,"failed":{"handshake_timeout":1,"peer_offline":2}}]}"#,
        )
        .unwrap();
        assert_eq!(value, contract);
        assert_eq!(built.days, vec![d("2026-12-10")]);
        assert!(built.complete);

        // No failures: an empty object, never left out.
        p.days.get_mut(&d("2026-12-10")).unwrap().failed.clear();
        let built = build_report(&p, clock("2026-12-11", "2026-12-11"), &none(), &meta()).unwrap();
        assert!(String::from_utf8(built.body).unwrap().contains(r#""failed":{}"#));
        // English UI, macOS.
        let en = Meta { version: "0.1.7".into(), os: "macos", language: Language::En };
        let report = build_report(&p, clock("2026-12-11", "2026-12-11"), &none(), &en).unwrap().report;
        assert_eq!((report.language, report.os, report.version.as_str()), ("en", "macos", "0.1.7"));
    }

    #[test]
    fn values_stay_inside_the_contract_limits() {
        let mut failed: BTreeMap<String, u32> =
            (0..20u32).map(|i| (format!("code_{}", char::from(b'a' + i as u8)), i + 1)).collect();
        failed.insert("peer_offline".into(), 50_000);
        failed.insert("never_happened".into(), 0);
        failed.insert("Bad-Code".into(), 3);
        failed.insert("x".repeat(33), 3);
        let counts = DayCounts {
            app_minutes: 5_000,
            hosted: 2_000_000,
            hosted_seconds: u64::MAX,
            viewed: 1,
            viewed_seconds: 29,
            relayed: 4_000_000,
            failed,
        };
        let day = ReportDay::new(d("2026-12-10"), &counts);
        assert_eq!(day.app_minutes, 1_440);
        assert_eq!(day.hosted, 1_000_000);
        assert_eq!(day.hosted_minutes, 14_400);
        assert_eq!(day.viewed_minutes, 0, "29 s rounds to 0 minutes");
        assert_eq!(day.relayed, 1_000_001, "never more than the sessions");
        assert_eq!(day.failed.len(), 16);
        assert_eq!(day.failed["peer_offline"], 10_000);
        assert!(!day.failed.contains_key("never_happened"));
        assert!(!day.failed.contains_key("Bad-Code"));
        assert!(day.failed.keys().all(|k| is_code(k)));
        // The 15 most frequent of the rest: code_f (6) .. code_t (20); code_a..code_e (1..5) are left out.
        assert!(day.failed.contains_key("code_f") && !day.failed.contains_key("code_e"));
        let seconds = DayCounts { viewed_seconds: 30, hosted_seconds: 90, ..DayCounts::default() };
        let rounded = ReportDay::new(d("2026-12-10"), &seconds);
        assert_eq!((rounded.viewed_minutes, rounded.hosted_minutes), (1, 2), "minutes are rounded");
    }

    #[test]
    fn a_report_never_passes_16_kb() {
        let mut p = Pending { install: INSTALL.into(), since: Some(d("2026-11-01")), ..Pending::default() };
        let today = d("2026-12-11");
        for back in 1..=KEEP_DAYS {
            let failed = (0..16).map(|i| (format!("{}_{}", "x".repeat(28), char::from(b'a' + i)), 9_999)).collect();
            let counts = DayCounts { app_minutes: 1, failed, ..DayCounts::default() };
            p.days.insert(today - Days::new(back), counts);
        }
        let first = build_report(&p, Clock { local: today, utc: today }, &none(), &meta()).unwrap();
        assert!(first.body.len() <= MAX_BODY, "{}", first.body.len());
        assert!(!first.complete);
        assert_eq!(first.days[0], today - Days::new(KEEP_DAYS), "oldest days go first");
        assert!(first.days.windows(2).all(|w| w[0] < w[1]));

        // Stored: the rest goes at once, the schedule only moves when nothing is left.
        let settled = settle(&mut p, &first.days, first.complete, &Answer::Stored, today, 0);
        assert_eq!(settled, Settled::More);
        assert_eq!(p.since, Some(d("2026-11-01")));
        let second = build_report(&p, Clock { local: today, utc: today }, &none(), &meta()).unwrap();
        assert!(second.complete && second.body.len() <= MAX_BODY);
        assert_eq!(first.days.len() + second.days.len(), KEEP_DAYS as usize);
        assert_eq!(settle(&mut p, &second.days, second.complete, &Answer::Stored, today, 0), Settled::Done);
        assert_eq!(p.since, Some(today));
        assert!(p.days.is_empty());
    }

    #[test]
    fn days_roll_over_at_local_midnight() {
        let dir = tempfile::tempdir().unwrap();
        let u = usage(dir.path(), "2026-12-10");
        let t0 = Instant::now();
        // A session connects late on the 10th and runs past midnight.
        u.session_updated_at(&snap("a", Role::Host, SessionState::Connecting, None), d("2026-12-10"), t0);
        u.session_updated_at(&snap("a", Role::Host, SessionState::Connected, None), d("2026-12-10"), t0);
        u.tick_at(d("2026-12-10"), t0 + Duration::from_secs(60));
        u.tick_at(d("2026-12-11"), t0 + Duration::from_secs(120));
        u.tick_at(d("2026-12-11"), t0 + Duration::from_secs(180));
        let p = pending(&u);
        assert_eq!(p.days[&d("2026-12-10")].app_minutes, 1);
        assert_eq!(p.days[&d("2026-12-11")].app_minutes, 2);
        assert_eq!(p.days[&d("2026-12-10")].hosted, 1);
        assert_eq!(p.days[&d("2026-12-10")].hosted_seconds, 180, "minutes go to the day it connected");
        assert_eq!(p.days[&d("2026-12-11")].hosted, 0);

        // The 10th waits while that session runs (its minutes still grow).
        let inner = lock(&u.inner);
        assert!(build_report(&inner.pending, clock("2026-12-11", "2026-12-11"), &held_days(&inner), &meta()).is_none());
        drop(inner);
        u.session_updated_at(
            &snap("a", Role::Host, SessionState::Closed, Some(ReasonCode::EndedByPeer)),
            d("2026-12-11"),
            t0 + Duration::from_secs(200),
        );
        let inner = lock(&u.inner);
        let built =
            build_report(&inner.pending, clock("2026-12-11", "2026-12-11"), &held_days(&inner), &meta()).unwrap();
        assert_eq!(built.days, vec![d("2026-12-10")], "today is never sent");
        assert_eq!(built.report.days[0].hosted_minutes, 3, "200 s");
        assert_eq!(built.report.days[0].relayed, 1);
    }

    #[test]
    fn only_finished_days_inside_the_window_are_kept_and_sent() {
        let today = d("2026-12-11");
        let mut p = Pending { install: INSTALL.into(), since: Some(d("2026-10-01")), ..Pending::default() };
        for back in 0..=40 {
            p.days.insert(today - Days::new(back), DayCounts { app_minutes: 1, ..DayCounts::default() });
        }
        p.days.insert(d("2026-12-25"), DayCounts::default()); // the clock was set back
        p.prune(today);
        assert_eq!(p.days.len(), 35, "today and 34 finished days");
        assert_eq!(p.days.keys().next(), Some(&d("2026-11-07")));
        assert_eq!(p.days.keys().last(), Some(&today));

        let built = build_report(&p, Clock { local: today, utc: today }, &none(), &meta()).unwrap();
        assert_eq!(built.days.len(), 34);
        assert!(!built.days.contains(&today));
        assert!(built.complete);

        // 01:00 in Phnom Penh on the 12th is still the 11th in UTC: the 11th waits until
        // 07:00, so the admin never gets a day that is its own today.
        let mut p = Pending { install: INSTALL.into(), since: Some(d("2026-12-01")), ..Pending::default() };
        p.days.insert(today, DayCounts { app_minutes: 30, ..DayCounts::default() });
        assert!(build_report(&p, clock("2026-12-12", "2026-12-11"), &none(), &meta()).is_none());
        assert!(build_report(&p, clock("2026-12-12", "2026-12-12"), &none(), &meta()).is_some());
        // West of UTC the local date is the limit.
        assert!(build_report(&p, clock("2026-12-11", "2026-12-12"), &none(), &meta()).is_none());
        // Without an install id there is nothing to send.
        p.install.clear();
        assert!(build_report(&p, clock("2026-12-12", "2026-12-12"), &none(), &meta()).is_none());
    }

    #[test]
    fn failed_connections_are_counted_by_reason_code() {
        let dir = tempfile::tempdir().unwrap();
        let u = usage(dir.path(), "2026-12-10");
        let today = d("2026-12-10");
        let t = Instant::now();
        let run = |id: &str, role: Role, end: SessionState, code: Option<ReasonCode>, connect: bool| {
            u.session_updated_at(&snap(id, role, SessionState::Connecting, None), today, t);
            u.session_updated_at(&snap(id, role, SessionState::Authenticating, None), today, t);
            if connect {
                u.session_updated_at(&snap(id, role, SessionState::Connected, None), today, t);
            }
            u.session_updated_at(&snap(id, role, end, code), today, t);
            // An ended session is counted once, however often it is reported.
            u.session_updated_at(&snap(id, role, end, code), today, t);
        };
        run("1", Role::Viewer, SessionState::Failed, Some(ReasonCode::PeerOffline), false);
        run("2", Role::Viewer, SessionState::Failed, Some(ReasonCode::PeerOffline), false);
        run("3", Role::Viewer, SessionState::Failed, Some(ReasonCode::Declined), false);
        run("4", Role::Viewer, SessionState::Failed, None, false);
        // Not failed attempts: the user cancelled, a host-side failure, a drop after connecting.
        run("5", Role::Viewer, SessionState::Closed, Some(ReasonCode::EndedByMe), false);
        run("6", Role::Host, SessionState::Failed, Some(ReasonCode::AcceptTimeout), false);
        run("7", Role::Viewer, SessionState::Failed, Some(ReasonCode::ConnectionLost), true);
        // Refused before a session existed.
        u.connect_failed_at(ReasonCode::ServerUnreachable, today);
        u.connect_failed_at(ReasonCode::SelfConnect, today);
        // A session first seen already connected (counting was turned on meanwhile): left out.
        u.session_updated_at(&snap("8", Role::Viewer, SessionState::Connected, None), today, t);
        u.session_updated_at(&snap("8", Role::Viewer, SessionState::Failed, Some(ReasonCode::TimedOut)), today, t);

        let counts = &pending(&u).days[&today];
        let expected: BTreeMap<String, u32> =
            [("peer_offline", 2), ("declined", 1), ("other", 1), ("server_unreachable", 1), ("self_connect", 1)]
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect();
        assert_eq!(counts.failed, expected);
        assert_eq!((counts.viewed, counts.hosted, counts.relayed), (1, 0, 1));
        assert!(lock(&u.inner).sessions.is_empty(), "ended sessions are forgotten");
        assert_eq!(connect_error_code(&SessionError::Offline).map(ReasonCode::as_str), Some("server_unreachable"));
        assert_eq!(connect_error_code(&SessionError::SelfConnect), Some(ReasonCode::SelfConnect));
        assert_eq!(connect_error_code(&SessionError::InvalidState("shut down".into())), None);
    }

    #[test]
    fn nothing_about_the_peer_is_ever_in_a_report() {
        let dir = tempfile::tempdir().unwrap();
        let u = usage(dir.path(), "2026-12-10");
        let t = Instant::now();
        for (id, role) in [("a", Role::Viewer), ("b", Role::Host)] {
            u.session_updated_at(&snap(id, role, SessionState::Connecting, None), d("2026-12-10"), t);
            u.session_updated_at(&snap(id, role, SessionState::Connected, None), d("2026-12-10"), t);
            u.session_updated_at(
                &snap(id, role, SessionState::Closed, Some(ReasonCode::EndedByMe)),
                d("2026-12-10"),
                t,
            );
        }
        let built = build_report(&pending(&u), clock("2026-12-11", "2026-12-11"), &none(), &meta()).unwrap();
        let body = String::from_utf8(built.body).unwrap();
        for secret in ["731554208", "731 554 208", "Office", "macOS 15.2", "abcd ef01", "diagnostic"] {
            assert!(!body.contains(secret), "{secret} in {body}");
        }
        let file = std::fs::read_to_string(dir.path().join("usage.json")).unwrap();
        assert!(!file.contains("731554208") && !file.contains("Office"), "{file}");
    }

    #[test]
    fn reports_go_out_weekly_and_once_a_day_after_a_failure() {
        let mut p = Pending { since: Some(d("2026-12-01")), ..Pending::default() };
        assert!(!due(&p, d("2026-12-07"), 0), "6 days");
        assert!(due(&p, d("2026-12-08"), 0), "7 days");
        assert!(due(&p, d("2027-02-01"), 0));
        p.not_before_ms = 5_000;
        assert!(!due(&p, d("2026-12-08"), 4_999), "Retry-After");
        assert!(due(&p, d("2026-12-08"), 5_000));
        assert!(!due(&Pending::default(), d("2026-12-08"), 0), "nothing counted yet");

        // The first counted day starts the schedule.
        let dir = tempfile::tempdir().unwrap();
        let u = usage(dir.path(), "2026-12-01");
        u.tick_at(d("2026-12-01"), Instant::now());
        assert_eq!(pending(&u).since, Some(d("2026-12-01")));
        let url = "https://admin.example/api/public/remote/usage";
        let job = |c: Clock| {
            let mut inner = lock(&u.inner);
            u.take_job_for(&mut inner, url, &meta(), c, 0)
        };
        assert!(job(clock("2026-12-07", "2026-12-07")).is_none(), "not a week yet");
        let first = job(clock("2026-12-08", "2026-12-08")).expect("a week later");
        assert!(job(clock("2026-12-08", "2026-12-08")).is_none(), "one report at a time");
        // No answer: the days stay, no other attempt that day, one the next day.
        let settled = u.finish(&first, &Answer::Later(None), clock("2026-12-08", "2026-12-08"), 0);
        assert_eq!(settled, Settled::Failed);
        assert!(pending(&u).days.contains_key(&d("2026-12-01")));
        assert!(job(clock("2026-12-08", "2026-12-08")).is_none());
        let second = job(clock("2026-12-09", "2026-12-09")).expect("the next day");
        assert_eq!(u.finish(&second, &Answer::Stored, clock("2026-12-09", "2026-12-09"), 0), Settled::Done);
        let p = pending(&u);
        assert!(p.days.is_empty());
        assert_eq!(p.since, Some(d("2026-12-09")));
        // The next one a week after that.
        u.tick_at(d("2026-12-10"), Instant::now());
        assert!(job(clock("2026-12-15", "2026-12-15")).is_none());
        assert!(job(clock("2026-12-16", "2026-12-16")).is_some());
    }

    #[test]
    fn answers_decide_what_happens_to_the_days() {
        assert_eq!(answer(Some(204), None, b""), Answer::Stored);
        assert_eq!(answer(Some(200), None, b"{}"), Answer::Stored);
        assert_eq!(answer(Some(400), None, br#"{"error":"bad_day"}"#), Answer::Refused("bad_day".into()));
        assert_eq!(answer(Some(400), None, b"<html>"), Answer::Refused("bad_request".into()));
        assert_eq!(
            answer(Some(400), None, "{\"error\":\"day\\u0000 is today\"}".as_bytes()),
            Answer::Refused("day is today".into())
        );
        assert_eq!(answer(Some(429), Some("3600"), b""), Answer::Later(Some(Duration::from_secs(3600))));
        assert_eq!(
            answer(Some(429), Some("99999999"), b""),
            Answer::Later(Some(Duration::from_secs(MAX_RETRY_AFTER_SECS)))
        );
        assert_eq!(answer(Some(429), Some("Wed, 21 Oct 2026 07:28:00 GMT"), b""), Answer::Later(None));
        assert_eq!(answer(Some(429), None, b""), Answer::Later(None));
        for status in [500, 502, 503, 504, 404, 401, 413, 301] {
            assert_eq!(answer(Some(status), Some("60"), b""), Answer::Later(None), "{status}");
        }
        assert_eq!(answer(None, None, b""), Answer::Later(None), "no answer");

        let day = |s: &str| (d(s), DayCounts { app_minutes: 10, ..DayCounts::default() });
        let start = || Pending {
            install: INSTALL.into(),
            since: Some(d("2026-12-01")),
            not_before_ms: 0,
            days: [day("2026-12-08"), day("2026-12-09"), day("2026-12-10"), day("2026-12-11")].into(),
            sent: BTreeMap::new(),
        };
        let sent = [d("2026-12-08"), d("2026-12-09"), d("2026-12-10")];
        let today = d("2026-12-11");

        // 400: the sent days are dropped (never resent in a loop), today's stay.
        let mut p = start();
        assert_eq!(settle(&mut p, &sent, true, &Answer::Refused("bad_day".into()), today, 0), Settled::Done);
        assert_eq!(p.days.keys().copied().collect::<Vec<_>>(), vec![today]);
        assert_eq!(p.since, Some(today));
        // 204: the same, as stored.
        let mut p = start();
        assert_eq!(settle(&mut p, &sent, true, &Answer::Stored, today, 0), Settled::Done);
        assert_eq!(p.days.len(), 1);
        // 429 / 5xx / no answer: everything stays; Retry-After is kept.
        for later in [Answer::Later(None), Answer::Later(Some(Duration::from_secs(120)))] {
            let mut p = start();
            assert_eq!(settle(&mut p, &sent, true, &later, today, 1_000), Settled::Failed);
            assert_eq!(p.days, start().days);
            assert_eq!(p.since, Some(d("2026-12-01")));
            let expected = if later == Answer::Later(None) { 0 } else { 121_000 };
            assert_eq!(p.not_before_ms, expected);
        }
    }

    #[test]
    fn turning_counts_off_deletes_them_and_on_again_starts_a_new_install() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("usage.json");
        let u = usage(dir.path(), "2026-12-01");
        u.connect_failed_at(ReasonCode::PeerOffline, d("2026-12-01"));
        assert!(path.exists());
        let first_install = pending(&u).install;
        assert!(is_install_id(&first_install));
        // A report on its way when the switch goes off.
        let job = {
            let mut inner = lock(&u.inner);
            u.take_job_for(&mut inner, "https://admin.example/u", &meta(), clock("2026-12-09", "2026-12-09"), 0)
        }
        .unwrap();

        u.set_enabled(false);
        assert!(!path.exists(), "deleted at once");
        assert_eq!(pending(&u), Pending::default());
        u.tick_at(d("2026-12-09"), Instant::now());
        u.connect_failed_at(ReasonCode::PeerOffline, d("2026-12-09"));
        u.session_updated_at(&snap("s", Role::Viewer, SessionState::Connecting, None), d("2026-12-09"), Instant::now());
        assert!(!path.exists(), "nothing counted while off");
        assert_eq!(pending(&u), Pending::default());
        assert!(u.preview_at(&meta(), clock("2026-12-09", "2026-12-09")).report.is_none());
        // The answer that arrives now changes nothing.
        assert_eq!(u.finish(&job, &Answer::Later(None), clock("2026-12-09", "2026-12-09"), 0), Settled::Done);
        assert!(!path.exists());

        u.set_enabled(true);
        assert!(!path.exists(), "nothing written until something is counted");
        u.tick_at(d("2026-12-09"), Instant::now());
        u.connect_failed_at(ReasonCode::Declined, d("2026-12-09"));
        let fresh = pending(&u);
        assert!(is_install_id(&fresh.install));
        assert_ne!(fresh.install, first_install, "a new install id");
        assert_eq!(fresh.since, Some(d("2026-12-09")));
        assert!(path.exists());

        // Opening with the switch off deletes a file a crash may have left.
        drop(u);
        let off = Usage::open_with(path.clone(), false, true, d("2026-12-09"));
        assert!(!path.exists());
        assert!(off.preview_at(&meta(), clock("2026-12-10", "2026-12-10")).report.is_none());
    }

    #[test]
    fn counts_survive_a_restart_and_a_damaged_file_starts_over() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("usage.json");
        let u = usage(dir.path(), "2026-12-10");
        u.connect_failed_at(ReasonCode::PeerNotFound, d("2026-12-10"));
        for _ in 0..SAVE_EVERY_TICKS {
            u.tick_at(d("2026-12-10"), Instant::now());
        }
        let before = pending(&u);
        drop(u);
        let again = usage(dir.path(), "2026-12-11");
        assert_eq!(pending(&again), before);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // Days outside the window are dropped when the file is read.
        let later = usage(dir.path(), "2027-02-01");
        assert!(pending(&later).days.is_empty());

        std::fs::write(&path, b"{ not json").unwrap();
        let damaged = usage(dir.path(), "2026-12-11");
        assert_eq!(pending(&damaged), Pending::default());
        assert!(!path.exists());
        // A bad install id or reason code from a hand edit is repaired.
        std::fs::write(
            &path,
            r#"{"install":"NOT-HEX","since":"2026-12-01","days":{"2026-12-10":{"appMinutes":3,"failed":{"Peer Offline":2,"peer_offline":1}}}}"#,
        )
        .unwrap();
        let repaired = pending(&usage(dir.path(), "2026-12-11"));
        assert_eq!(repaired.install, "");
        assert_eq!(repaired.days[&d("2026-12-10")].failed, [("peer_offline".to_string(), 1)].into());
    }

    #[test]
    fn development_builds_count_and_send_nothing() {
        assert_eq!(destination(None, true), None);
        assert_eq!(destination(None, false), Some(DEFAULT_URL));
        assert_eq!(
            destination(Some("http://127.0.0.1:3000/api/public/remote/usage"), true),
            Some("http://127.0.0.1:3000/api/public/remote/usage"),
            "an explicit KR_USAGE_URL works in a debug build"
        );
        assert_eq!(destination(Some(""), false), None, "an empty KR_USAGE_URL turns it off");
        assert_eq!(DESTINATION, destination(option_env!("KR_USAGE_URL"), cfg!(debug_assertions)));
        assert_eq!(DEFAULT_URL, "https://dash.lab.koompi.com/api/public/remote/usage");

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("usage.json");
        std::fs::write(&path, br#"{"install":"9f2c4e8a1b3d5f7092e4c6a8b0d2f416","days":{}}"#).unwrap();
        let dev = Usage::open_with(path.clone(), true, false, d("2026-12-10"));
        let t = Instant::now();
        dev.tick_at(d("2026-12-10"), t);
        dev.connect_failed_at(ReasonCode::PeerOffline, d("2026-12-10"));
        dev.session_updated_at(&snap("s", Role::Viewer, SessionState::Connecting, None), d("2026-12-10"), t);
        dev.session_updated_at(&snap("s", Role::Viewer, SessionState::Connected, None), d("2026-12-10"), t);
        dev.shutdown();
        assert_eq!(pending(&dev), Pending::default(), "nothing counted");
        assert_eq!(
            std::fs::read(&path).unwrap(),
            br#"{"install":"9f2c4e8a1b3d5f7092e4c6a8b0d2f416","days":{}}"#,
            "the installed app's file is left alone"
        );
        let preview = dev.preview_at(&meta(), clock("2026-12-11", "2026-12-11"));
        assert!(!preview.sends && preview.destination.is_none() && preview.report.is_none());
        let mut inner = lock(&dev.inner);
        assert!(dev.take_job_for(&mut inner, DEFAULT_URL, &meta(), clock("2027-01-01", "2027-01-01"), 0).is_none());
    }

    #[test]
    fn the_preview_shows_the_next_report_and_today() {
        let dir = tempfile::tempdir().unwrap();
        let u = usage(dir.path(), "2026-12-10");
        let preview = u.preview_at(&meta(), clock("2026-12-10", "2026-12-10"));
        assert!(preview.sends && preview.report.is_none() && preview.today.is_none(), "nothing counted yet");
        u.tick_at(d("2026-12-10"), Instant::now());
        let preview = u.preview_at(&meta(), clock("2026-12-10", "2026-12-10"));
        assert!(preview.report.is_none(), "today is not sent");
        assert!(preview.today.as_deref().unwrap().contains(r#""app_minutes": 1"#));
        let preview = u.preview_at(&meta(), clock("2026-12-11", "2026-12-11"));
        let report: serde_json::Value = serde_json::from_str(preview.report.as_deref().unwrap()).unwrap();
        assert_eq!(report["days"][0]["day"], "2026-12-10");
        assert_eq!(report["schema"], 1);
    }

    #[test]
    fn problem_reports_get_seven_days_of_failures_even_after_a_report() {
        let dir = tempfile::tempdir().unwrap();
        let u = usage(dir.path(), "2026-12-01");
        let t = Instant::now();
        // Two failures and a relayed session on the 1st, one failure on the 8th (today).
        u.connect_failed_at(ReasonCode::PeerOffline, d("2026-12-01"));
        u.connect_failed_at(ReasonCode::PeerOffline, d("2026-12-01"));
        u.session_updated_at(&snap("s", Role::Viewer, SessionState::Connecting, None), d("2026-12-01"), t);
        u.session_updated_at(&snap("s", Role::Viewer, SessionState::Connected, None), d("2026-12-01"), t);
        u.session_updated_at(
            &snap("s", Role::Viewer, SessionState::Closed, Some(ReasonCode::EndedByMe)),
            d("2026-12-01"),
            t,
        );
        u.connect_failed_at(ReasonCode::Declined, d("2026-12-07"));
        u.connect_failed_at(ReasonCode::HandshakeTimeout, d("2026-12-08"));
        let counted = |pairs: &[(&str, u32)], sessions, relayed| Recent::Counted {
            failed: pairs.iter().map(|(c, n)| (c.to_string(), *n)).collect(),
            sessions,
            relayed,
        };
        // On the 7th the window is the 1st to the 7th.
        assert_eq!(u.recent_at(d("2026-12-07")), counted(&[("declined", 1), ("peer_offline", 2)], 1, 1));
        // On the 8th the 1st has left the window.
        assert_eq!(u.recent_at(d("2026-12-08")), counted(&[("declined", 1), ("handshake_timeout", 1)], 0, 0));

        // The weekly report goes out on the 8th: the sent days stay in the window.
        let job = {
            let mut inner = lock(&u.inner);
            u.take_job_for(&mut inner, "https://admin.example/u", &meta(), clock("2026-12-08", "2026-12-08"), 0)
        }
        .unwrap();
        assert_eq!(job.days, vec![d("2026-12-01"), d("2026-12-07")]);
        u.finish(&job, &Answer::Stored, clock("2026-12-08", "2026-12-08"), 0);
        let p = pending(&u);
        assert!(!p.days.contains_key(&d("2026-12-07")), "sent days leave `days`");
        assert_eq!(p.sent.keys().copied().collect::<Vec<_>>(), vec![d("2026-12-07")], "the 1st is too old to keep");
        assert_eq!(u.recent_at(d("2026-12-08")), counted(&[("declined", 1), ("handshake_timeout", 1)], 0, 0));
        // Never sent again, and gone once out of the window.
        assert!(
            build_report(&p, clock("2026-12-09", "2026-12-09"), &none(), &meta()).unwrap().days
                == vec![d("2026-12-08")]
        );
        u.tick_at(d("2026-12-14"), Instant::now());
        assert!(pending(&u).sent.is_empty());

        // Off, or a build that counts nothing: no numbers, and why.
        u.set_enabled(false);
        assert_eq!(u.recent_at(d("2026-12-14")), Recent::Off);
        let dev = Usage::open_with(dir.path().join("dev.json"), true, false, d("2026-12-14"));
        assert_eq!(dev.recent_at(d("2026-12-14")), Recent::NotCounted);
    }

    #[test]
    fn install_ids_are_random_lowercase_hex() {
        let a = new_install_id().unwrap();
        let b = new_install_id().unwrap();
        assert!(is_install_id(&a) && is_install_id(&b), "{a} {b}");
        assert_ne!(a, b);
        assert!(!is_install_id("9F2C4E8A1B3D5F7092E4C6A8B0D2F416"));
        assert!(!is_install_id("9f2c"));
    }

    #[test]
    fn session_minutes_follow_the_clock_and_skip_sleep() {
        let t0 = Instant::now();
        let mut c = Connected { day: d("2026-12-10"), mark: t0 };
        assert_eq!(c.take_seconds(t0 + Duration::from_millis(60_700)), 60);
        assert_eq!(c.take_seconds(t0 + Duration::from_millis(121_400)), 61, "the 0.7 s left over counts here");
        assert_eq!(c.take_seconds(t0 + Duration::from_secs(10_000)), MAX_STEP.as_secs(), "a sleep");
        assert_eq!(c.take_seconds(t0 + Duration::from_secs(10_030)), 30);
    }
}
