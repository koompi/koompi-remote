//! Drains kr-session's [`ServiceEvent`]s (on the async runtime) and emits the
//! contract events (`Events` in contract.ts).

use std::collections::HashMap;

use kr_session::{Role, ServiceEvent, SessionId, SessionState};
use tauri::{AppHandle, Manager, UserAttentionType};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::dto::{
    AuthFailed, ChatFrom, ChatMessage, DisplayInfo, IncomingCancelled, IncomingRequest, SessionClipboard,
    SessionDisplays, SessionInfo, SessionStats, event, is_live,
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
        ServiceEvent::Chat { session_id, from_me, text, ts_ms } => emit(
            app,
            event::SESSION_CHAT,
            ChatMessage { session_id, from: if from_me { ChatFrom::Me } else { ChatFrom::Peer }, text, ts: ts_ms },
        ),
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

/// Someone wants to control this device: surface the window so the user sees
/// the accept prompt within its 30 s timeout.
fn call_attention(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.request_user_attention(Some(UserAttentionType::Critical));
    }
}
