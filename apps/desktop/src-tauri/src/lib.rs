//! KOOMPI Remote desktop shell: wires kr-session to the React UI through the
//! bridge contract (`apps/desktop/src/lib/bridge/contract.ts`,
//! docs/ARCHITECTURE.md §5).
//!
//! * Data dir: `kr_session::default_data_dir(KR_PROFILE)`, shared with kr-cli
//!   (`identity.key`, `settings.json`, `contacts.json`, `recent.json`, `window.json`).
//! * Received files: the user's Downloads folder (never opened or run).
//! * Updates: updater.rs (tauri-plugin-updater, used from Rust only).
//! * Anonymous usage counts: usage.rs (`usage.json`, weekly report to KOOMPI's admin).
//! * Problem reports: problems.rs (`problems.json`, a queue sent to KOOMPI's admin).
//! * Threads: commands are async (async runtime), the event pump is a task,
//!   video sinks run on kr-session's tasks; the main thread only runs the UI.

mod admin;
mod appimage;
mod commands;
mod contacts;
mod dto;
mod events;
mod known_keys;
mod menu;
mod platform;
mod problems;
mod recent;
mod settings;
mod state;
mod store;
mod thumbnail;
mod updater;
mod usage;
mod video;
mod window;

use std::sync::Arc;

use kr_session::{Backends, Identity, Service, ServiceConfig};
use tauri::Manager;
use tauri_plugin_notification::NotificationExt;

use crate::state::{AppState, Stores};

const APP_NAME: &str = "KOOMPI Remote";

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut context = tauri::generate_context!();
    #[cfg(windows)]
    let mut always_error: Option<String> = None;
    #[cfg(windows)]
    {
        if let Some(code) = admin::setup_command() {
            std::process::exit(code);
        }
        admin::remove_old_copy();
        admin::wait_for_previous();
        if admin::is_admin() {
            if let Err(e) = admin::prepare_admin_copy() {
                always_error = Some(e);
            }
            // `setup` opens the window instead, with its own WebView2 folder.
            context.config_mut().app.windows[0].create = false;
        } else if matches!(platform::profile_from_env(), Ok(None))
            && (admin::hand_over_to_admin_copy(&context.config().identifier)
                || admin::start_through_task(&context.config().identifier))
        {
            return;
        }
    }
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
        // Automatic updates (updater.rs), from Rust only: no `updater:` permission either.
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
            #[cfg(windows)]
            if let Some(e) = always_error {
                log::error!("cannot always open as administrator: {e}");
            }
            setup(app).map_err(Into::into)
        })
        .on_menu_event(menu::on_event)
        .invoke_handler(tauri::generate_handler![
            commands::get_local_info,
            commands::get_settings,
            commands::update_settings,
            commands::set_unattended_password,
            commands::get_os_permissions,
            commands::open_os_permission_settings,
            commands::get_admin_status,
            commands::set_admin_always,
            commands::restart_as_admin,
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
            commands::get_update_status,
            commands::check_for_update,
            commands::install_update,
            commands::open_release_notes,
            commands::get_usage_report,
            commands::preview_problem_report,
            commands::send_problem_report,
        ])
        .build(context)
        .expect("error while building the KOOMPI Remote app");

    app.run(|handle, event| {
        if let tauri::RunEvent::Exit = event {
            // ⌘Q on macOS and an update's restart quit without closing the window first.
            window::save(handle);
            if let Some(state) = handle.try_state::<AppState>() {
                log::info!("shutting down");
                state.usage.shutdown();
                state.shutdown();
            }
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
    // Linux on Wayland: remember that the user allowed sharing the screen.
    #[cfg(target_os = "linux")]
    {
        let id = app.config().identifier.clone();
        appimage::add_to_menu(&id);
        kr_media::portal::init(data_dir.clone(), Some(id));
    }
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
    // First check 10 s from now, then every 6 hours (ARCHITECTURE §5.5).
    app.manage(updater::Updates::start(app.handle()));
    // Usage counts: a minute ticker, and a report about once a week (ARCHITECTURE §5.6).
    usage::spawn(state.clone());
    // Problem reports waiting in the queue: 10 s from now, then about every hour (§5.7).
    problems::spawn(state.clone());
    if let Some(target) = launch_target(std::env::args().skip(1)) {
        spawn_connect(state.clone(), target);
    }
    // Clicking a chat notification opens that chat (events::notify_chat).
    let handle = app.handle().clone();
    let _ = app.notification().on_action(move |performed| events::on_notification_action(&handle, performed));
    if let Some(events) = events {
        tauri::async_runtime::spawn(events::pump(app.handle().clone(), state, events));
    }

    #[cfg(windows)]
    if admin::is_admin() {
        log::info!("running as administrator");
        admin::accept_second_starts(&app.config().identifier);
        open_admin_window(app)?;
    }

    if let Some(window) = app.get_webview_window("main") {
        // Where it was closed, fitted to the screen; shows the window (window.rs).
        window::place(&window, &data_dir);
        if let Some(profile) = &profile {
            // Tell two local instances apart (ARCHITECTURE §5.4).
            let _ = window.set_title(&format!("{APP_NAME} ({profile})"));
        }
    }
    Ok(())
}

/// The main window of an administrator copy. WebView2 cannot share a data folder
/// between a normal and an administrator browser process, and the old copy's may
/// still be closing, so this one gets its own (it only holds caches).
#[cfg(windows)]
fn open_admin_window(app: &tauri::App) -> Result<(), String> {
    let folder = app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("admin");
    tauri::WebviewWindowBuilder::from_config(app.handle(), &app.config().app.windows[0])
        .and_then(|window| window.data_directory(folder).build())
        .map(|_| ())
        .map_err(|e| format!("cannot open the window: {e}"))
}

/// Keep the whole window on screen. The window opens at 1180×760 points, but
/// a 1920×1080 laptop at 150% scaling has about 690 points above the Windows
/// taskbar, which would hide the bottom of the window (the session toolbar).
/// Shrinks the window to the monitor's work area (lowering the minimum size
/// only when the screen is smaller than it) and centres it there.
fn fit_window_to_screen(window: &tauri::WebviewWindow) {
    let monitor = match window.current_monitor() {
        Ok(Some(monitor)) => monitor,
        _ => match window.primary_monitor() {
            Ok(Some(monitor)) => monitor,
            _ => return,
        },
    };
    let (Ok(outer), Ok(inner), Ok(position)) = (window.outer_size(), window.inner_size(), window.outer_position())
    else {
        return;
    };
    let area = monitor.work_area();
    let area = Rect { x: area.position.x, y: area.position.y, width: area.size.width, height: area.size.height };
    let current = Rect { x: position.x, y: position.y, width: outer.width, height: outer.height };
    let frame = (outer.width.saturating_sub(inner.width), outer.height.saturating_sub(inner.height));
    let min = window.scale_factor().map(|scale| {
        let (width, height) = MIN_WINDOW;
        ((f64::from(width) * scale).round() as u32, (f64::from(height) * scale).round() as u32)
    });
    let Some(fit) = fit_in(area, current, frame) else { return };
    log::info!("window {current:?} does not fit the work area {area:?}; now {fit:?}");
    if let Ok((min_width, min_height)) = min {
        let (width, height) = fit.inner;
        if width < min_width || height < min_height {
            let _ = window.set_min_size(Some(tauri::PhysicalSize::new(width.min(min_width), height.min(min_height))));
        }
    }
    let _ = window.set_size(tauri::PhysicalSize::new(fit.inner.0, fit.inner.1));
    let _ = window.set_position(tauri::PhysicalPosition::new(fit.x, fit.y));
}

/// `minWidth` / `minHeight` of the main window in tauri.conf.json (points).
const MIN_WINDOW: (u32, u32) = (900, 600);

/// A rectangle in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rect {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

/// Where a window goes to fit inside the work area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fit {
    x: i32,
    y: i32,
    /// Inner (content) size.
    inner: (u32, u32),
}

/// `None` when `window` (outer rectangle; `frame` = outer − inner size) is
/// already inside `area`. Otherwise the window shrunk to fit if it is too big
/// and centred in `area`.
fn fit_in(area: Rect, window: Rect, frame: (u32, u32)) -> Option<Fit> {
    let inside = window.x >= area.x
        && window.y >= area.y
        && i64::from(window.x) + i64::from(window.width) <= i64::from(area.x) + i64::from(area.width)
        && i64::from(window.y) + i64::from(window.height) <= i64::from(area.y) + i64::from(area.height);
    if inside || area.width == 0 || area.height == 0 {
        return None;
    }
    let width = window.width.min(area.width);
    let height = window.height.min(area.height);
    let centre = |start: i32, room: u32, size: u32| start.saturating_add(((room - size) / 2) as i32);
    Some(Fit {
        x: centre(area.x, area.width, width),
        y: centre(area.y, area.height, height),
        inner: (width.saturating_sub(frame.0).max(1), height.saturating_sub(frame.1).max(1)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect { x, y, width, height }
    }

    #[test]
    fn a_window_that_fits_stays_put() {
        // 1920×1080 at 100%: work area above a 48 px taskbar.
        let area = rect(0, 0, 1920, 1032);
        assert_eq!(fit_in(area, rect(370, 145, 1196, 799), (16, 39)), None);
    }

    #[test]
    fn a_window_taller_than_the_work_area_is_shrunk_and_centred() {
        // 1920×1080 at 150%: 1180×760 points is 1770×1140 px + frame, the
        // work area is 1920×1008 px; centred on the monitor it starts above it.
        let area = rect(0, 0, 1920, 1008);
        let fit = fit_in(area, rect(63, -66, 1794, 1212), (24, 72)).unwrap();
        assert_eq!(fit, Fit { x: 63, y: 0, inner: (1770, 936) });
    }

    #[test]
    fn a_window_partly_below_the_taskbar_is_moved_up() {
        let area = rect(0, 0, 1366, 728);
        let fit = fit_in(area, rect(100, 40, 1196, 700), (16, 39)).unwrap();
        assert_eq!(fit, Fit { x: 85, y: 14, inner: (1180, 661) });
    }

    #[test]
    fn work_areas_on_a_second_monitor_count_from_its_origin() {
        let area = rect(-1366, 200, 1366, 728);
        let fit = fit_in(area, rect(-1300, 150, 1196, 799), (16, 39)).unwrap();
        assert_eq!(fit, Fit { x: -1281, y: 200, inner: (1180, 689) });
    }

    #[test]
    fn the_windows_installer_shows_the_app_icon() {
        // Without it NSIS uses its generic installer icon for the setup .exe.
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json is JSON");
        let icon = conf["bundle"]["windows"]["nsis"]["installerIcon"].as_str().expect("installerIcon is set");
        assert_eq!(icon, "icons/icon.ico");
        assert!(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(icon).is_file());
    }

    #[test]
    fn the_windows_setup_installs_in_program_files_and_asks_about_administrator_apps() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json is JSON");
        let nsis = &conf["bundle"]["windows"]["nsis"];
        // Anywhere else a normal program could replace the app that runs as administrator.
        assert_eq!(nsis["installMode"], "perMachine");
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let hooks = std::fs::read(folder.join(nsis["installerHooks"].as_str().expect("installerHooks is set"))).unwrap();
        assert!(hooks.starts_with(b"\xEF\xBB\xBF"), "NSIS needs the BOM to read the Khmer");
    }

    #[test]
    fn min_window_matches_the_config() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("tauri.conf.json is JSON");
        let window = &conf["app"]["windows"][0];
        assert_eq!(window["minWidth"].as_u64(), Some(u64::from(MIN_WINDOW.0)));
        assert_eq!(window["minHeight"].as_u64(), Some(u64::from(MIN_WINDOW.1)));
    }
}
