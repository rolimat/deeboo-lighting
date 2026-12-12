//! Deeboo Lighting: menu bar app shell and IPC.

use tauri::{Manager, RunEvent};

#[cfg(target_os = "macos")]
mod app_menu;
mod audio;
mod clock;
mod commands;
mod devices;
mod editor_flush;
mod editor_window;
mod lan;
mod library_store;
mod midi;
mod qr;
mod refs_store;
mod runtime;
mod settings;
mod state;
mod strip;
mod strip_store;
mod tray;
#[cfg(test)]
mod wire;
mod wizard;

/// Env-driven logger; the network stacks stay at `warn` even with `RUST_LOG=trace`, so
/// cloud request details can never reach the log.
fn logger() -> env_logger::Builder {
    let mut b = env_logger::Builder::from_default_env();
    b.filter_module("ureq", log::LevelFilter::Warn)
        .filter_module("rustls", log::LevelFilter::Warn);
    b
}

/// Starts the tray app.
///
/// # Errors
/// Returns the Tauri error if the runtime fails to start.
pub fn run() -> tauri::Result<()> {
    logger().init();
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_positioner::init())
        .plugin(editor_window::navigation_guard())
        .manage(commands::AppState::default())
        .manage(editor_flush::Round::default())
        .invoke_handler(tauri::generate_handler![
            commands::get_status,
            commands::popover_visible,
            commands::get_settings,
            commands::get_library,
            commands::save_library,
            commands::select_set,
            commands::select_palette,
            commands::set_live_set,
            commands::pattern_sequence,
            commands::patch_settings,
            commands::list_midi_sources,
            commands::list_audio_inputs,
            commands::ui_command,
            commands::quit,
            editor_flush::editor_flushed,
            editor_window::open_editor,
            commands::wizard_start,
            commands::wizard_choose,
            commands::wizard_retry,
            commands::wizard_cancel,
            commands::wizard_state,
            commands::strip_identify,
            commands::identify_segment,
            commands::wizard_save,
            commands::set_wired_segments,
            commands::message_counts,
            commands::preview_generated,
            commands::preview_palette,
            commands::preview_sequence,
            commands::calibrate_latency,
            commands::detection_watch,
            commands::set_detection_thresholds
        ])
        .on_window_event(|window, event| {
            // Closing the editor mid-wizard must revoke the cloud session and drop the key.
            if window.label() != editor_window::EDITOR {
                return;
            }
            let app = window.app_handle();
            match event {
                // The editor shows the live readout while it is open.
                tauri::WindowEvent::Focused(true) => {
                    app.state::<commands::AppState>().set_editor_visible(true);
                }
                tauri::WindowEvent::Destroyed => {
                    let state = app.state::<commands::AppState>();
                    state.set_editor_visible(false);
                    state.editor_closed(&commands::wizard_emit(app));
                    editor_window::apply_dock(app, false);
                }
                // Rust holds the close until the editor has saved what is pending.
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    editor_flush::request_app(app, editor_flush::After::CloseEditor);
                }
                _ => {}
            }
        });
    // macOS only: our own Quit item (Cmd+Q) so the editor can flush first; see `app_menu`.
    #[cfg(target_os = "macos")]
    let builder = builder
        .menu(app_menu::build)
        .on_menu_event(app_menu::on_event);
    builder
        .setup(|app| {
            tray::setup(app)?;
            let dir = app.path().app_config_dir()?;
            let state = app.state::<commands::AppState>();
            state.init_settings(dir.join("settings.json"));
            // `tray::setup` made the app Accessory before the setting was known.
            editor_window::apply_dock(app.handle(), false);
            let strip = strip::load(&dir);
            if editor_window::first_launch_section(strip.is_some()).is_some() {
                editor_window::open_at_launch(app.handle());
            }
            state.init_library(
                dir.join("library.json"),
                strip
                    .as_ref()
                    .map_or(runtime::DEFAULT_SEGMENTS, |c| c.segments),
            );
            let handle = runtime::spawn(
                app.handle().clone(),
                state.settings(),
                strip,
                state.library(),
            );
            state.set_runtime(handle);
            Ok(())
        })
        .build(tauri::generate_context!())?
        .run(|app, event| {
            if let RunEvent::Exit = event {
                app.state::<commands::AppState>()
                    .quit(&commands::wizard_emit(app));
            }
        });
    Ok(())
}

#[cfg(test)]
mod tests {
    use log::{Level, Record};

    fn allowed(target: &str, level: Level) -> bool {
        let log = super::logger().build();
        log.matches(&Record::builder().target(target).level(level).build())
    }

    #[test]
    fn log_filter_caps_ureq_and_rustls() {
        for t in [
            "ureq",
            "ureq::unversioned::transport",
            "rustls",
            "rustls::client",
        ] {
            assert!(!allowed(t, Level::Info), "{t} info");
            assert!(!allowed(t, Level::Debug), "{t} debug");
            assert!(allowed(t, Level::Warn), "{t} warn");
        }
    }
}
