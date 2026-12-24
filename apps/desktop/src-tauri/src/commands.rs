//! Tauri commands: exactly the `Commands` map of
//! `apps/desktop/src/lib/bridge/contract.ts`. JS passes camelCase args, Tauri
//! maps them onto these snake_case parameters. Errors are user-facing strings.
//!
//! Every command is `async`, so it runs on the async runtime, never on the
//! main (UI) thread.

use std::path::PathBuf;
use std::sync::Arc;

use kr_media::{OsPermissions, PermissionKind};
use kr_session::{Service, SessionId, TransferId};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, State, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use crate::admin::{self, AdminMode, AdminStatus};
use crate::dto::{
    self, Contact, FileTransfer, InputEvent, LocalInfo, NotificationLabels, Permissions, ProblemDraft, ProblemPreview,
    ProblemSendResult, Quality, RecentSession, SessionInfo, Settings, UpdateErrorCode, UpdateStatus, UsagePreview,
    is_live,
};
use crate::settings::validate_password;
use crate::state::{AppState, user_error};
use crate::updater::{self, Updates};
use crate::{contacts, problems, recent, usage, video};

type CmdResult<T> = Result<T, String>;

// ---------------------------------------------------------------- device

#[tauri::command]
pub async fn get_local_info(state: State<'_, AppState>) -> CmdResult<LocalInfo> {
    Ok(state.local_info())
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> CmdResult<Settings> {
    Ok(state.ui_settings())
}

#[tauri::command]
pub async fn update_settings(app: AppHandle, state: State<'_, AppState>, settings: Settings) -> CmdResult<Settings> {
    let (before, after) = state.settings.update(|current| {
        let before = current.clone();
        *current = before.with_ui(settings)?;
        Ok((before, current.clone()))
    })?;
    state.apply_settings_change(&app, &before, &after);
    Ok(after.to_ui())
}

/// `None` clears the password (no unattended access).
#[tauri::command]
pub async fn set_unattended_password(
    app: AppHandle,
    state: State<'_, AppState>,
    password: Option<String>,
) -> CmdResult<()> {
    let hash = match password {
        None => None,
        Some(password) => {
            validate_password(&password)?;
            // argon2id is deliberately slow: keep it off the async workers.
            let hashed = tauri::async_runtime::spawn_blocking(move || kr_session::hash_password(&password)).await;
            match hashed {
                Ok(Ok(hash)) => Some(hash),
                // Details (argon2 / task errors) go to the log, not the UI.
                Ok(Err(e)) => return Err(internal("Could not set the password", e)),
                Err(e) => return Err(internal("Could not set the password", e)),
            }
        }
    };
    let (before, after) = state.settings.update(|current| {
        let before = current.clone();
        current.unattended_password_hash = hash;
        Ok((before, current.clone()))
    })?;
    state.apply_settings_change(&app, &before, &after);
    Ok(())
}

#[tauri::command]
pub async fn get_os_permissions() -> CmdResult<OsPermissions> {
    // Linux on Wayland asks the desktop over D-Bus.
    tauri::async_runtime::spawn_blocking(kr_media::os_permissions)
        .await
        .map_err(|e| internal("Could not read the permissions", e))
}

/// Opens System Settings at the right privacy pane. Asking the OS first
/// registers the app in that list (and shows the one-time system prompt),
/// so the user finds it there. Linux on Wayland has no such page: asking is all there
/// is, and this ends when the user has answered the desktop's question.
#[tauri::command]
pub async fn open_os_permission_settings(kind: PermissionKind) -> CmdResult<()> {
    tauri::async_runtime::spawn_blocking(move || {
        let granted = match kind {
            PermissionKind::ScreenRecording => kr_media::request_screen_recording(),
            PermissionKind::Accessibility => kr_media::request_accessibility(),
        };
        if granted {
            log::info!("{kind:?} permission already granted");
        }
        if cfg!(target_os = "linux") {
            return Ok(());
        }
        kr_media::open_permission_settings(kind).map_err(user_error)
    })
    .await
    .map_err(|e| internal("Could not open System Settings", e))?
}

/// Whether this device lets others control windows that run as administrator (§5.8).
#[tauri::command]
pub async fn get_admin_status() -> CmdResult<AdminStatus> {
    Ok(admin::status())
}

/// Administrator copy: open as administrator every time, without a prompt, or stop that.
#[tauri::command]
pub async fn set_admin_always(on: bool) -> CmdResult<AdminStatus> {
    const FAILED: &str = "Could not change how the app opens";
    tauri::async_runtime::spawn_blocking(move || admin::set_always(on))
        .await
        .map_err(|e| internal(FAILED, e))?
        .map_err(|e| internal(FAILED, e))?;
    Ok(admin::status())
}

/// Windows: start again as administrator after the user agrees in Windows' own
/// prompt, and end this copy (sessions end with it). `always`: from now on open that
/// way without a prompt. `false`: they said No.
#[tauri::command]
pub async fn restart_as_admin(app: AppHandle, window: WebviewWindow, always: bool) -> CmdResult<bool> {
    const FAILED: &str = "Could not restart as administrator";
    if admin::mode() != AdminMode::Available {
        return Err(internal(FAILED, "not available here"));
    }
    #[cfg(windows)]
    let owner = window.hwnd().map_or(0, |hwnd| hwnd.0 as isize);
    #[cfg(not(windows))]
    let owner = {
        let _ = window;
        0
    };
    // Blocks until the user answers.
    let started = tauri::async_runtime::spawn_blocking(move || admin::start_as_admin(owner, always))
        .await
        .map_err(|e| internal(FAILED, e))?
        .map_err(|e| internal(FAILED, e))?;
    if started {
        log::info!("restarting as administrator");
        // The new copy waits for this process to end.
        app.exit(0);
    }
    Ok(started)
}

/// A fixed English message for the UI; the internal detail only goes to the log.
fn internal(message: &str, detail: impl std::fmt::Display) -> String {
    log::error!("{message}: {detail}");
    message.to_string()
}

// ---------------------------------------------------------------- sessions

/// Starts an outgoing session (state "connecting"). A live session to the
/// same peer is returned instead of opening a second one.
#[tauri::command]
pub async fn connect(state: State<'_, AppState>, peer_id: String, password: Option<String>) -> CmdResult<SessionInfo> {
    let target = dto::parse_peer_id(&peer_id)?;
    if target == state.identity.peer_id() {
        state.usage.connect_failed(kr_session::ReasonCode::SelfConnect);
        return Err("You can't connect to this device itself".into());
    }
    let service = state.service()?;
    if let Some(existing) = service
        .sessions()
        .into_iter()
        .find(|s| s.role == kr_session::Role::Viewer && s.peer_id == target && is_live(s.state))
    {
        return Ok(SessionInfo::from(&existing));
    }
    let password = password.filter(|p| !p.is_empty());
    // Through the pinning helper: a device whose key changed fails with
    // reason code "identity_changed".
    let snapshot = state.connect_viewer(target, password)?;
    Ok(SessionInfo::from(&snapshot))
}

#[tauri::command]
pub async fn disconnect(state: State<'_, AppState>, session_id: String) -> CmdResult<()> {
    state.service()?.disconnect(&session_id).map_err(user_error)
}

#[tauri::command]
pub async fn list_sessions(state: State<'_, AppState>) -> CmdResult<Vec<SessionInfo>> {
    let Some(service) = state.service_opt() else { return Ok(Vec::new()) };
    Ok(service.sessions().iter().map(SessionInfo::from).collect())
}

#[tauri::command]
pub async fn submit_password(state: State<'_, AppState>, session_id: String, password: String) -> CmdResult<()> {
    if password.is_empty() {
        return Err("Enter the password".into());
    }
    state.service()?.submit_password(&session_id, password).map_err(user_error)
}

/// Route the session's video to `on_frame` (raw ArrayBuffer packets,
/// ARCHITECTURE §5.3). Re-attaching replaces the previous channel; kr-session
/// sends a keyframe.
#[tauri::command]
pub async fn attach_video(
    state: State<'_, AppState>,
    session_id: SessionId,
    on_frame: Channel<InvokeResponseBody>,
) -> CmdResult<()> {
    let service = state.service()?;
    let peer = service.sessions().into_iter().find(|s| s.id == session_id).map(|s| s.peer_id);
    let route = state.video.install(&session_id, on_frame);
    let sink = video::make_sink(route.clone(), session_id.clone(), peer, Arc::downgrade(&state.0));
    if let Err(e) = service.attach_video(&session_id, sink) {
        state.video.uninstall(&session_id, &route);
        return Err(user_error(e));
    }
    Ok(())
}

#[tauri::command]
pub async fn send_input(state: State<'_, AppState>, session_id: String, events: Vec<InputEvent>) -> CmdResult<()> {
    let events = dto::to_proto_events(events);
    if events.is_empty() {
        return Ok(());
    }
    state.service()?.send_input(&session_id, events).map_err(user_error)
}

#[tauri::command]
pub async fn select_display(state: State<'_, AppState>, session_id: String, index: u32) -> CmdResult<()> {
    state.service()?.select_display(&session_id, index).map_err(user_error)
}

#[tauri::command]
pub async fn set_session_quality(state: State<'_, AppState>, session_id: String, quality: Quality) -> CmdResult<()> {
    state.service()?.set_quality(&session_id, quality.into()).map_err(user_error)
}

/// kr-session emits `session-chat` (`from: "me"`) for the sent message.
#[tauri::command]
pub async fn send_chat(state: State<'_, AppState>, session_id: String, text: String) -> CmdResult<()> {
    if text.trim().is_empty() {
        return Err("The message is empty".into());
    }
    state.service()?.send_chat(&session_id, text).map_err(user_error)
}

#[tauri::command]
pub async fn send_clipboard_text(state: State<'_, AppState>, session_id: String, text: String) -> CmdResult<()> {
    state.service()?.send_clipboard_text(&session_id, text).map_err(user_error)
}

#[tauri::command]
pub async fn set_clipboard_sync(state: State<'_, AppState>, session_id: String, enabled: bool) -> CmdResult<()> {
    state.service()?.set_clipboard_sync(&session_id, enabled).map_err(user_error)
}

// ---------------------------------------------------------------- host side

#[tauri::command]
pub async fn respond_incoming(
    state: State<'_, AppState>,
    request_id: String,
    accept: bool,
    granted: Option<Permissions>,
) -> CmdResult<()> {
    state.service()?.respond_incoming(&request_id, accept, granted.map(Into::into)).map_err(user_error)
}

#[tauri::command]
pub async fn update_session_permissions(
    state: State<'_, AppState>,
    session_id: String,
    granted: Permissions,
) -> CmdResult<()> {
    state.service()?.update_permissions(&session_id, granted.into()).map_err(user_error)
}

// ---------------------------------------------------------------- recent & contacts

#[tauri::command]
pub async fn list_recent(state: State<'_, AppState>) -> CmdResult<Vec<RecentSession>> {
    Ok(recent::sorted(state.recent.get()))
}

#[tauri::command]
pub async fn remove_recent(state: State<'_, AppState>, peer_id: String) -> CmdResult<()> {
    state.recent.modify(|list| recent::remove(list, &peer_id)).map(|_| ())
}

#[tauri::command]
pub async fn list_contacts(state: State<'_, AppState>) -> CmdResult<Vec<Contact>> {
    Ok(state.contacts.get())
}

#[tauri::command]
pub async fn save_contact(state: State<'_, AppState>, contact: Contact) -> CmdResult<Vec<Contact>> {
    let contact = contacts::sanitize(contact)?;
    state.contacts.update(|list| {
        contacts::upsert(list, contact);
        Ok(list.clone())
    })
}

/// Forget the pinned identity key of a peer (after the user confirmed an
/// "identity_changed" warning). The next connection pins the new key.
#[tauri::command]
pub async fn forget_peer_key(state: State<'_, AppState>, peer_id: String) -> CmdResult<()> {
    let peer = dto::parse_peer_id(&peer_id)?;
    state.forget_peer_key(peer)
}

#[tauri::command]
pub async fn delete_contact(state: State<'_, AppState>, peer_id: String) -> CmdResult<Vec<Contact>> {
    state.contacts.modify(|list| contacts::remove(list, &peer_id))?;
    Ok(state.contacts.get())
}

// ---------------------------------------------------------------- file transfer

/// Send files (absolute paths) to the other side of a connected session with
/// file transfer granted: one transfer per path, in order, each also emitted
/// as `file-transfer`. A folder or unreadable path comes back already failed.
#[tauri::command]
pub async fn send_files(
    state: State<'_, AppState>,
    session_id: String,
    paths: Vec<PathBuf>,
) -> CmdResult<Vec<FileTransfer>> {
    send(state.service()?.clone(), session_id, paths).await
}

/// The system's multi-file picker (attached to the calling window), then
/// [`send_files`] with what was chosen; `[]` if the picker was cancelled. Fails
/// before the picker opens when files cannot be sent in this session.
#[tauri::command]
pub async fn choose_files_to_send(
    window: WebviewWindow,
    state: State<'_, AppState>,
    session_id: String,
) -> CmdResult<Vec<FileTransfer>> {
    let service = state.service()?.clone();
    // An empty list only checks the session and the permission.
    service.send_files(&session_id, Vec::new()).map_err(user_error)?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    // The callback form: the picker never blocks an async worker.
    window.dialog().file().set_parent(&window).pick_files(move |picked| {
        let _ = tx.send(picked);
    });
    let Some(picked) = rx.await.ok().flatten() else { return Ok(Vec::new()) };
    let paths: Vec<PathBuf> = picked.into_iter().filter_map(|file| file.into_path().ok()).collect();
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    send(service, session_id, paths).await
}

/// `Service::send_files` reads each path's metadata: off the async workers
/// (a network drive can stall).
async fn send(service: Service, session_id: String, paths: Vec<PathBuf>) -> CmdResult<Vec<FileTransfer>> {
    let sent = tauri::async_runtime::spawn_blocking(move || service.send_files(&session_id, paths))
        .await
        .map_err(|e| internal("Could not send the files", e))?
        .map_err(user_error)?;
    Ok(sent.iter().map(FileTransfer::from).collect())
}

#[tauri::command]
pub async fn cancel_transfer(state: State<'_, AppState>, session_id: String, transfer_id: TransferId) -> CmdResult<()> {
    state.service()?.cancel_transfer(&session_id, transfer_id).map_err(user_error)
}

/// Select a received file in Finder / File Explorer / the file manager. Never
/// opens or runs it.
#[tauri::command]
pub async fn reveal_transfer(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    transfer_id: TransferId,
) -> CmdResult<()> {
    let path = state
        .received_file(&session_id, transfer_id)
        .ok_or_else(|| "This file was not received in this session".to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        if !path.is_file() {
            return Err("The file is no longer in the Downloads folder".to_string());
        }
        app.opener().reveal_item_in_dir(&path).map_err(|e| internal("Could not show the file", e))
    })
    .await
    .map_err(|e| internal("Could not show the file", e))?
}

/// Text for system notifications in the UI's language (Rust holds no prose).
#[tauri::command]
pub async fn set_notification_labels(state: State<'_, AppState>, labels: NotificationLabels) -> CmdResult<()> {
    state.set_notification_labels(labels);
    Ok(())
}

// ---------------------------------------------------------------- updates
// updater.rs. These errors are `UpdateErrorCode` literals, not text.

/// The current update status (the UI asks at start, then follows `update-status`).
#[tauri::command]
pub async fn get_update_status(updates: State<'_, Updates>) -> CmdResult<UpdateStatus> {
    Ok(updates.status())
}

/// Check now. Resolves with the status once the check is over: `up_to_date`, `error`, or
/// `downloading` (then `ready` follows by event). While an update is downloading, ready
/// or installing, resolves at once with that status. Never rejects.
#[tauri::command]
pub async fn check_for_update(updates: State<'_, Updates>) -> CmdResult<UpdateStatus> {
    Ok(updates.check_now().await)
}

/// Install the downloaded update and restart. Rejects with the bare code: "session_active"
/// while any session (viewer or host) is connected, otherwise "failed" (nothing ready,
/// this build cannot be replaced, or the installer failed). On Windows the app exits
/// before replying.
#[tauri::command]
pub async fn install_update(state: State<'_, AppState>, updates: State<'_, Updates>) -> CmdResult<()> {
    let session_active =
        state.service_opt().is_some_and(|service| updater::any_session_connected(&service.sessions()));
    updates.install(session_active).await.map_err(|code| code.as_str().to_string())
}

/// The GitHub release page of the downloaded version (else of this one), in the browser.
/// Opened from Rust: the web view's opener scope stays KOOMPI sites only.
#[tauri::command]
pub async fn open_release_notes(app: AppHandle, updates: State<'_, Updates>) -> CmdResult<()> {
    let failed = || UpdateErrorCode::Failed.as_str().to_string();
    let url = updates.release_notes_url().ok_or_else(failed)?;
    app.opener().open_url(url, None::<&str>).map_err(|e| {
        log::error!("cannot open the release notes: {e}");
        failed()
    })
}

// ---------------------------------------------------------------- menu bar

/// The macOS menu bar in the UI's language, with what the selected tab allows
/// (menu.rs). A no-op on Windows and Linux.
#[tauri::command]
pub async fn set_app_menu(app: AppHandle, menu: crate::menu::AppMenu) -> CmdResult<()> {
    crate::menu::set(&app, &menu).map_err(|e| format!("cannot set the menu bar: {e}"))
}

// ---------------------------------------------------------------- usage counts

/// Settings: what the anonymous usage counts send (usage.rs, ARCHITECTURE §5.6): the next
/// report exactly as it would go out, and today's counts so far.
#[tauri::command]
pub async fn get_usage_report(state: State<'_, AppState>) -> CmdResult<UsagePreview> {
    let meta = usage::Meta {
        version: state.app_version.clone(),
        os: usage::OS.unwrap_or_default(),
        language: state.settings.read(|s| s.language),
    };
    Ok(state.usage.preview(&meta))
}

// ---------------------------------------------------------------- problem reports

/// Report a Problem…: the report exactly as Send would queue it now (problems.rs,
/// ARCHITECTURE §5.7), whether this build sends reports, and how many wait already.
#[tauri::command]
pub async fn preview_problem_report(state: State<'_, AppState>, draft: ProblemDraft) -> CmdResult<ProblemPreview> {
    state.problems.preview(&draft, &problems::facts(&state))
}

/// Validate and queue the report, then try to send what is waiting. `sent` once KOOMPI's
/// admin has it; `queued` when it waits on this computer (offline, the admin busy, or a build
/// that never sends). Rejects with English text when the report breaks a limit or the admin
/// refused it. Never blocked by the usage-counts switch.
#[tauri::command]
pub async fn send_problem_report(state: State<'_, AppState>, draft: ProblemDraft) -> CmdResult<ProblemSendResult> {
    let id = state.problems.submit(&draft, &problems::facts(&state), chrono::Utc::now())?;
    let flushed = state.problems.flush(&state.app_version).await;
    if flushed.sent.contains(&id) {
        return Ok(ProblemSendResult::Sent);
    }
    if let Some((_, error)) = flushed.refused.iter().find(|(refused, _)| *refused == id) {
        return Err(format!("KOOMPI's admin refused the report ({error})"));
    }
    Ok(ProblemSendResult::Queued)
}
