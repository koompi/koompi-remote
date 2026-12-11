//! KOOMPI Remote desktop shell: wires kr-session to the React UI through the
//! bridge contract (`apps/desktop/src/lib/bridge/contract.ts`,
//! docs/ARCHITECTURE.md §5).
//!
//! * Data dir: `kr_session::default_data_dir(KR_PROFILE)`, shared with kr-cli
//!   (`identity.key`, `settings.json`, `contacts.json`, `recent.json`).
//! * Received files: the user's Downloads folder (never opened or run).
//! * Threads: commands are async (async runtime), the event pump is a task,
//!   video sinks run on kr-session's tasks; the main thread only runs the UI.

mod commands;
mod contacts;
mod dto;
mod events;
mod known_keys;
mod menu;
mod platform;
mod recent;
mod settings;
mod state;
mod store;
mod thumbnail;
mod video;

use std::sync::Arc;

use kr_session::{Backends, Identity, Service, ServiceConfig};
use tauri::Manager;
use tauri_plugin_notification::NotificationExt;

use crate::state::{AppState, Stores};

const APP_NAME: &str = "KOOMPI Remote";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut builder = tauri::Builder::default();
    // One KOOMPI Remote per device: a second start (the desktop icon clicked
    // while the app is minimized, or Windows relaunching it for a chat
    // notification clicked in the Action Center) brings the running window
    // forward instead of registering the same ID twice. Registered first, as
    // the plugin asks. Not with KR_PROFILE: two local instances are how
    // sessions are tried on one machine (ARCHITECTURE §5.4).
    if matches!(platform::profile_from_env(), Ok(None)) {
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            events::show_window(app);
            if let (Some(target), Some(state)) = (launch_target(argv.iter().skip(1)), app.try_state::<AppState>()) {
                spawn_connect(state.inner().clone(), target);
            }
        }));
    }
    let app = builder
        .plugin(tauri_plugin_log::Builder::default().level(log::LevelFilter::Info).build())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        // The file picker of `choose_files_to_send`, opened from Rust only:
        // no `dialog:` permission is granted to the web view.
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| setup(app).map_err(Into::into))
        .on_menu_event(menu::on_event)
        .invoke_handler(tauri::generate_handler![
            commands::get_local_info,
            commands::get_settings,
            commands::update_settings,
            commands::set_unattended_password,
            commands::get_os_permissions,
            commands::open_os_permission_settings,
            commands::connect,
            commands::disconnect,
            commands::list_sessions,
            commands::submit_password,
            commands::attach_video,
            commands::send_input,
            commands::select_display,
            commands::set_session_quality,
            commands::send_chat,
            commands::send_clipboard_text,
            commands::set_clipboard_sync,
            commands::respond_incoming,
            commands::update_session_permissions,
            commands::list_recent,
            commands::remove_recent,
            commands::list_contacts,
            commands::save_contact,
            commands::delete_contact,
            commands::forget_peer_key,
            commands::set_app_menu,
            commands::send_files,
            commands::choose_files_to_send,
            commands::cancel_transfer,
            commands::reveal_transfer,
            commands::set_notification_labels,
        ])
        .build(tauri::generate_context!())
        .expect("error while building the KOOMPI Remote app");

    app.run(|handle, event| {
        if let tauri::RunEvent::Exit = event
            && let Some(state) = handle.try_state::<AppState>()
        {
            log::info!("shutting down");
            state.shutdown();
        }
    });
}

/// `koompi-remote 123456789` (or `123 456 789`) connects to that device on
/// launch, like AnyDesk's command-line address; given to a second start, the
/// running app connects. The UI picks the session up via `list_sessions` /
/// `session-updated` and opens its tab.
fn launch_target<S: AsRef<str>>(mut args: impl Iterator<Item = S>) -> Option<kr_session::PeerId> {
    args.find_map(|a| a.as_ref().parse::<kr_session::PeerId>().ok())
}

fn spawn_connect(state: AppState, target: kr_session::PeerId) {
    let Some(service) = state.service_opt().cloned() else { return };
    tauri::async_runtime::spawn(async move {
        // Registration with the rendezvous server takes a moment after start.
        for _ in 0..75 {
            if matches!(service.net_status(), kr_session::NetStatus::Online(_)) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        }
        // Same pinned-key path as the UI's `connect`.
        match state.connect_viewer(target, None) {
            Ok(snap) => log::info!("launch argument: connecting to {target} (session {})", snap.id),
            Err(e) => log::warn!("launch argument: cannot connect to {target}: {e}"),
        }
    });
}

/// Where received files are saved: the user's Downloads folder, else
/// `~/Downloads`, else `Downloads` in the data dir. Created with the first file.
fn downloads_dir(app: &tauri::App, data_dir: &std::path::Path) -> std::path::PathBuf {
    let paths = app.path();
    paths
        .download_dir()
        .or_else(|_| paths.home_dir().map(|home| home.join("Downloads")))
        .unwrap_or_else(|_| data_dir.join("Downloads"))
}

fn setup(app: &mut tauri::App) -> Result<(), String> {
    let profile = platform::profile_from_env()?;
    let data_dir = kr_session::default_data_dir(profile.as_deref());
    // First: creates the data dir with private permissions.
    let identity = Identity::load_or_create(&data_dir.join("identity.key"))
        .map_err(|e| format!("cannot load the device identity in {}: {e}", data_dir.display()))?;
    let identity = Arc::new(identity);
    log::info!("data dir {} (profile {:?}), device {}", data_dir.display(), profile, identity.peer_id());

    let stores = Stores::open(&data_dir);
    let settings = stores.settings.get();
    let os = kr_session::os_description();
    let app_version = app.package_info().version.to_string();
    let downloads = downloads_dir(app, &data_dir);
    log::info!("received files go to {}", downloads.display());

    let started = Backends::system().map_err(|e| e.to_string()).map(|backends| {
        let cfg = ServiceConfig {
            server: settings.server.clone(),
            identity: identity.clone(),
            local: settings.peer_info(&os, &app_version),
            host: settings.host_policy(),
            downloads,
        };
        // Service::start spawns its tasks on the current Tokio runtime: Tauri's.
        let _runtime = tauri::async_runtime::handle().inner().enter();
        Service::start(cfg, backends)
    });
    let (service, events) = match started {
        Ok((service, events)) => (Ok(service), Some(events)),
        Err(e) => {
            log::error!("session service unavailable: {e}");
            (Err(e), None)
        }
    };

    let state = AppState::new(identity, os, app_version, stores, service);
    app.manage(state.clone());
    if let Some(target) = launch_target(std::env::args().skip(1)) {
        spawn_connect(state.clone(), target);
    }
    // Clicking a chat notification opens that chat (events::notify_chat).
    let handle = app.handle().clone();
    let _ = app.notification().on_action(move |performed| events::on_notification_action(&handle, performed));
    if let Some(events) = events {
        tauri::async_runtime::spawn(events::pump(app.handle().clone(), state, events));
    }

    if let Some(profile) = &profile
        && let Some(window) = app.get_webview_window("main")
    {
        // Tell two local instances apart (ARCHITECTURE §5.4).
        let _ = window.set_title(&format!("{APP_NAME} ({profile})"));
    }
    Ok(())
}
