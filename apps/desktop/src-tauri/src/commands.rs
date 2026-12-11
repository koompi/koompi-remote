//! Tauri commands: exactly the `Commands` map of
//! `apps/desktop/src/lib/bridge/contract.ts`. JS passes camelCase args, Tauri
//! maps them onto these snake_case parameters. Errors are user-facing strings.
//!
//! Every command is `async`, so it runs on the async runtime, never on the
//! main (UI) thread.

use std::sync::Arc;

use kr_media::{OsPermissions, PermissionKind};
use kr_session::SessionId;
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, State};

use crate::dto::{
    self, Contact, InputEvent, LocalInfo, Permissions, Quality, RecentSession, SessionInfo, Settings, is_live,
};
use crate::settings::validate_password;
use crate::state::{AppState, user_error};
use crate::{contacts, recent, video};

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
    Ok(kr_media::os_permissions())
}

/// Opens System Settings at the right privacy pane. Asking the OS first
/// registers the app in that list (and shows the one-time system prompt),
/// so the user finds it there.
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
        kr_media::open_permission_settings(kind).map_err(user_error)
    })
    .await
    .map_err(|e| internal("Could not open System Settings", e))?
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

// ---------------------------------------------------------------- menu bar

/// The macOS menu bar in the UI's language, with what the selected tab allows
/// (menu.rs). A no-op on Windows and Linux.
#[tauri::command]
pub async fn set_app_menu(app: AppHandle, menu: crate::menu::AppMenu) -> CmdResult<()> {
    crate::menu::set(&app, &menu).map_err(|e| format!("cannot set the menu bar: {e}"))
}
