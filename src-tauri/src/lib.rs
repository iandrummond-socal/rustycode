use tauri::Manager;

pub mod events;
pub mod handlers;
pub mod menu;
pub mod migrate;
// The desktop Buddy draws with AppKit, so it exists only on macOS; other targets build without it.
#[cfg(target_os = "macos")]
pub mod buddy;
pub mod rpc;
pub mod service;
pub mod settings;
pub mod state;
pub mod storage;
pub mod usage;
pub mod window;

/// The version of the OpenCode CLI and service this build expects (from upstream.lock, see build.rs).
pub const EXPECTED_CLI_VERSION: &str = env!("EXPECTED_CLI_VERSION");

#[cfg(debug_assertions)]
mod spike {
    use crate::service::{self, Mode};
    use serde_json::{json, Value};

    #[tauri::command]
    pub async fn spike_connection() -> Result<Value, String> {
        let info = service::ensure(crate::EXPECTED_CLI_VERSION, Mode::Strict)
            .await
            .map_err(|e| e.to_string())?;
        Ok(json!({ "url": info.url, "password": info.password, "version": info.version }))
    }

    #[tauri::command]
    pub fn spike_scratch_dir() -> Result<String, String> {
        let dir = "/private/tmp/opencode-spike";
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        Ok(dir.to_string())
    }

    #[tauri::command]
    pub fn spike_report(json: String) -> Result<(), String> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/spike-result.json");
        std::fs::write(path, json).map_err(|e| e.to_string())
    }
}

pub static QUITTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SERVICE_STOPPED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Like upstream on macOS: closing the last window leaves the app in the Dock (the window is hidden, so
/// bringing it back is instant, with no 20 s cold start), and a quit stops the shared service only when
/// the user turned "keep running" off.
fn lifecycle(app: &tauri::AppHandle, event: tauri::RunEvent) {
    use std::sync::atomic::Ordering::SeqCst;
    match event {
        #[cfg(target_os = "macos")]
        tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::CloseRequested { api, .. }, .. }
            if label == "main" && !QUITTING.load(SeqCst) =>
        {
            api.prevent_close();
            if let Some(w) = app.get_webview_window("main") {
                // Hiding a full-screen window leaves an empty black Space, so leave full screen first. The
                // delayed hide is dropped if the window is opened again meanwhile (Dock, second launch, Buddy).
                if w.is_fullscreen().unwrap_or(false) {
                    let _ = w.set_fullscreen(false);
                    window::set_delayed_hide(tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
                        let _ = w.hide();
                    }));
                } else {
                    let _ = w.hide();
                }
            }
        }
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { .. } => window::open_main(app),
        tauri::RunEvent::ExitRequested { api, .. } => {
            QUITTING.store(true, SeqCst);
            // Quitting removes the Buddy at once, even when the quit then waits for the service to stop.
            #[cfg(target_os = "macos")]
            buddy::shutdown(app);
            let state = app.state::<state::AppState>();
            let keep = state.settings.get_bool("keepServiceRunning", true);
            // Only a service this app connected to is ours to stop; one that belongs to another app is left alone.
            let connected = state.service.try_read().map(|g| g.is_some()).unwrap_or(false);
            let cli = state.settings.get_string("cliPath").map(std::path::PathBuf::from);
            if !keep && connected && !SERVICE_STOPPED.swap(true, SeqCst) {
                api.prevent_exit();
                let handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = service::stop(cli.as_deref()).await {
                        log::warn!("could not stop the service on quit: {e}");
                    }
                    handle.exit(0);
                });
            }
        }
        _ => {}
    }
}

pub fn run() {
    let builder = tauri::Builder::default()
        // First, so a second launch is caught before anything else starts: it focuses the window that exists.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| window::open_main(app)))
        // Size, position and maximised state persist; visibility does not, because the window starts hidden
        // and shows itself when the page is ready.
        .plugin(
            tauri_plugin_window_state::Builder::default()
                .with_state_flags(tauri_plugin_window_state::StateFlags::all() - tauri_plugin_window_state::StateFlags::VISIBLE)
                .build(),
        )
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_log::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init());

    #[cfg(debug_assertions)]
    let builder = builder.invoke_handler(tauri::generate_handler![
        rpc::desktop_rpc,
        rpc::desktop_rpc_bytes,
        usage::usage_openai,
        usage::usage_go,
        spike::spike_connection,
        spike::spike_scratch_dir,
        spike::spike_report,
        #[cfg(target_os = "macos")]
        buddy::buddy_snapshot,
        #[cfg(target_os = "macos")]
        buddy::buddy_mode,
        #[cfg(target_os = "macos")]
        buddy::probe::buddy_probe_tick
    ]);
    // The Buddy's commands are not upstream RPC tags, so rpc.rs's HANDLED and STUBBED lists stay as they are.
    #[cfg(not(debug_assertions))]
    let builder = builder.invoke_handler(tauri::generate_handler![
        rpc::desktop_rpc,
        rpc::desktop_rpc_bytes,
        usage::usage_openai,
        usage::usage_go,
        #[cfg(target_os = "macos")]
        buddy::buddy_snapshot,
        #[cfg(target_os = "macos")]
        buddy::buddy_mode
    ]);

    builder
        .on_menu_event(|app, event| menu::handle(app, event.id().as_ref()))
        .setup(|app| {
            let data = app.path().app_data_dir()?;
            let config = app.path().app_config_dir()?;
            // Both folders are named for the app identifier; the old app's data comes across once.
            for (old, new) in [(migrate::old_dir(&data), &data), (migrate::old_dir(&config), &config)] {
                if let Some(old) = old {
                    match migrate::copy_from_old(&old, new) {
                        Ok(0) => {}
                        Ok(n) => log::info!("copied {n} files from the old app folder"),
                        Err(e) => log::warn!("could not copy the old app data: {e}"),
                    }
                }
            }
            let store = storage::Store::open(&data.join("desktop.sqlite"))?;
            let settings = settings::Settings::load(&config.join("settings.json"));
            // The Buddy's state goes in before the menu, which keeps its mode ticks there.
            #[cfg(target_os = "macos")]
            let buddy_mode = buddy::saved_mode(&settings);
            app.manage(state::AppState::new(store, settings));
            #[cfg(target_os = "macos")]
            app.manage(buddy::BuddyState::new(buddy_mode));
            app.set_menu(menu::build(app.handle())?)?;
            let main = window::create_main(app.handle())?;
            window::attach_window_events(&main);
            // The debug-only probe and placeholder, each off unless its environment variable is set. The demo
            // owns the panel when it runs, and the real Buddy then stays off (buddy::demo_running).
            #[cfg(all(debug_assertions, target_os = "macos"))]
            {
                buddy::probe::start(&main);
                buddy::demo::start(app.handle());
                buddy::toggles::start(app.handle());
            }
            // The desktop Buddy, from the saved mode (Off by default). Keeping the hidden page awake needs nothing:
            // checkpoint 1 chose the `default` mode (D33).
            #[cfg(target_os = "macos")]
            buddy::start(app.handle());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building RustyCode")
        .run(lifecycle);
}
