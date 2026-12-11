//! The macOS menu bar (Apple HIG: The menu bar). Every command in it is one the
//! window already offers; the menu makes them findable and gives them the
//! standard shortcuts.
//!
//! * Labels come from the UI (`i18n/{km,en}.ts`), like every other user-facing
//!   string, so the menu follows the app's language. The UI sends them again
//!   whenever the language or the selected tab changes, and the menu is rebuilt.
//! * Custom items emit `menu-command` with their id ([`MenuCommand`] in
//!   contract.ts); the UI runs the same action as the matching button. Two are
//!   handled here because they are about the app, not the UI: Close Window and
//!   Report a Problem.
//! * Until the UI has sent its labels, Tauri's default macOS menu (English) stands.
//! * Windows and Linux get no menu bar: `set_app_menu` does nothing there.

use serde::Deserialize;
use tauri::AppHandle;

/// Every label the menu shows, in the UI's language.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct MenuLabels {
    pub about: String,
    pub settings: String,
    pub services: String,
    pub hide: String,
    pub hide_others: String,
    pub show_all: String,
    pub quit: String,
    pub file: String,
    pub connect: String,
    pub add_device: String,
    pub close_window: String,
    pub edit: String,
    pub undo: String,
    pub redo: String,
    pub cut: String,
    pub copy: String,
    pub paste: String,
    pub select_all: String,
    pub view: String,
    pub home: String,
    pub products: String,
    pub previous_tab: String,
    pub next_tab: String,
    pub full_screen: String,
    pub session: String,
    pub screen: String,
    pub keyboard: String,
    pub files: String,
    pub chat: String,
    pub release_keyboard: String,
    pub end_session: String,
    pub window: String,
    pub minimize: String,
    pub zoom: String,
    pub bring_all_to_front: String,
    pub help: String,
    pub report_problem: String,
}

/// What the UI sends: the labels, and what the selected tab allows. Items that
/// can't act are disabled, never hidden (HIG: always show the same items).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct AppMenu {
    pub labels: MenuLabels,
    /// A viewer session's tab is selected: End Session.
    pub session_tab: bool,
    /// ...and that session is connected: Screen, Keyboard, Files, Chat, Release Keyboard.
    pub session_live: bool,
    /// At least one session tab is open: Previous Tab, Next Tab.
    pub has_tabs: bool,
}

/// Item ids. Those the UI handles are the `MenuCommand` union in contract.ts.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod id {
    pub const ABOUT: &str = "about";
    pub const SETTINGS: &str = "settings";
    pub const CONNECT: &str = "connect";
    pub const ADD_DEVICE: &str = "add-device";
    pub const SHOW_HOME: &str = "show-home";
    pub const SHOW_PRODUCTS: &str = "show-products";
    pub const PREVIOUS_TAB: &str = "previous-tab";
    pub const NEXT_TAB: &str = "next-tab";
    pub const SESSION_SCREEN: &str = "session-screen";
    pub const SESSION_KEYS: &str = "session-keys";
    pub const SESSION_FILES: &str = "session-files";
    pub const SESSION_CHAT: &str = "session-chat";
    pub const RELEASE_KEYBOARD: &str = "release-keyboard";
    pub const END_SESSION: &str = "end-session";
    /// Handled in Rust.
    pub const CLOSE_WINDOW: &str = "close-window";
    pub const REPORT_PROBLEM: &str = "report-problem";

    /// Everything the UI handles.
    pub const UI: [&str; 14] = [
        ABOUT,
        SETTINGS,
        CONNECT,
        ADD_DEVICE,
        SHOW_HOME,
        SHOW_PRODUCTS,
        PREVIOUS_TAB,
        NEXT_TAB,
        SESSION_SCREEN,
        SESSION_KEYS,
        SESSION_FILES,
        SESSION_CHAT,
        RELEASE_KEYBOARD,
        END_SESSION,
    ];
}

/// The `menu-command` event payload.
#[derive(Debug, Clone, serde::Serialize)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct MenuCommandEvent {
    pub command: &'static str,
}

#[cfg(target_os = "macos")]
const REPORT_PROBLEM_URL: &str = "https://github.com/koompi/koompi-remote/issues";

/// Builds the menu from the UI's labels and sets it on the app (macOS only).
#[cfg(target_os = "macos")]
pub fn set(app: &AppHandle, menu: &AppMenu) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};

    let l = &menu.labels;
    // muda reads a single `&` as a Windows-style mnemonic marker and drops it,
    // even on macOS ("Screen & Quality…" showed as "Screen  Quality…").
    let t = |label: &str| escape_mnemonics(label);
    let item = |id: &str, text: &str, enabled: bool, accelerator: Option<&str>| {
        MenuItem::with_id(app, id, t(text), enabled, accelerator)
    };
    let sep = || PredefinedMenuItem::separator(app);
    let live = menu.session_live;

    // The first submenu is the app menu; macOS titles it with the app's name.
    let app_menu = Submenu::with_items(
        app,
        "KOOMPI Remote",
        true,
        &[
            &item(id::ABOUT, &l.about, true, None)?,
            &sep()?,
            &item(id::SETTINGS, &l.settings, true, Some("CmdOrCtrl+,"))?,
            &sep()?,
            &PredefinedMenuItem::services(app, Some(&t(&l.services)))?,
            &sep()?,
            &PredefinedMenuItem::hide(app, Some(&t(&l.hide)))?,
            &PredefinedMenuItem::hide_others(app, Some(&t(&l.hide_others)))?,
            &PredefinedMenuItem::show_all(app, Some(&t(&l.show_all)))?,
            &sep()?,
            &PredefinedMenuItem::quit(app, Some(&t(&l.quit)))?,
        ],
    )?;

    // ⌘L like Safari's Open Location; ⌘W is End Session (Safari's Close Tab),
    // so Close Window takes ⇧⌘W, as in Safari.
    let file = Submenu::with_items(
        app,
        t(&l.file),
        true,
        &[
            &item(id::CONNECT, &l.connect, true, Some("CmdOrCtrl+L"))?,
            &item(id::ADD_DEVICE, &l.add_device, true, None)?,
            &sep()?,
            &item(id::CLOSE_WINDOW, &l.close_window, true, Some("Shift+CmdOrCtrl+W"))?,
        ],
    )?;

    // Without these, ⌘C / ⌘V / ⌘A don't reach text fields on macOS.
    let edit = Submenu::with_items(
        app,
        t(&l.edit),
        true,
        &[
            &PredefinedMenuItem::undo(app, Some(&t(&l.undo)))?,
            &PredefinedMenuItem::redo(app, Some(&t(&l.redo)))?,
            &sep()?,
            &PredefinedMenuItem::cut(app, Some(&t(&l.cut)))?,
            &PredefinedMenuItem::copy(app, Some(&t(&l.copy)))?,
            &PredefinedMenuItem::paste(app, Some(&t(&l.paste)))?,
            &PredefinedMenuItem::select_all(app, Some(&t(&l.select_all)))?,
        ],
    )?;

    let view = Submenu::with_items(
        app,
        t(&l.view),
        true,
        &[
            &item(id::SHOW_HOME, &l.home, true, Some("CmdOrCtrl+1"))?,
            &item(id::SHOW_PRODUCTS, &l.products, true, None)?,
            &item(id::PREVIOUS_TAB, &l.previous_tab, menu.has_tabs, Some("Shift+CmdOrCtrl+["))?,
            &item(id::NEXT_TAB, &l.next_tab, menu.has_tabs, Some("Shift+CmdOrCtrl+]"))?,
            &sep()?,
            &PredefinedMenuItem::fullscreen(app, Some(&t(&l.full_screen)))?,
        ],
    )?;

    // The session's own commands, the dock's buttons in the dock's order.
    let session = Submenu::with_items(
        app,
        t(&l.session),
        true,
        &[
            &item(id::SESSION_SCREEN, &l.screen, live, None)?,
            &item(id::SESSION_KEYS, &l.keyboard, live, None)?,
            &item(id::SESSION_FILES, &l.files, live, None)?,
            &item(id::SESSION_CHAT, &l.chat, live, None)?,
            &sep()?,
            &item(id::RELEASE_KEYBOARD, &l.release_keyboard, live, None)?,
            &sep()?,
            &item(id::END_SESSION, &l.end_session, menu.session_tab, Some("CmdOrCtrl+W"))?,
        ],
    )?;

    let window = Submenu::with_items(
        app,
        t(&l.window),
        true,
        &[
            &PredefinedMenuItem::minimize(app, Some(&t(&l.minimize)))?,
            &PredefinedMenuItem::maximize(app, Some(&t(&l.zoom)))?,
            &sep()?,
            &PredefinedMenuItem::bring_all_to_front(app, Some(&t(&l.bring_all_to_front)))?,
        ],
    )?;

    let help =
        Submenu::with_items(app, t(&l.help), true, &[&item(id::REPORT_PROBLEM, &l.report_problem, true, None)?])?;

    let bar = Menu::with_items(app, &[&app_menu, &file, &edit, &view, &session, &window, &help])?;
    app.set_menu(bar)?;
    // After set_menu: macOS lists open windows under Window and puts its
    // search field under Help (it finds any menu command by name).
    window.set_as_windows_menu_for_nsapp()?;
    help.set_as_help_menu_for_nsapp()?;
    Ok(())
}

/// A label as muda shows it: `&&` stands for one `&`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn escape_mnemonics(label: &str) -> String {
    label.replace('&', "&&")
}

#[cfg(not(target_os = "macos"))]
pub fn set(_app: &AppHandle, _menu: &AppMenu) -> tauri::Result<()> {
    Ok(())
}

/// Routes a click on a menu item (registered with `Builder::on_menu_event`).
pub fn on_event(app: &AppHandle, event: tauri::menu::MenuEvent) {
    let clicked = event.id().as_ref();
    #[cfg(target_os = "macos")]
    {
        use tauri::Manager;
        match clicked {
            id::CLOSE_WINDOW => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.close();
                }
                return;
            }
            id::REPORT_PROBLEM => {
                use tauri_plugin_opener::OpenerExt;
                if let Err(e) = app.opener().open_url(REPORT_PROBLEM_URL, None::<&str>) {
                    log::warn!("cannot open {REPORT_PROBLEM_URL}: {e}");
                }
                return;
            }
            _ => {}
        }
    }
    // Predefined items (Copy, Quit…) are handled by the system and never get here.
    if let Some(command) = id::UI.iter().find(|c| **c == clicked) {
        crate::state::emit(app, crate::dto::event::MENU_COMMAND, MenuCommandEvent { command });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ampersands_survive_the_menu() {
        assert_eq!(escape_mnemonics("Screen & Quality…"), "Screen && Quality…");
        assert_eq!(escape_mnemonics("ឯកសារ…"), "ឯកសារ…");
    }

    #[test]
    fn menu_commands_match_contract() {
        let contract = include_str!("../../src/lib/bridge/contract.ts");
        let start = contract.find("export type MenuCommand =").expect("MenuCommand in contract.ts");
        let end = start + contract[start..].find(';').expect("end of MenuCommand");
        let mut ui: Vec<&str> =
            contract[start..end].split('"').skip(1).step_by(2).collect();
        let mut ours = id::UI.to_vec();
        ui.sort_unstable();
        ours.sort_unstable();
        assert_eq!(ours, ui);
    }
}
