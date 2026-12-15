//! Problem reports (docs/ARCHITECTURE.md §5.7; the admin's contract is `docs/problems.md` in
//! the onelab repository): the person describes a problem in Report a Problem…, Rust adds the
//! app's version and system and a few details, saves the report in a queue in the data dir and
//! sends it to KOOMPI's admin: at once, then at start and about every hour until the admin has
//! it, so a report written offline (many labs have no internet during class) still arrives.
//!
//! * **What**: [`Report`], field for field the contract: `schema`, a random `id` (UUID v4, made
//!   once per report and sent unchanged on every retry), `product: "remote"`, `written` (when
//!   Send was pressed, UTC), the UI `language`, the person's `what` and `contact`, `app`
//!   (version, system, architecture) and `details` in plain English ([`build`]): connection
//!   failures of the last 7 days by reason and whether the relay was used (from usage.rs, where
//!   it counts), unattended access on or off, the last errors the UI showed, and the Remote ID
//!   only when the person ticked Include my Remote ID. Nothing else: no peer IDs or names,
//!   addresses, file names or chat.
//! * **Limits**: [`validate`] checks every contract limit before a report is queued; the UI
//!   shows the same limits. `preview_problem_report` returns the report exactly as Send would
//!   queue it ([`Problems::preview`]); its `id` stays the same until that report is sent.
//! * **Where**: [`DESTINATION`], fixed at compile time like usage.rs's: release builds send to
//!   [`DEFAULT_URL`] unless `KR_PROBLEMS_URL` was set when they were built (empty = never send).
//!   **Development builds** (`debug_assertions`) never send to [`DEFAULT_URL`]: only to a
//!   `KR_PROBLEMS_URL` set when they were built; otherwise their reports stay queued, and the
//!   dialog says so.
//! * **Queue**: [`QUEUE_FILE`] in the data dir (`problems.json`; development builds use
//!   `problems-dev.json`, so the installed app never sends a developer's test report). At most
//!   [`MAX_WAITING`] reports (the oldest goes first) and none older than 30 days.
//! * **Answers** ([`answer`], [`Queue::settle`]): `201` / `200` with the contract's JSON body
//!   (`received` / `duplicate`) remove the report; `400` and `413` drop it (it would never be
//!   accepted; logged); `429` (with `Retry-After`), `5xx`, any other status, a redirect, a
//!   body that isn't the contract's (a captive portal's page) or no answer keep it and end this
//!   round, so an offline computer waits at most one timeout.
//! * **Not tied to usage counts**: the "Send anonymous usage counts" switch never blocks a
//!   problem report; the person sends it deliberately and sees every word first.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};

use crate::dto::{Language, ProblemDraft, ProblemPreview, ShownError};
use crate::state::AppState;
use crate::store::{JsonStore, lock, now_ms};
use crate::usage::{self, Recent};

/// Where release builds send reports: KOOMPI's admin (the onelab repository).
pub const DEFAULT_URL: &str = "https://dash.lab.koompi.com/api/public/problems";
/// Where this build sends reports, if anywhere (see [`destination`]).
pub const DESTINATION: Option<&str> = destination(option_env!("KR_PROBLEMS_URL"), cfg!(debug_assertions));
/// The queue in the data dir. Development builds keep their own.
pub const QUEUE_FILE: &str = if cfg!(debug_assertions) { "problems-dev.json" } else { "problems.json" };
/// The report's `schema` and `product`.
pub const SCHEMA: u32 = 1;
pub const PRODUCT: &str = "remote";
/// Largest request body.
pub const MAX_BODY: usize = 16 * 1024;
/// Reports kept waiting at most; a new one pushes out the oldest.
pub const MAX_WAITING: usize = 20;
/// A waiting report is dropped after this long.
pub const KEEP_MS: u64 = 30 * DAY_MS;
/// The first retry after start, then one about every hour.
pub const FIRST_TRY_AFTER: Duration = Duration::from_secs(10);
pub const TRY_EVERY: Duration = Duration::from_secs(60 * 60);
/// Contract limits (characters are Unicode scalar values: Khmer counts per character).
pub const MAX_WHAT: usize = 2000;
pub const MAX_WHAT_LINES: usize = 40;
pub const MAX_CONTACT: usize = 120;
const MAX_VERSION: usize = 32;
const MAX_OS: usize = 80;
const MAX_ARCH: usize = 16;
const MAX_DETAILS: usize = 30;
const MAX_LABEL: usize = 40;
const MAX_VALUE: usize = 300;
/// Error messages a report takes from the UI (it keeps about 8), and one message's share of
/// the "Last errors" line.
const MAX_ERRORS: usize = 8;
const MAX_ERROR_TEXT: usize = 120;
/// A `Retry-After` longer than this is shortened to it.
const MAX_RETRY_AFTER_SECS: u64 = 24 * 60 * 60;
const DAY_MS: u64 = 24 * 60 * 60 * 1000;

/// The `details` labels (the contract's, in its order).
pub mod label {
    pub const FAILURES: &str = "Connection failures (7 days)";
    pub const RELAY: &str = "Relay";
    pub const UNATTENDED: &str = "Unattended access";
    pub const LAST_ERRORS: &str = "Last errors";
    pub const REMOTE_ID: &str = "Remote ID";
}

/// The destination for a build: `KR_PROBLEMS_URL` from the build environment when it was set
/// (empty = never send), else [`DEFAULT_URL`] for release builds and nothing for debug ones.
/// A debug build never sends to [`DEFAULT_URL`], even when it is named explicitly.
pub const fn destination(build_env: Option<&'static str>, debug_build: bool) -> Option<&'static str> {
    match build_env {
        Some(url) if url.is_empty() => None,
        Some(url) if debug_build && same(url, DEFAULT_URL) => None,
        Some(url) => Some(url),
        None if debug_build => None,
        None => Some(DEFAULT_URL),
    }
}

/// `a == b` in a `const fn`.
const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

// ---------------------------------------------------------------- the report

/// The body of `POST <url>`, field for field the admin's contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub schema: u32,
    pub id: String,
    pub product: String,
    pub written: String,
    pub language: String,
    pub what: String,
    pub contact: String,
    pub app: AppInfo,
    /// `[label, value]` pairs, in order.
    pub details: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppInfo {
    pub version: String,
    pub os: String,
    pub arch: String,
}

/// What the app adds to a report, read when it is built ([`facts`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Facts {
    pub version: String,
    pub os: String,
    pub arch: String,
    pub language: Language,
    /// The last 7 days of connections, as usage.rs counted them.
    pub connections: Recent,
    pub unattended: bool,
    /// This computer's Remote ID; sent only when the person ticks Include my Remote ID.
    pub remote_id: Option<String>,
}

/// The facts of this app now: the registered Remote ID (else the one the device key gives),
/// the settings, and usage.rs's counts whatever the usage switch says about sending.
pub fn facts(state: &AppState) -> Facts {
    let settings = state.settings.get();
    let remote_id = state.local_info().id.unwrap_or_else(|| state.identity.peer_id().to_string());
    Facts {
        version: state.app_version.clone(),
        os: state.os.clone(),
        arch: std::env::consts::ARCH.to_string(),
        language: settings.language,
        connections: state.usage.recent(),
        unattended: settings.unattended_password_hash.is_some(),
        remote_id: Some(remote_id),
    }
}

/// The report for `draft`: the person's words cleaned (line breaks as `\n`, tabs as spaces,
/// other control characters removed, trimmed), the app's facts, the details. Not validated
/// ([`validate`]), so the preview can show a report that isn't ready yet.
pub fn build(draft: &ProblemDraft, facts: &Facts, id: &str, written: DateTime<Utc>) -> Report {
    let mut details = vec![
        (label::FAILURES.to_string(), failures(&facts.connections)),
        (label::RELAY.to_string(), relay(&facts.connections)),
        (label::UNATTENDED.to_string(), if facts.unattended { "on" } else { "off" }.to_string()),
    ];
    // One row per error, as OneLab Control sends them (a label may repeat).
    details.extend(last_errors(&draft.last_errors, written).into_iter().map(|e| (label::LAST_ERRORS.to_string(), e)));
    if draft.include_remote_id
        && let Some(remote_id) = facts.remote_id.as_deref().map(one_line).filter(|id| !id.is_empty())
    {
        details.push((label::REMOTE_ID.to_string(), fit(&remote_id, MAX_VALUE)));
    }
    let os = fit(&one_line(&facts.os), MAX_OS);
    Report {
        schema: SCHEMA,
        id: id.to_string(),
        product: PRODUCT.to_string(),
        written: written.to_rfc3339_opts(SecondsFormat::Secs, true),
        language: match facts.language {
            Language::Km => "km",
            Language::En => "en",
        }
        .to_string(),
        what: clean_text(&draft.what),
        contact: one_line(&draft.contact),
        app: AppInfo {
            version: facts.version.trim().to_string(),
            os: if os.is_empty() { "unknown".to_string() } else { os },
            arch: fit(&one_line(&facts.arch), MAX_ARCH),
        },
        details,
    }
}

/// "peer_offline × 2, declined × 1": most frequent first, as many as fit.
fn failures(connections: &Recent) -> String {
    match connections {
        Recent::Counted { failed, .. } => {
            let mut codes: Vec<(&String, &u32)> = failed.iter().filter(|(_, n)| **n > 0).collect();
            if codes.is_empty() {
                return "none".to_string();
            }
            codes.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
            join_fitting(codes.iter().map(|(code, n)| format!("{code} × {n}")), ", ")
        }
        Recent::Off => "not counted (usage counts are off)".to_string(),
        Recent::NotCounted => "not counted by this build".to_string(),
    }
}

/// Whether sessions went through the relay. Every session does today (kr-session has no direct
/// path yet, usage::via_relay); the counts say how many there were.
fn relay(connections: &Recent) -> String {
    match connections {
        Recent::Counted { sessions: 0, .. } => "not used (no sessions in 7 days)".to_string(),
        Recent::Counted { sessions, relayed: 0, .. } => format!("not used ({sessions} direct sessions in 7 days)"),
        Recent::Counted { sessions, relayed, .. } => format!("used by {relayed} of {sessions} sessions in 7 days"),
        Recent::Off | Recent::NotCounted => "used by every session (no direct connections yet)".to_string(),
    }
}

/// "09:28 Couldn't connect: The remote device is offline.": the newest [`MAX_ERRORS`] messages,
/// oldest first, one row each, with the time in UTC like `written` (and the date when it was
/// another day), the text cut at [`MAX_ERROR_TEXT`] characters. A single "none" without any.
fn last_errors(errors: &[ShownError], written: DateTime<Utc>) -> Vec<String> {
    let mut shown: Vec<(u64, String)> =
        errors.iter().map(|e| (e.at_ms, hide_ids(&one_line(&e.text)))).filter(|(_, text)| !text.is_empty()).collect();
    shown.sort_by_key(|(at, _)| *at);
    let newest = shown.len().saturating_sub(MAX_ERRORS);
    let rows: Vec<String> = shown[newest..]
        .iter()
        .map(|(at, text)| {
            let time = match i64::try_from(*at).ok().and_then(DateTime::<Utc>::from_timestamp_millis) {
                Some(at) if at.date_naive() == written.date_naive() => at.format("%H:%M").to_string(),
                Some(at) => at.format("%m-%d %H:%M").to_string(),
                None => "--:--".to_string(),
            };
            format!("{time} {}", fit(text, MAX_ERROR_TEXT))
        })
        .collect();
    if rows.is_empty() { vec!["none".to_string()] } else { rows }
}

/// A Remote ID in an error message ("123 456 789", "123-456-789" or "123456789") becomes
/// "[ID]": a message may name another device's ID, and only this computer's is ever sent, and
/// only when ticked.
fn hide_ids(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let digit = |i: usize| chars.get(i).is_some_and(char::is_ascii_digit);
    let digits = |from: usize, n: usize| (from..from + n).all(digit);
    let sep = |i: usize| chars.get(i).is_some_and(|c| matches!(c, ' ' | '-' | '\u{a0}' | '\u{202f}'));
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let starts = digit(i) && (i == 0 || !digit(i - 1));
        let len = if !starts {
            0
        } else if digits(i, 9) && !digit(i + 9) {
            9
        } else if digits(i, 3) && sep(i + 3) && digits(i + 4, 3) && sep(i + 7) && digits(i + 8, 3) && !digit(i + 11) {
            11
        } else {
            0
        };
        if len > 0 {
            out.push_str("[ID]");
            i += len;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// `items` joined by `sep` up to [`MAX_VALUE`] characters, then " …" when some were left out.
fn join_fitting(items: impl Iterator<Item = String>, sep: &str) -> String {
    const MORE: &str = " …";
    let mut out = String::new();
    let mut len = 0;
    for item in items {
        let add = item.chars().count() + if out.is_empty() { 0 } else { sep.chars().count() };
        if len + add > MAX_VALUE - MORE.chars().count() {
            out.push_str(MORE);
            return out;
        }
        if !out.is_empty() {
            out.push_str(sep);
        }
        out.push_str(&item);
        len += add;
    }
    out
}

/// The person's text: `\r\n`, `\r`, U+0085, U+2028 and U+2029 become `\n`, tabs a space,
/// other control characters go; trimmed.
pub fn clean_text(s: &str) -> String {
    let s = s.replace("\r\n", "\n");
    let cleaned: String = s
        .chars()
        .filter_map(|c| match c {
            '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}' => Some('\n'),
            '\t' => Some(' '),
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect();
    cleaned.trim().to_string()
}

/// One line: every run of white space (line breaks included) becomes one space, control
/// characters go; trimmed.
pub fn one_line(s: &str) -> String {
    let kept: String = s.chars().filter(|c| !c.is_control() || c.is_whitespace()).collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// At most `max` characters: a longer text is cut and ends in "…".
fn fit(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut cut: String = s.chars().take(max.saturating_sub(1)).collect();
        cut.push('…');
        cut
    }
}

// ---------------------------------------------------------------- validation

/// Why a report can't be queued. [`Invalid::message`] is the command's English error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Invalid {
    WhatEmpty,
    WhatTooLong,
    WhatTooManyLines,
    ContactTooLong,
    /// Anything the app itself fills in (a bug, never the person's input).
    Fields,
    TooLarge,
}

impl Invalid {
    pub fn message(self) -> &'static str {
        match self {
            Self::WhatEmpty => "Describe what happened.",
            Self::WhatTooLong => "What happened is too long: at most 2000 characters.",
            Self::WhatTooManyLines => "What happened is too long: at most 40 lines.",
            Self::ContactTooLong => "The contact is too long: at most 120 characters.",
            Self::Fields => "The report couldn't be made.",
            Self::TooLarge => "The report is too large to send.",
        }
    }
}

/// Every contract limit; the compact JSON body to send when they all hold.
pub fn validate(report: &Report) -> Result<Vec<u8>, Invalid> {
    let chars = |s: &str| s.chars().count();
    let what_chars = chars(&report.what);
    if what_chars == 0 {
        return Err(Invalid::WhatEmpty);
    }
    if what_chars > MAX_WHAT {
        return Err(Invalid::WhatTooLong);
    }
    if report.what.split('\n').count() > MAX_WHAT_LINES {
        return Err(Invalid::WhatTooManyLines);
    }
    if chars(&report.contact) > MAX_CONTACT {
        return Err(Invalid::ContactTooLong);
    }
    let one_line_ok = |s: &str| !s.chars().any(char::is_control);
    // Any time: school clocks are often wrong, and such a report must not be lost (the admin
    // flags it instead). Only the format is checked.
    let written_ok = DateTime::parse_from_rfc3339(&report.written).is_ok() && report.written.ends_with('Z');
    let version_ok = (1..=MAX_VERSION).contains(&chars(&report.app.version))
        && report.app.version.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '+' | '-'));
    let fields_ok = report.schema == SCHEMA
        && report.product == PRODUCT
        && is_uuid_v4(&report.id)
        && written_ok
        && matches!(report.language.as_str(), "km" | "en")
        && !report.what.chars().any(|c| c.is_control() && c != '\n')
        && one_line_ok(&report.contact)
        && version_ok
        && (1..=MAX_OS).contains(&chars(&report.app.os))
        && one_line_ok(&report.app.os)
        && chars(&report.app.arch) <= MAX_ARCH
        && one_line_ok(&report.app.arch)
        && report.details.len() <= MAX_DETAILS
        && report.details.iter().all(|(label, value)| {
            (1..=MAX_LABEL).contains(&chars(label))
                && chars(value) <= MAX_VALUE
                && one_line_ok(label)
                && one_line_ok(value)
        });
    if !fields_ok {
        return Err(Invalid::Fields);
    }
    let body = serde_json::to_vec(report).map_err(|_| Invalid::Fields)?;
    if body.len() > MAX_BODY {
        return Err(Invalid::TooLarge);
    }
    Ok(body)
}

/// A new report id: a random UUID v4 from the `uuid` crate (the OS's CSPRNG), hyphenated
/// lowercase, the shape KOOMPI's admin accepts ([`is_uuid_v4`]).
pub fn new_id() -> String {
    uuid::Uuid::new_v4().hyphenated().to_string()
}

/// The admin's id check: `xxxxxxxx-xxxx-4xxx-[89ab]xxx-xxxxxxxxxxxx`, lowercase hex.
pub fn is_uuid_v4(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => *c == b'-',
            _ => matches!(c, b'0'..=b'9' | b'a'..=b'f'),
        })
        && b[14] == b'4'
        && matches!(b[19], b'8' | b'9' | b'a' | b'b')
}

// ---------------------------------------------------------------- the queue

/// [`QUEUE_FILE`]: reports waiting to be sent, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Queue {
    pub reports: Vec<Waiting>,
    /// From a `Retry-After`: no attempt before this (ms since the epoch).
    pub not_before_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Waiting {
    /// When it was queued (= when Send was pressed), ms since the epoch.
    pub queued_ms: u64,
    pub report: Report,
}

/// What an answer means for the report sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// `201 {"status":"received"}` or `200 {"status":"duplicate"}`: the admin has it.
    Done,
    /// `400` (its `error`, for the log) or `413`: it would never be accepted. Dropped.
    Refused(String),
    /// `429`, `5xx`, anything else or no answer: kept; no more tries this round (not before
    /// `Retry-After`, when one came in seconds).
    Later(Option<Duration>),
}

/// The meaning of an HTTP answer (`status` `None`: no answer at all). A `200` or `201` counts
/// only with the contract's body, so a captive portal's page never loses a report.
pub fn answer(status: Option<u16>, retry_after: Option<&str>, body: &[u8]) -> Answer {
    #[derive(Deserialize)]
    struct Status {
        status: String,
    }
    #[derive(Deserialize)]
    struct Error {
        error: String,
    }
    match status {
        Some(200 | 201)
            if serde_json::from_slice::<Status>(body)
                .is_ok_and(|b| matches!(b.status.as_str(), "received" | "duplicate")) =>
        {
            Answer::Done
        }
        Some(400) => Answer::Refused(
            serde_json::from_slice::<Error>(body)
                .ok()
                .map(|b| b.error.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').take(120).collect::<String>())
                .filter(|e| !e.trim().is_empty())
                .unwrap_or_else(|| "bad_request".into()),
        ),
        Some(413) => Answer::Refused("too_large".into()),
        Some(429 | 503) => Answer::Later(
            retry_after
                .and_then(|v| v.trim().parse::<u64>().ok())
                .map(|secs| Duration::from_secs(secs.min(MAX_RETRY_AFTER_SECS))),
        ),
        _ => Answer::Later(None),
    }
}

/// After an answer: go on with the next report, or stop this round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Next,
    Stop,
}

impl Queue {
    /// Queue a report (newest last), keeping at most [`MAX_WAITING`]: the oldest go.
    pub fn push(&mut self, report: Report, now_ms: u64) {
        self.reports.retain(|w| w.report.id != report.id);
        self.reports.push(Waiting { queued_ms: now_ms, report });
        let extra = self.reports.len().saturating_sub(MAX_WAITING);
        self.reports.drain(..extra);
    }

    /// Drop reports queued more than [`KEEP_MS`] ago. One queued "in the future" (the clock was
    /// ahead, then corrected) is never dropped for it: its 30 days start again now. Whether
    /// anything was dropped.
    pub fn expire(&mut self, now_ms: u64) -> bool {
        for waiting in &mut self.reports {
            if waiting.queued_ms > now_ms.saturating_add(DAY_MS) {
                waiting.queued_ms = now_ms;
            }
        }
        let before = self.reports.len();
        self.reports.retain(|w| now_ms.saturating_sub(w.queued_ms) <= KEEP_MS);
        if self.not_before_ms > now_ms.saturating_add(MAX_RETRY_AFTER_SECS * 1000) {
            self.not_before_ms = 0;
        }
        self.reports.len() != before
    }

    /// Apply the answer to report `id`.
    pub fn settle(&mut self, id: &str, answer: &Answer, now_ms: u64) -> Step {
        match answer {
            Answer::Done | Answer::Refused(_) => {
                self.reports.retain(|w| w.report.id != id);
                if *answer == Answer::Done {
                    self.not_before_ms = 0;
                }
                Step::Next
            }
            Answer::Later(wait) => {
                if let Some(wait) = wait {
                    self.not_before_ms = now_ms.saturating_add(wait.as_millis() as u64);
                }
                Step::Stop
            }
        }
    }
}

// ---------------------------------------------------------------- runtime

/// What a round of sending did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Flushed {
    /// Ids the admin now has.
    pub sent: Vec<String>,
    /// Ids it refused, with why (dropped).
    pub refused: Vec<(String, String)>,
}

/// The problem reports of this run. Lives in [`crate::state::Shared`].
pub struct Problems {
    queue: JsonStore<Queue>,
    path: PathBuf,
    destination: Option<&'static str>,
    /// The id of the report being written: the preview shows it and Send uses it, then the
    /// next report gets a new one.
    draft_id: Mutex<Option<String>>,
    /// One round of sending at a time.
    sending: tokio::sync::Mutex<()>,
    client: Mutex<Option<reqwest::Client>>,
}

impl Problems {
    /// The queue in `dir` ([`QUEUE_FILE`]), sending to [`DESTINATION`].
    pub fn open(dir: &Path) -> Self {
        Self::open_with(dir.join(QUEUE_FILE), DESTINATION)
    }

    fn open_with(path: PathBuf, destination: Option<&'static str>) -> Self {
        let queue = JsonStore::open(path.clone(), Queue::default);
        if let Err(e) = queue.modify(|q| q.expire(now_ms())) {
            log::warn!("problem reports: {e}");
        }
        Self {
            queue,
            path,
            destination,
            draft_id: Mutex::new(None),
            sending: tokio::sync::Mutex::new(()),
            client: Mutex::new(None),
        }
    }

    /// Whether this build ever sends reports.
    pub fn sends(&self) -> bool {
        self.destination.is_some()
    }

    /// Reports waiting to be sent.
    pub fn waiting(&self) -> usize {
        self.queue.read(|q| q.reports.len())
    }

    /// The id of the report being written, made on first use.
    fn draft_id(&self) -> String {
        lock(&self.draft_id).get_or_insert_with(new_id).clone()
    }

    /// `preview_problem_report`: the report as Send would queue it now (`written` becomes the
    /// time of Send).
    pub fn preview(&self, draft: &ProblemDraft, facts: &Facts) -> Result<ProblemPreview, String> {
        let report = build(draft, facts, &self.draft_id(), Utc::now());
        Ok(ProblemPreview {
            report: serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?,
            sends: self.sends(),
            destination: self.destination.map(Into::into),
            waiting: u32::try_from(self.waiting()).unwrap_or(u32::MAX),
        })
    }

    /// Validate the report for `draft` and queue it. Its id, for [`Self::flush`]'s answer.
    pub fn submit(&self, draft: &ProblemDraft, facts: &Facts, now: DateTime<Utc>) -> Result<String, String> {
        let id = self.draft_id();
        let report = build(draft, facts, &id, now);
        validate(&report).map_err(|e| e.message().to_string())?;
        let queued_ms = u64::try_from(now.timestamp_millis()).unwrap_or_default();
        self.queue.update(|q| {
            q.expire(queued_ms);
            q.push(report, queued_ms);
            Ok(())
        })?;
        *lock(&self.draft_id) = None;
        log::info!("problem report {id} queued ({} waiting)", self.waiting());
        Ok(id)
    }

    /// Send the waiting reports, oldest first, until one has to wait. Never more than one
    /// round at a time; a round waits for one before it.
    pub async fn flush(&self, version: &str) -> Flushed {
        let mut flushed = Flushed::default();
        let Some(url) = self.destination.filter(|url| url.starts_with("https://") || url.starts_with("http://")) else {
            return flushed;
        };
        let _round = self.sending.lock().await;
        let now = now_ms();
        let _ = self.queue.modify(|q| q.expire(now));
        let (jobs, not_before) = self.queue.read(|q| {
            let jobs: Vec<(String, Result<Vec<u8>, Invalid>)> = q
                .reports
                .iter()
                .map(|w| (w.report.id.clone(), serde_json::to_vec(&w.report).map_err(|_| Invalid::Fields)))
                .collect();
            (jobs, q.not_before_ms)
        });
        if jobs.is_empty() || now < not_before {
            return flushed;
        }
        let client = match self.client(version) {
            Ok(client) => client,
            Err(e) => {
                log::warn!("problem reports: no HTTP client ({e})");
                return flushed;
            }
        };
        for (id, body) in jobs {
            let outcome = match body {
                Ok(body) => match usage::post_json(&client, url, body, |s| matches!(s, 200 | 201 | 400)).await {
                    Ok(reply) => answer(Some(reply.status), reply.retry_after.as_deref(), &reply.body),
                    Err(e) => {
                        log::info!("problem report {id}: no answer ({})", usage::no_answer(&e));
                        Answer::Later(None)
                    }
                },
                Err(_) => Answer::Refused("unreadable".into()),
            };
            match &outcome {
                Answer::Done => {
                    log::info!("problem report {id} sent");
                    flushed.sent.push(id.clone());
                }
                Answer::Refused(error) => {
                    log::warn!("problem report {id} refused ({error}); dropped");
                    flushed.refused.push((id.clone(), error.clone()));
                }
                Answer::Later(Some(wait)) => {
                    log::info!("problem report {id} not sent; next try in {} s or later", wait.as_secs())
                }
                Answer::Later(None) => log::info!("problem report {id} not sent; trying again later"),
            }
            let mut step = Step::Stop;
            if let Err(e) = self.queue.update(|q| {
                step = q.settle(&id, &outcome, now_ms());
                Ok(())
            }) {
                log::warn!("problem reports: {e}");
            }
            if step == Step::Stop {
                break;
            }
        }
        flushed
    }

    fn client(&self, version: &str) -> reqwest::Result<reqwest::Client> {
        let mut client = lock(&self.client);
        if let Some(client) = client.as_ref() {
            return Ok(client.clone());
        }
        let built = usage::admin_client(version)?;
        *client = Some(built.clone());
        Ok(built)
    }
}

/// Retries waiting reports [`FIRST_TRY_AFTER`] after start, then every [`TRY_EVERY`].
pub fn spawn(state: AppState) {
    let Some(url) = state.problems.destination else {
        log::info!("problem reports: this build never sends them; they stay in {}", state.problems.path.display());
        return;
    };
    log::info!("problem reports go to {url} ({} waiting)", state.problems.waiting());
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_TRY_AFTER).await;
        loop {
            if state.problems.waiting() > 0 {
                state.problems.flush(&state.app_version).await;
            }
            tokio::time::sleep(TRY_EVERY).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::io::{Read, Write};

    const ID: &str = "6f1c2b9e-4d3a-4b8e-9c1f-2a7e5d0b3c11";

    fn at(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    fn ms(s: &str) -> u64 {
        at(s).timestamp_millis() as u64
    }

    fn facts() -> Facts {
        Facts {
            version: "0.1.6".into(),
            os: "Windows 11 (26100)".into(),
            arch: "x86_64".into(),
            language: Language::Km,
            connections: Recent::Counted {
                failed: [("peer_offline".to_string(), 3), ("handshake_timeout".to_string(), 1)].into(),
                sessions: 4,
                relayed: 4,
            },
            unattended: true,
            remote_id: Some("731554208".into()),
        }
    }

    fn draft(what: &str) -> ProblemDraft {
        ProblemDraft {
            what: what.into(),
            contact: "Telegram @example_user".into(),
            include_remote_id: false,
            last_errors: vec![ShownError {
                at_ms: ms("2026-12-12T09:28:00Z"),
                text: "Couldn't connect: The remote device is offline.".into(),
            }],
        }
    }

    fn report(what: &str) -> Report {
        build(&draft(what), &facts(), ID, at("2026-12-12T09:30:00Z"))
    }

    fn detail<'a>(report: &'a Report, label: &str) -> Option<&'a str> {
        report.details.iter().find(|(l, _)| l == label).map(|(_, v)| v.as_str())
    }

    #[test]
    fn the_report_matches_the_contract() {
        let r = report("  The other computer shows a black screen after I connect.\n  ");
        let body = validate(&r).unwrap();
        println!("problem report body ({} bytes):\n{}", body.len(), String::from_utf8_lossy(&body));
        let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let expected = serde_json::json!({
            "schema": 1,
            "id": ID,
            "product": "remote",
            "written": "2026-12-12T09:30:00Z",
            "language": "km",
            "what": "The other computer shows a black screen after I connect.",
            "contact": "Telegram @example_user",
            "app": {"version": "0.1.6", "os": "Windows 11 (26100)", "arch": "x86_64"},
            "details": [
                ["Connection failures (7 days)", "peer_offline × 3, handshake_timeout × 1"],
                ["Relay", "used by 4 of 4 sessions in 7 days"],
                ["Unattended access", "on"],
                ["Last errors", "09:28 Couldn't connect: The remote device is offline."]
            ]
        });
        assert_eq!(v, expected);
        // Compact JSON, keys in the contract's order.
        let text = String::from_utf8(body).unwrap();
        assert!(
            text.starts_with(
                r#"{"schema":1,"id":"6f1c2b9e-4d3a-4b8e-9c1f-2a7e5d0b3c11","product":"remote","written":"#
            )
        );
    }

    #[test]
    fn the_remote_id_goes_only_when_ticked() {
        let mut d = draft("It drops after a minute.");
        let without = build(&d, &facts(), ID, at("2026-12-12T09:30:00Z"));
        assert_eq!(detail(&without, label::REMOTE_ID), None);
        let body = String::from_utf8(validate(&without).unwrap()).unwrap();
        assert!(!body.contains("731554208") && !body.contains("731 554 208"), "{body}");

        d.include_remote_id = true;
        let with = build(&d, &facts(), ID, at("2026-12-12T09:30:00Z"));
        assert_eq!(with.details.last().map(|(l, v)| (l.as_str(), v.as_str())), Some((label::REMOTE_ID, "731554208")));
        assert!(validate(&with).is_ok());
        // Ticked but no ID known: no row.
        let unknown = Facts { remote_id: None, ..facts() };
        assert_eq!(detail(&build(&d, &unknown, ID, at("2026-12-12T09:30:00Z")), label::REMOTE_ID), None);
    }

    #[test]
    fn details_say_why_when_usage_counts_nothing() {
        let off = build(
            &draft("x"),
            &Facts { connections: Recent::Off, unattended: false, ..facts() },
            ID,
            at("2026-12-12T09:30:00Z"),
        );
        assert_eq!(detail(&off, label::FAILURES), Some("not counted (usage counts are off)"));
        assert_eq!(detail(&off, label::RELAY), Some("used by every session (no direct connections yet)"));
        assert_eq!(detail(&off, label::UNATTENDED), Some("off"));
        let dev =
            build(&draft("x"), &Facts { connections: Recent::NotCounted, ..facts() }, ID, at("2026-12-12T09:30:00Z"));
        assert_eq!(detail(&dev, label::FAILURES), Some("not counted by this build"));
        let quiet = Recent::Counted { failed: BTreeMap::new(), sessions: 0, relayed: 0 };
        let none = build(
            &ProblemDraft { last_errors: vec![], ..draft("x") },
            &Facts { connections: quiet, ..facts() },
            ID,
            at("2026-12-12T09:30:00Z"),
        );
        assert_eq!(detail(&none, label::FAILURES), Some("none"));
        assert_eq!(detail(&none, label::RELAY), Some("not used (no sessions in 7 days)"));
        assert_eq!(detail(&none, label::LAST_ERRORS), Some("none"));
        // Many codes: the most frequent that fit, then "…".
        let failed: BTreeMap<String, u32> =
            (0..26u8).map(|i| (format!("{}_{}", "x".repeat(28), char::from(b'a' + i)), u32::from(i) + 1)).collect();
        let many = build(
            &draft("x"),
            &Facts { connections: Recent::Counted { failed, sessions: 1, relayed: 1 }, ..facts() },
            ID,
            at("2026-12-12T09:30:00Z"),
        );
        let value = detail(&many, label::FAILURES).unwrap();
        assert!(
            value.chars().count() <= 300
                && value.ends_with(" …")
                && value.starts_with("xxxxxxxxxxxxxxxxxxxxxxxxxxxx_z × 26"),
            "{value}"
        );
    }

    #[test]
    fn error_messages_never_carry_a_remote_id() {
        assert_eq!(hide_ids("Couldn't connect to 731 554 208: offline"), "Couldn't connect to [ID]: offline");
        assert_eq!(hide_ids("ID 731554208."), "ID [ID].");
        assert_eq!(hide_ids("731-554-208 and 731\u{a0}554\u{a0}208"), "[ID] and [ID]");
        // Times, dates, versions, sizes and other numbers stay.
        assert_eq!(
            hide_ids("09:28 v0.1.6 2026-12-12 3 files, 12 345 bytes"),
            "09:28 v0.1.6 2026-12-12 3 files, 12 345 bytes"
        );
        let errors = [ShownError { at_ms: ms("2026-12-12T09:28:00Z"), text: "Couldn't connect to 731 554 208".into() }];
        assert_eq!(last_errors(&errors, at("2026-12-12T09:30:00Z")), vec!["09:28 Couldn't connect to [ID]"]);
    }

    #[test]
    fn last_errors_are_one_row_each_newest_eight() {
        let written = at("2026-12-12T09:30:00Z");
        let errors: Vec<ShownError> = (0..10u64)
            .rev()
            .map(|i| ShownError {
                at_ms: ms("2026-12-12T09:00:00Z") + i * 60_000,
                text: format!("Error number {i}\nwith a second line\tand a tab {}", "y".repeat(140)),
            })
            .collect();
        let rows = last_errors(&errors, written);
        assert_eq!(rows.len(), 8, "the newest 8");
        assert!(rows[0].starts_with("09:02 Error number 2 with a second line and a tab yyy"), "oldest first: {rows:?}");
        assert!(rows[7].starts_with("09:09 Error number 9 "), "{rows:?}");
        for row in &rows {
            assert!(!row.contains('\n') && !row.contains('\t'));
            assert_eq!(row.chars().count(), 6 + MAX_ERROR_TEXT, "time + the text cut to fit: {row}");
            assert!(row.ends_with('…'));
        }
        // In the report: one "Last errors" row each, after the other details, before the Remote ID.
        let d = ProblemDraft { last_errors: errors, include_remote_id: true, ..draft("x") };
        let r = build(&d, &facts(), ID, written);
        let labels: Vec<&str> = r.details.iter().map(|(l, _)| l.as_str()).collect();
        assert_eq!(&labels[..3], &[label::FAILURES, label::RELAY, label::UNATTENDED]);
        assert!(labels[3..11].iter().all(|l| *l == label::LAST_ERRORS), "{labels:?}");
        assert_eq!(labels[11..], [label::REMOTE_ID]);
        assert!(validate(&r).is_ok());
        // Another day carries its date; blank messages are left out.
        let old = [ShownError { at_ms: ms("2026-12-11T23:50:00Z"), text: "Couldn't connect".into() }];
        assert_eq!(last_errors(&old, written), vec!["12-11 23:50 Couldn't connect"]);
        assert_eq!(last_errors(&[ShownError { at_ms: 1, text: " \n ".into() }], written), vec!["none"]);
    }

    #[test]
    fn validation_follows_the_contract_limits() {
        let now = at("2026-12-12T09:30:00Z");
        let check = |what: &str| validate(&report(what));
        assert_eq!(check("   \n\t ").unwrap_err(), Invalid::WhatEmpty);
        // Khmer counts per character, not per byte.
        assert!(check(&"ក".repeat(MAX_WHAT)).is_ok());
        assert_eq!(check(&"ក".repeat(MAX_WHAT + 1)).unwrap_err(), Invalid::WhatTooLong);
        assert!(check(&vec!["line"; MAX_WHAT_LINES].join("\n")).is_ok());
        assert_eq!(check(&vec!["line"; MAX_WHAT_LINES + 1].join("\r\n")).unwrap_err(), Invalid::WhatTooManyLines);
        // Control characters: line breaks kept as \n, tabs become spaces, the rest go.
        let r = report("one\r\ntwo\rthree\u{2028}four\tfive\u{0}\u{7}\u{1b}[0m");
        assert_eq!(r.what, "one\ntwo\nthree\nfour five[0m");
        assert!(validate(&r).is_ok());
        // Khmer's zero-width space, non-joiner and joiner (category Cf, not Cc) stay, in every field.
        let khmer = "កុំព្យូទ័រ\u{200b}មិន\u{200c}ភ្ជាប់\u{200d}ទេ";
        let d = ProblemDraft { what: khmer.into(), contact: format!("Telegram\u{200b}{khmer}"), ..draft("x") };
        let r = build(&d, &facts(), ID, now);
        assert_eq!(r.what, khmer);
        assert_eq!(r.contact, format!("Telegram\u{200b}{khmer}"));
        let body = String::from_utf8(validate(&r).unwrap()).unwrap();
        assert!(body.contains('\u{200b}') && body.contains('\u{200c}') && body.contains('\u{200d}'));
        // Code points: one each, whatever their bytes.
        assert!(check(&"\u{200b}ក".repeat(MAX_WHAT / 2)).is_ok());
        assert_eq!(check(&format!("ក{}", "\u{200b}ក".repeat(MAX_WHAT / 2))).unwrap_err(), Invalid::WhatTooLong);

        let with_contact = |contact: &str| {
            let d = ProblemDraft { contact: contact.into(), ..draft("x") };
            validate(&build(&d, &facts(), ID, now))
        };
        assert!(with_contact(&"៩".repeat(MAX_CONTACT)).is_ok());
        assert_eq!(with_contact(&"9".repeat(MAX_CONTACT + 1)).unwrap_err(), Invalid::ContactTooLong);
        assert!(with_contact("").is_ok(), "no answer wanted");
        let d = ProblemDraft { contact: " 012 345\n678 \t".into(), ..draft("x") };
        assert_eq!(build(&d, &facts(), ID, now).contact, "012 345 678", "one line");

        // What the app fills in.
        let mut r = report("x");
        r.id = "6F1C2B9E-4D3A-4B8E-9C1F-2A7E5D0B3C11".into();
        assert_eq!(validate(&r).unwrap_err(), Invalid::Fields, "uppercase id");
        // Any `written` time is accepted (school clocks are often wrong); only its format counts.
        for written in ["2031-01-01T00:00:00Z", "1999-12-31T23:59:59Z"] {
            let mut r = report("x");
            r.written = written.into();
            assert!(validate(&r).is_ok(), "{written}");
        }
        let mut r = report("x");
        r.written = "12/12/2026 09:30".into();
        assert_eq!(validate(&r).unwrap_err(), Invalid::Fields, "not RFC 3339");
        let mut r = report("x");
        r.details.push((label::LAST_ERRORS.into(), "09:31 again".into()));
        assert!(validate(&r).is_ok(), "a label may repeat");
        let mut r = report("x");
        r.app.version = "0.1.6 beta".into();
        assert_eq!(validate(&r).unwrap_err(), Invalid::Fields);
        let mut r = report("x");
        r.details = (0..31).map(|i| (format!("L{i}"), "v".into())).collect();
        assert_eq!(validate(&r).unwrap_err(), Invalid::Fields, "31 details");
        let mut r = report("x");
        r.details.push(("L".repeat(41), "v".into()));
        assert_eq!(validate(&r).unwrap_err(), Invalid::Fields, "label over 40");
        // A long system name is cut to fit.
        let long = build(&draft("x"), &Facts { os: "o".repeat(200), arch: "a".repeat(40), ..facts() }, ID, now);
        assert_eq!(long.app.os.chars().count(), MAX_OS);
        assert_eq!(long.app.arch.chars().count(), MAX_ARCH);
        assert!(validate(&long).is_ok());
        // The largest report the limits allow (4-byte characters everywhere, 8 long errors, the
        // most failure codes) still fits in 16 KiB.
        let failed: BTreeMap<String, u32> = (0..16u8).map(|i| (format!("reason_{i}"), 10_000)).collect();
        let big = ProblemDraft {
            what: "😀".repeat(MAX_WHAT),
            contact: "😀".repeat(MAX_CONTACT),
            include_remote_id: true,
            last_errors: (0..20).map(|i| ShownError { at_ms: i, text: "😀".repeat(300) }).collect(),
        };
        let biggest = Facts {
            version: "1".repeat(32),
            os: "😀".repeat(200),
            arch: "😀".repeat(40),
            connections: Recent::Counted { failed, sessions: 1_000_000, relayed: 1_000_000 },
            ..facts()
        };
        let body = validate(&build(&big, &biggest, ID, now)).unwrap();
        assert!(body.len() <= MAX_BODY, "{}", body.len());
    }

    #[test]
    fn ids_are_random_v4_uuids_as_the_admin_checks_them() {
        // The admin's check: 36 characters, lowercase, version digit 4, the 4th group starting
        // with 8, 9, a or b. Checked by hand here too, apart from is_uuid_v4.
        let ids: Vec<String> = (0..1000).map(|_| new_id()).collect();
        for id in &ids {
            assert!(is_uuid_v4(id), "{id}");
            let groups: Vec<&str> = id.split('-').collect();
            assert_eq!(groups.iter().map(|g| g.len()).collect::<Vec<_>>(), vec![8, 4, 4, 4, 12], "{id}");
            assert!(id.chars().all(|c| c == '-' || c.is_ascii_digit() || ('a'..='f').contains(&c)), "{id}");
            assert!(groups[2].starts_with('4'), "{id}");
            assert!(matches!(groups[3].as_bytes()[0], b'8' | b'9' | b'a' | b'b'), "{id}");
        }
        let unique: std::collections::BTreeSet<&String> = ids.iter().collect();
        assert_eq!(unique.len(), ids.len());
        assert!(is_uuid_v4(ID));
        assert!(!is_uuid_v4("6F1C2B9E-4D3A-4B8E-9C1F-2A7E5D0B3C11"), "uppercase");
        assert!(!is_uuid_v4("6f1c2b9e-4d3a-1b8e-9c1f-2a7e5d0b3c11"), "version 1");
        assert!(!is_uuid_v4("6f1c2b9e-4d3a-4b8e-7c1f-2a7e5d0b3c11"), "variant");
        assert!(!is_uuid_v4("6f1c2b9e4d3a4b8e9c1f2a7e5d0b3c11"));
    }

    #[test]
    fn answers_decide_what_happens_to_a_report() {
        assert_eq!(answer(Some(201), None, br#"{"status":"received"}"#), Answer::Done);
        assert_eq!(answer(Some(200), None, br#"{"status":"duplicate"}"#), Answer::Done);
        // A 200 that isn't the admin's (a captive portal's login page) keeps the report.
        assert_eq!(answer(Some(200), None, b"<html>Log in to the Wi-Fi</html>"), Answer::Later(None));
        assert_eq!(answer(Some(201), None, b""), Answer::Later(None));
        assert_eq!(answer(Some(400), None, br#"{"error":"what_too_long"}"#), Answer::Refused("what_too_long".into()));
        assert_eq!(answer(Some(400), None, b"nope"), Answer::Refused("bad_request".into()));
        assert_eq!(answer(Some(413), None, b""), Answer::Refused("too_large".into()));
        assert_eq!(answer(Some(429), Some("360"), b""), Answer::Later(Some(Duration::from_secs(360))));
        assert_eq!(
            answer(Some(429), Some("9999999"), b""),
            Answer::Later(Some(Duration::from_secs(MAX_RETRY_AFTER_SECS)))
        );
        assert_eq!(answer(Some(503), None, b""), Answer::Later(None));
        for status in [500, 502, 504, 404, 401, 301, 302, 204] {
            assert_eq!(answer(Some(status), Some("60"), b"{}"), Answer::Later(None), "{status}");
        }
        assert_eq!(answer(None, None, b""), Answer::Later(None), "no answer");

        let waiting = |ids: &[&str]| Queue {
            reports: ids
                .iter()
                .map(|id| Waiting { queued_ms: 1, report: Report { id: id.to_string(), ..report("x") } })
                .collect(),
            not_before_ms: 0,
        };
        let ids = |q: &Queue| q.reports.iter().map(|w| w.report.id.clone()).collect::<Vec<_>>();
        for done in [Answer::Done, Answer::Refused("bad".into())] {
            let mut q = waiting(&["a", "b"]);
            assert_eq!(q.settle("a", &done, 5), Step::Next);
            assert_eq!(ids(&q), vec!["b"]);
        }
        let mut q = waiting(&["a", "b"]);
        assert_eq!(q.settle("a", &Answer::Later(None), 5), Step::Stop);
        assert_eq!(ids(&q), vec!["a", "b"]);
        assert_eq!(q.not_before_ms, 0);
        assert_eq!(q.settle("a", &Answer::Later(Some(Duration::from_secs(360))), 1_000), Step::Stop);
        assert_eq!(q.not_before_ms, 361_000, "Retry-After is kept");
        assert_eq!(q.settle("a", &Answer::Done, 2_000), Step::Next);
        assert_eq!(q.not_before_ms, 0);
    }

    #[test]
    fn the_queue_keeps_twenty_reports_for_thirty_days() {
        let mut q = Queue::default();
        let day = DAY_MS;
        for i in 0..25u64 {
            q.push(Report { id: format!("r{i}"), ..report("x") }, i * day);
        }
        assert_eq!(q.reports.len(), MAX_WAITING);
        assert_eq!(q.reports.first().unwrap().report.id, "r5", "the oldest went");
        assert_eq!(q.reports.last().unwrap().report.id, "r24");
        // The same id again replaces it (a retried Send).
        q.push(Report { id: "r24".into(), ..report("y") }, 24 * day);
        assert_eq!(q.reports.len(), MAX_WAITING);
        assert_eq!(q.reports.last().unwrap().report.what, "y");

        // r5 was queued on day 5: on day 35 it is 30 days old, on day 36 it goes.
        assert!(!q.expire(35 * day));
        assert!(q.expire(35 * day + 1));
        assert_eq!(q.reports.first().unwrap().report.id, "r6");
        assert!(q.expire(100 * day));
        assert!(q.reports.is_empty());
        // One queued "in the future" (the clock was ahead, then corrected) is kept, and its 30
        // days start again.
        q.push(report("x"), 100 * day);
        assert!(!q.expire(8 * day));
        assert_eq!(q.reports[0].queued_ms, 8 * day);
        assert!(!q.expire(38 * day));
        assert!(q.expire(38 * day + 1));
    }

    #[test]
    fn debug_builds_never_send_to_the_default_address() {
        assert_eq!(destination(None, true), None);
        assert_eq!(destination(Some(DEFAULT_URL), true), None, "not even when named");
        assert_eq!(destination(None, false), Some(DEFAULT_URL));
        assert_eq!(destination(Some(DEFAULT_URL), false), Some(DEFAULT_URL));
        assert_eq!(
            destination(Some("http://127.0.0.1:3000/api/public/problems"), true),
            Some("http://127.0.0.1:3000/api/public/problems"),
            "an explicit KR_PROBLEMS_URL works in a debug build"
        );
        assert_eq!(destination(Some(""), false), None, "an empty KR_PROBLEMS_URL turns sending off");
        assert_eq!(DESTINATION, destination(option_env!("KR_PROBLEMS_URL"), cfg!(debug_assertions)));
        assert_eq!(DEFAULT_URL, "https://dash.lab.koompi.com/api/public/problems");
        #[cfg(debug_assertions)]
        {
            assert_ne!(DESTINATION, Some(DEFAULT_URL));
            assert_eq!(QUEUE_FILE, "problems-dev.json");
        }
    }

    #[test]
    fn a_build_that_never_sends_keeps_the_report_queued() {
        let dir = tempfile::tempdir().unwrap();
        let problems = Problems::open_with(dir.path().join("problems-dev.json"), None);
        let preview = problems.preview(&draft("It froze."), &facts()).unwrap();
        assert!(!preview.sends && preview.destination.is_none() && preview.waiting == 0);
        let shown: serde_json::Value = serde_json::from_str(&preview.report).unwrap();
        let id = problems.submit(&draft("It froze."), &facts(), Utc::now()).unwrap();
        assert_eq!(shown["id"], id.as_str(), "the preview showed the id Send used");
        let flushed = tokio::runtime::Runtime::new().unwrap().block_on(problems.flush("0.1.6"));
        assert_eq!(flushed, Flushed::default());
        assert_eq!(problems.waiting(), 1);
        // The next report gets a new id; the queue survives a restart.
        let next = problems.preview(&draft("Again."), &facts()).unwrap();
        assert_ne!(serde_json::from_str::<serde_json::Value>(&next.report).unwrap()["id"], id.as_str());
        assert_eq!(next.waiting, 1);
        drop(problems);
        let again = Problems::open_with(dir.path().join("problems-dev.json"), None);
        assert_eq!(again.waiting(), 1);
        // An invalid report is never queued.
        assert_eq!(again.submit(&draft("  "), &facts(), Utc::now()).unwrap_err(), Invalid::WhatEmpty.message());
        assert_eq!(again.waiting(), 1);
    }

    /// A one-shot HTTP server on 127.0.0.1: answers each request with the next of `replies`
    /// and hands back the requests it got.
    fn admin(replies: Vec<&'static str>) -> (&'static str, std::thread::JoinHandle<Vec<String>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url: &'static str =
            Box::leak(format!("http://{}/api/public/problems", listener.local_addr().unwrap()).into_boxed_str());
        let handle = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for reply in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    let n = stream.read(&mut buf).unwrap();
                    raw.extend_from_slice(&buf[..n]);
                    let text = String::from_utf8_lossy(&raw).to_string();
                    if let Some(end) = text.find("\r\n\r\n") {
                        let length = text
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap())
                            })
                            .unwrap_or(0);
                        if raw.len() >= end + 4 + length {
                            break;
                        }
                    }
                    if n == 0 {
                        break;
                    }
                }
                requests.push(String::from_utf8(raw).unwrap());
                stream.write_all(reply.as_bytes()).unwrap();
            }
            requests
        });
        (url, handle)
    }

    #[test]
    fn sending_posts_the_queue_and_keeps_what_must_wait() {
        let dir = tempfile::tempdir().unwrap();
        let (url, server) = admin(vec![
            "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: 21\r\nConnection: close\r\n\r\n{\"status\":\"received\"}",
            "HTTP/1.1 400 Bad Request\r\nContent-Length: 23\r\nConnection: close\r\n\r\n{\"error\":\"what_empty\"}\n",
            "HTTP/1.1 503 Service Unavailable\r\nRetry-After: 600\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        ]);
        let problems = Problems::open_with(dir.path().join("problems.json"), Some(url));
        let first = problems.submit(&draft("First problem."), &facts(), Utc::now()).unwrap();
        let second = problems.submit(&draft("Second problem."), &facts(), Utc::now()).unwrap();
        let third = problems.submit(&draft("Third problem."), &facts(), Utc::now()).unwrap();
        let fourth = problems.submit(&draft("Fourth problem."), &facts(), Utc::now()).unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let flushed = runtime.block_on(problems.flush("0.1.6"));
        assert_eq!(flushed.sent, vec![first.clone()]);
        assert_eq!(flushed.refused, vec![(second.clone(), "what_empty".to_string())]);
        // The 503 stopped the round: the third and fourth wait, not before Retry-After.
        let waiting: Vec<String> = problems.queue.read(|q| q.reports.iter().map(|w| w.report.id.clone()).collect());
        assert_eq!(waiting, vec![third.clone(), fourth]);
        assert!(problems.queue.read(|q| q.not_before_ms) > now_ms() + 590_000);
        assert_eq!(runtime.block_on(problems.flush("0.1.6")), Flushed::default(), "Retry-After holds");

        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 3);
        let first_request = &requests[0];
        assert!(first_request.starts_with("POST /api/public/problems HTTP/1.1\r\n"), "{first_request}");
        let lower = first_request.to_ascii_lowercase();
        // Exactly `application/json`, no charset: the admin checks it.
        assert!(lower.contains("\r\ncontent-type: application/json\r\n"), "{first_request}");
        assert!(lower.contains("user-agent: koompi-remote/0.1.6"));
        assert!(!lower.contains("cookie"));
        let body = &first_request[first_request.find("\r\n\r\n").unwrap() + 4..];
        let sent: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(sent["id"], first.as_str());
        assert_eq!(sent["what"], "First problem.");
        assert!(requests[2].contains(&third));

        // Nobody listening: kept.
        let gone =
            Problems::open_with(dir.path().join("problems.json"), Some("http://127.0.0.1:9/api/public/problems"));
        gone.queue.modify(|q| std::mem::take(&mut q.not_before_ms) > 0).unwrap();
        assert_eq!(runtime.block_on(gone.flush("0.1.6")), Flushed::default());
        assert_eq!(gone.waiting(), 2);
    }
}
