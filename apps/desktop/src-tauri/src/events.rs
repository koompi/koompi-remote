//! Drains kr-session's [`ServiceEvent`]s (on the async runtime) and emits the
//! contract events (`Events` in contract.ts).

use std::collections::HashMap;

use kr_session::{Role, ServiceEvent, SessionId, SessionState, TransferDirection, TransferInfo, TransferState};
use tauri::{AppHandle, Manager, UserAttentionType, WebviewWindow};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::dto::{
    AuthFailed, ChatFrom, ChatMessage, DisplayInfo, FileTransfer, IncomingCancelled, IncomingRequest, OpenChat,
    OpenFiles, SessionClipboard, SessionDisplays, SessionInfo, SessionStats, event, is_live, saved_name,
};
use crate::state::{AppState, emit};

pub async fn pump(app: AppHandle, state: AppState, mut rx: UnboundedReceiver<ServiceEvent>) {
    let mut phases: HashMap<SessionId, SessionState> = HashMap::new();
    while let Some(ev) = rx.recv().await {
        handle(&app, &state, &mut phases, ev);
    }
    log::info!("session service stopped");
}

fn handle(app: &AppHandle, state: &AppState, phases: &mut HashMap<SessionId, SessionState>, ev: ServiceEvent) {
    match ev {
        ServiceEvent::NetStatus(status) => emit(app, event::LOCAL_INFO, state.local_info_for(&status)),
        ServiceEvent::SessionUpdated(snap) => {
            state.usage.session_updated(&snap);
            let previous =
                if is_live(snap.state) { phases.insert(snap.id.clone(), snap.state) } else { phases.remove(&snap.id) };
            if snap.role == Role::Viewer
                && snap.state == SessionState::Connected
                && previous != Some(SessionState::Connected)
            {
                // Before emitting: the UI re-reads `list_recent` on this update.
                state.record_connection(&snap);
                apply_viewer_quality(state, &snap.id);
            }
            if !is_live(snap.state) {
                state.video.forget(&snap.id);
            }
            emit(app, event::SESSION_UPDATED, SessionInfo::from(&snap));
        }
        ServiceEvent::IncomingRequest { request_id, peer_id, peer, requested, expires_ms } => {
            call_attention(app);
            emit(
                app,
                event::INCOMING_REQUEST,
                IncomingRequest {
                    request_id,
                    peer_id: peer_id.to_string(),
                    peer_name: peer.display_name,
                    peer_os: peer.os,
                    requested: requested.into(),
                    expires_ms,
                },
            );
        }
        ServiceEvent::IncomingCancelled { request_id } => {
            emit(app, event::INCOMING_CANCELLED, IncomingCancelled { request_id })
        }
        ServiceEvent::Displays { session_id, displays, active } => emit(
            app,
            event::SESSION_DISPLAYS,
            SessionDisplays { session_id, displays: displays.iter().map(DisplayInfo::from).collect(), active },
        ),
        ServiceEvent::Stats { session_id, fps, kbps, latency_ms } => {
            emit(app, event::SESSION_STATS, SessionStats { session_id, fps, kbps, latency_ms })
        }
        ServiceEvent::Chat { session_id, from_me, text, ts_ms } => {
            if !from_me {
                notify_chat(app, state, &session_id, &text);
            }
            emit(
                app,
                event::SESSION_CHAT,
                ChatMessage { session_id, from: if from_me { ChatFrom::Me } else { ChatFrom::Peer }, text, ts: ts_ms },
            )
        }
        ServiceEvent::Clipboard { session_id, text } => {
            emit(app, event::SESSION_CLIPBOARD, SessionClipboard { session_id, text })
        }
        // Host: a wrong unattended-access password (every guess; lockouts included).
        ServiceEvent::AuthFailed { peer_id, peer_name, failures, locked_until_ms } => {
            log::warn!("wrong unattended-access password from {peer_id} ({failures} in a row)");
            emit(
                app,
                event::AUTH_FAILED,
                AuthFailed { peer_id: peer_id.to_string(), peer_name, failures, locked_until_ms },
            )
        }
        // Created, every state change, and progress (at most every 250 ms).
        ServiceEvent::Transfer(info) => {
            if info.direction == TransferDirection::Receive && info.state == TransferState::Done {
                if let Some(path) = &info.saved_path {
                    state.remember_received(&info.session_id, info.transfer_id, path.clone());
                }
                notify_file_received(app, state, &info);
            }
            emit(app, event::FILE_TRANSFER, FileTransfer::from(&info))
        }
        // No contract event yet: surfaced in the log only.
        ServiceEvent::ServerError { message } => log::warn!("rendezvous server error: {message}"),
        other => log::debug!("unhandled service event: {other:?}"),
    }
}

/// The viewer's quality setting is the initial quality of its sessions (the
/// UI's toolbar starts from it); the host starts at its own default.
fn apply_viewer_quality(state: &AppState, session_id: &str) {
    let Some(service) = state.service_opt() else { return };
    let quality = state.settings.read(|s| s.quality);
    if let Err(e) = service.set_quality(session_id, quality.into()) {
        log::debug!("initial quality not applied: {e}");
    }
}

/// Key of the session id in a chat notification's `extra` (read back by
/// [`on_notification_action`]).
const CHAT_SESSION: &str = "chatSession";
/// Same for a "file received" notification.
const FILES_SESSION: &str = "filesSession";

/// A message from the other side while this window is minimized or behind
/// other windows, where the UI's toast cannot be seen (the person being helped
/// usually minimizes KOOMPI Remote): a system notification, titled with the
/// sender's name, and a taskbar flash / Dock bounce. The window is not brought
/// forward, unlike for an incoming request: on the computer being controlled
/// it would cover what the helper is working on. Clicking the notification
/// opens the chat ([`on_notification_action`]).
fn notify_chat(app: &AppHandle, state: &AppState, session_id: &SessionId, text: &str) {
    let Some(window) = unseen_window(app) else { return };
    notify(app, state, &window, session_id, text, CHAT_SESSION);
}

/// A file was saved while this window is minimized or behind other windows:
/// like [`notify_chat`], with the UI's `fileReceived` text naming the saved
/// file. Clicking it opens the session's Files panel.
fn notify_file_received(app: &AppHandle, state: &AppState, info: &TransferInfo) {
    let Some(window) = unseen_window(app) else { return };
    let file = saved_name(info).unwrap_or_else(|| info.name.clone());
    notify(app, state, &window, &info.session_id, &state.file_received_text(&file), FILES_SESSION);
}

/// The main window when the user cannot see it (minimized or not focused).
fn unseen_window(app: &AppHandle) -> Option<WebviewWindow> {
    let window = app.get_webview_window("main")?;
    let seen = window.is_focused().unwrap_or(false) && !window.is_minimized().unwrap_or(false);
    (!seen).then_some(window)
}

/// A system notification titled with the session's peer, carrying the session
/// id under `key` for [`on_notification_action`], and a taskbar flash / Dock
/// bounce.
fn notify(app: &AppHandle, state: &AppState, window: &WebviewWindow, session_id: &str, body: &str, key: &str) {
    let sender = state
        .service_opt()
        .and_then(|service| service.sessions().into_iter().find(|snap| snap.id == session_id))
        .map(|snap| sender_title(snap.peer_name.as_deref(), &snap.peer_id.to_string()));
    let mut notification = app.notification().builder().body(body).extra(key, session_id);
    if let Some(sender) = sender {
        notification = notification.title(sender);
    }
    if let Err(e) = notification.show() {
        log::warn!("notification not shown: {e}");
    }
    let _ = window.request_user_attention(Some(UserAttentionType::Informational));
}

/// The sender as a notification title: the device's name, else its ID in
/// groups of three ("123 456 789"). No app text, so nothing to translate.
fn sender_title(peer_name: Option<&str>, peer_id: &str) -> String {
    match peer_name.map(str::trim) {
        Some(name) if !name.is_empty() => name.to_string(),
        _ if peer_id.len() == 9 && peer_id.bytes().all(|b| b.is_ascii_digit()) => {
            format!("{} {} {}", &peer_id[..3], &peer_id[3..6], &peer_id[6..])
        }
        _ => peer_id.to_string(),
    }
}

/// A click on a notification: bring the window forward and tell the UI to
/// open that session's chat (`open-chat`) or Files panel (`open-files`).
pub fn on_notification_action(app: &AppHandle, performed: &tauri_plugin_notification::ActionPerformed) {
    if performed.action_id() != "tap" {
        return;
    }
    show_window(app);
    let Some(extra) = performed.notification().map(|n| n.extra()) else { return };
    let session = |key: &str| extra.get(key).and_then(|v| v.as_str()).map(str::to_string);
    if let Some(session_id) = session(CHAT_SESSION) {
        emit(app, event::OPEN_CHAT, OpenChat { session_id });
    } else if let Some(session_id) = session(FILES_SESSION) {
        emit(app, event::OPEN_FILES, OpenFiles { session_id });
    }
}

/// Unminimize, show and focus the main window.
pub fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Someone wants to control this device: surface the window so the user sees
/// the accept prompt within its 30 s timeout.
fn call_attention(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.request_user_attention(Some(UserAttentionType::Critical));
    }
}

#[cfg(test)]
mod tests {
    use super::sender_title;

    #[test]
    fn chat_notification_is_titled_with_the_sender() {
        assert_eq!(sender_title(Some("Office iMac"), "123456789"), "Office iMac");
        assert_eq!(sender_title(Some("  Dara's PC "), "123456789"), "Dara's PC");
        assert_eq!(sender_title(None, "123456789"), "123 456 789");
        assert_eq!(sender_title(Some("   "), "123456789"), "123 456 789");
        assert_eq!(sender_title(None, "12345"), "12345");
    }
}
