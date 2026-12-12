//! The macOS menu bar menu: Tauri's default menu with our own Quit item in place of the predefined one.
//! The predefined Quit calls the native `terminate:`, which tao cannot hold, so Cmd+Q would skip the editor's flush.

use tauri::AppHandle;
use tauri::menu::{
    AboutMetadata, HELP_SUBMENU_ID, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
    WINDOW_SUBMENU_ID,
};

use crate::editor_flush::{After, request_app};

const QUIT_ID: &str = "quit-app";

/// Mirrors `Menu::default` on macOS (tauri 2.12.5), minus its predefined Quit.
pub fn build(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let pkg = app.package_info();
    let config = app.config();
    let about = AboutMetadata {
        name: Some(pkg.name.clone()),
        version: Some(pkg.version.to_string()),
        copyright: config.bundle.copyright.clone(),
        authors: config.bundle.publisher.clone().map(|p| vec![p]),
        ..Default::default()
    };
    let quit = MenuItem::with_id(
        app,
        QUIT_ID,
        "Quit Deeboo Lighting",
        true,
        Some("CmdOrCtrl+Q"),
    )?;
    Menu::with_items(
        app,
        &[
            &Submenu::with_items(
                app,
                pkg.name.clone(),
                true,
                &[
                    &PredefinedMenuItem::about(app, None, Some(about))?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::services(app, None)?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::hide(app, None)?,
                    &PredefinedMenuItem::hide_others(app, None)?,
                    &PredefinedMenuItem::separator(app)?,
                    &quit,
                ],
            )?,
            &Submenu::with_items(
                app,
                "File",
                true,
                &[&PredefinedMenuItem::close_window(app, None)?],
            )?,
            // The editor's text inputs get Cmd+Z/X/C/V/A from these key equivalents.
            &Submenu::with_items(
                app,
                "Edit",
                true,
                &[
                    &PredefinedMenuItem::undo(app, None)?,
                    &PredefinedMenuItem::redo(app, None)?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::cut(app, None)?,
                    &PredefinedMenuItem::copy(app, None)?,
                    &PredefinedMenuItem::paste(app, None)?,
                    &PredefinedMenuItem::select_all(app, None)?,
                ],
            )?,
            &Submenu::with_items(
                app,
                "View",
                true,
                &[&PredefinedMenuItem::fullscreen(app, None)?],
            )?,
            &Submenu::with_id_and_items(
                app,
                WINDOW_SUBMENU_ID,
                "Window",
                true,
                &[
                    &PredefinedMenuItem::minimize(app, None)?,
                    &PredefinedMenuItem::maximize(app, None)?,
                    &PredefinedMenuItem::separator(app)?,
                    &PredefinedMenuItem::close_window(app, None)?,
                ],
            )?,
            &Submenu::with_id_and_items(app, HELP_SUBMENU_ID, "Help", true, &[])?,
        ],
    )
}

/// What a menu item of ours asks for; the predefined items are handled by macOS.
fn action(id: &str) -> Option<After> {
    (id == QUIT_ID).then_some(After::Exit)
}

#[allow(clippy::needless_pass_by_value)] // tauri passes the event by value
pub fn on_event(app: &AppHandle, event: MenuEvent) {
    if let Some(after) = action(event.id().as_ref()) {
        request_app(app, after);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_quit_item_asks_for_an_exit() {
        assert_eq!(action(QUIT_ID), Some(After::Exit));
        assert_eq!(action("copy"), None);
        assert_eq!(action(""), None);
    }
}
