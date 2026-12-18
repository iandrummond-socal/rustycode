//! The native macOS menu bar, mapped to OpenCode's own commands.
//!
//! Item ids carry what they do: `cmd:<id>` tells the page to run one of its commands (the same
//! `MenuCommandTriggered` event Electron sent), `action:<id>` runs in Rust (zoom, reload, restart...),
//! `href:<url>` opens the system browser, `buddy:<what>` drives the desktop Buddy (macOS only). The tree follows upstream's `DESKTOP_MENU`
//! (`app/src/shell/commands/desktop-menu.ts`). Labels are English for now; upstream sends a translated
//! bundle through `AppSetNativeTranslations`, which this shell does not apply yet (docs/DECISIONS.md).
use tauri::menu::{AboutMetadataBuilder, Menu, MenuItem, MenuItemBuilder, PredefinedMenuItem, Submenu, SubmenuBuilder};
use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_opener::OpenerExt;

/// Every page command the menu can trigger. A test checks each against upstream's menu file.
pub const COMMAND_IDS: &[&str] = &[
    "settings.open",
    "logs.export",
    "tab.new",
    "sidebar.toggle",
    "terminal.toggle",
    "common.goBack",
    "common.goForward",
    "session.previous",
    "session.next",
];

type Res<T> = tauri::Result<T>;

fn item(app: &AppHandle, id: &str, label: &str, accelerator: Option<&str>) -> Res<MenuItem<Wry>> {
    let mut builder = MenuItemBuilder::with_id(id, label);
    if let Some(a) = accelerator {
        builder = builder.accelerator(a);
    }
    builder.build(app)
}

fn cmd(app: &AppHandle, command: &str, label: &str, accelerator: Option<&str>) -> Res<MenuItem<Wry>> {
    debug_assert!(COMMAND_IDS.contains(&command), "{command} is not in COMMAND_IDS");
    item(app, &format!("cmd:{command}"), label, accelerator)
}

fn act(app: &AppHandle, action: &str, label: &str, accelerator: Option<&str>) -> Res<MenuItem<Wry>> {
    item(app, &format!("action:{action}"), label, accelerator)
}

fn link(app: &AppHandle, url: &str, label: &str) -> Res<MenuItem<Wry>> {
    item(app, &format!("href:{url}"), label, None)
}

fn app_menu(app: &AppHandle) -> Res<Submenu<Wry>> {
    let settings = cmd(app, "settings.open", "Settings…", Some("Cmd+,"))?;
    let reload = act(app, "view.reload", "Reload Webview", None)?;
    let restart = act(app, "app.relaunch", "Restart", None)?;
    let logs = cmd(app, "logs.export", "Export Logs…", None)?;
    SubmenuBuilder::new(app, "RustyCode")
        .item(&PredefinedMenuItem::about(
            app,
            Some("About RustyCode"),
            Some(
                AboutMetadataBuilder::new()
                    .name(Some("RustyCode"))
                    .comments(Some("Built on OpenCode (MIT license)"))
                    .credits(Some("Built on OpenCode (MIT license), https://opencode.ai"))
                    .build(),
            ),
        )?)
        .separator()
        .item(&settings)
        .item(&reload)
        .item(&restart)
        .item(&logs)
        .separator()
        .item(&PredefinedMenuItem::hide(app, None)?)
        .item(&PredefinedMenuItem::hide_others(app, None)?)
        .item(&PredefinedMenuItem::show_all(app, None)?)
        .separator()
        .item(&act(app, "app.quit", "Quit RustyCode", Some("Cmd+Q"))?)
        .build()
}

fn file_menu(app: &AppHandle) -> Res<Submenu<Wry>> {
    let new_tab = cmd(app, "tab.new", "New Session", Some("Cmd+N"))?;
    // One window in this version; the item is shown so the menu matches upstream's, but cannot be used.
    let new_window = act(app, "window.new", "New Window", Some("Cmd+Shift+N"))?;
    new_window.set_enabled(false)?;
    let close = act(app, "window.close", "Close Window", Some("Shift+Cmd+W"))?;
    SubmenuBuilder::new(app, "File").item(&new_tab).item(&new_window).separator().item(&close).build()
}

fn edit_menu(app: &AppHandle) -> Res<Submenu<Wry>> {
    // Predefined items so Cmd+C/V/X/A/Z reach the web view natively.
    SubmenuBuilder::new(app, "Edit")
        .item(&PredefinedMenuItem::undo(app, None)?)
        .item(&PredefinedMenuItem::redo(app, None)?)
        .separator()
        .item(&PredefinedMenuItem::cut(app, None)?)
        .item(&PredefinedMenuItem::copy(app, None)?)
        .item(&PredefinedMenuItem::paste(app, None)?)
        .item(&act(app, "edit.delete", "Delete", None)?)
        .item(&PredefinedMenuItem::select_all(app, None)?)
        .build()
}

fn view_menu(app: &AppHandle) -> Res<Submenu<Wry>> {
    let sidebar = cmd(app, "sidebar.toggle", "Toggle Sidebar", Some("Shift+Cmd+B"))?;
    let terminal = cmd(app, "terminal.toggle", "Toggle Terminal", Some("Ctrl+Backquote"))?;
    let reload = act(app, "view.reload", "Reload", Some("Cmd+R"))?;
    let actual = act(app, "view.resetZoom", "Actual Size", Some("Cmd+0"))?;
    let zoom_in = act(app, "view.zoomIn", "Zoom In", Some("Cmd+Equal"))?;
    let zoom_out = act(app, "view.zoomOut", "Zoom Out", Some("Cmd+Minus"))?;
    let builder = SubmenuBuilder::new(app, "View").item(&sidebar).item(&terminal).separator().item(&reload);
    // Developer tools only exist in debug builds (Tauri ships them out of release builds).
    #[cfg(debug_assertions)]
    let builder = builder.item(&act(app, "view.toggleDevTools", "Toggle Developer Tools", None)?);
    let builder = builder
        .separator()
        .item(&actual)
        .item(&zoom_in)
        .item(&zoom_out)
        .separator()
        .item(&PredefinedMenuItem::fullscreen(app, None)?);
    #[cfg(target_os = "macos")]
    let builder = builder.separator().item(&buddy_menu(app)?);
    builder.build()
}

/// View > Buddy. The three modes are check items, kept in the Buddy's state so every route to a mode
/// change (this menu, the Buddy's own menu, a fallback to Off) updates the ticks. No shortcuts.
#[cfg(target_os = "macos")]
fn buddy_menu(app: &AppHandle) -> Res<Submenu<Wry>> {
    use tauri::menu::CheckMenuItemBuilder;
    let mode = app.try_state::<crate::buddy::BuddyState>().map(|s| s.mode()).unwrap_or(crate::buddy::Mode::Off);
    let check = |id: &str, label: &str, on: bool| CheckMenuItemBuilder::with_id(id, label).checked(on).build(app);
    let off = check("buddy:off", "Off", mode == crate::buddy::Mode::Off)?;
    let compact = check("buddy:compact", "Compact", mode == crate::buddy::Mode::Compact)?;
    let buddy = check("buddy:buddy", "Buddy", mode == crate::buddy::Mode::Buddy)?;
    let menu = SubmenuBuilder::new(app, "Buddy")
        .item(&off)
        .item(&compact)
        .item(&buddy)
        .separator()
        .item(&item(app, "buddy:open", "Go to Session That Needs You", None)?)
        .item(&item(app, "buddy:reset", "Reset Buddy Position", None)?)
        .build()?;
    if let Some(state) = app.try_state::<crate::buddy::BuddyState>() {
        state.set_menu(crate::buddy::MenuTicks { off, compact, buddy });
    }
    Ok(menu)
}

fn go_menu(app: &AppHandle) -> Res<Submenu<Wry>> {
    let back = cmd(app, "common.goBack", "Back", Some("Cmd+BracketLeft"))?;
    let forward = cmd(app, "common.goForward", "Forward", Some("Cmd+BracketRight"))?;
    let previous = cmd(app, "session.previous", "Previous Session", Some("Alt+Up"))?;
    let next = cmd(app, "session.next", "Next Session", Some("Alt+Down"))?;
    SubmenuBuilder::new(app, "Go").item(&back).item(&forward).separator().item(&previous).item(&next).build()
}

fn window_menu(app: &AppHandle) -> Res<Submenu<Wry>> {
    let menu = SubmenuBuilder::with_id(app, "window", "Window")
        .item(&PredefinedMenuItem::minimize(app, None)?)
        .item(&PredefinedMenuItem::maximize(app, None)?)
        .separator()
        .item(&act(app, "window.close", "Close Window", None)?)
        .build()?;
    #[cfg(target_os = "macos")]
    menu.set_as_windows_menu_for_nsapp()?;
    Ok(menu)
}

fn help_menu(app: &AppHandle) -> Res<Submenu<Wry>> {
    let menu = SubmenuBuilder::with_id(app, "help", "Help")
        .item(&link(app, "https://opencode.ai/docs", "OpenCode Docs")?)
        .item(&link(app, "https://discord.com/invite/opencode", "Support Forum")?)
        .item(&cmd(app, "logs.export", "Export Logs…", None)?)
        .separator()
        .item(&link(app, "https://github.com/anomalyco/opencode/issues/new?template=feature_request.yml", "Share Feedback")?)
        .item(&link(app, "https://github.com/anomalyco/opencode/issues/new?template=bug_report.yml", "Report a Bug")?)
        .build()?;
    #[cfg(target_os = "macos")]
    menu.set_as_help_menu_for_nsapp()?;
    Ok(menu)
}

pub fn build(app: &AppHandle) -> Res<Menu<Wry>> {
    Menu::with_items(
        app,
        &[&app_menu(app)?, &file_menu(app)?, &edit_menu(app)?, &view_menu(app)?, &go_menu(app)?, &window_menu(app)?, &help_menu(app)?],
    )
}

/// What a click means, from the item id.
#[derive(Debug, PartialEq, Eq)]
pub enum Click<'a> {
    Command(&'a str),
    Action(&'a str),
    Link(&'a str),
    Buddy(&'a str),
    Ignored,
}

pub fn parse_click(id: &str) -> Click<'_> {
    if let Some(c) = id.strip_prefix("cmd:") {
        Click::Command(c)
    } else if let Some(a) = id.strip_prefix("action:") {
        Click::Action(a)
    } else if let Some(u) = id.strip_prefix("href:") {
        Click::Link(u)
    } else if let Some(b) = id.strip_prefix("buddy:") {
        Click::Buddy(b)
    } else {
        Click::Ignored
    }
}

/// Runs one menu click. Called from the app-wide menu event hook.
pub fn handle(app: &AppHandle, id: &str) {
    match parse_click(id) {
        // Menu clicks cannot be told from key presses, so every command says it may have come from a shortcut.
        Click::Command(c) => crate::events::menu_command(app, c, true),
        Click::Action(a) => {
            let Some(window) = app.get_webview_window("main") else { return };
            if let Err(e) = crate::handlers::window::run_menu_action(app, &window, a) {
                log::warn!("menu action {a} failed: {e:?}");
            }
        }
        Click::Link(u) => {
            if let Err(e) = app.opener().open_url(u, None::<&str>) {
                log::warn!("could not open {u}: {e}");
            }
        }
        #[cfg(target_os = "macos")]
        Click::Buddy(b) => crate::buddy::menu_click(app, b),
        // The Buddy exists only on macOS, and its items only appear there.
        #[cfg(not(target_os = "macos"))]
        Click::Buddy(_) => {}
        Click::Ignored => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn click_ids_are_read_by_prefix() {
        assert_eq!(parse_click("cmd:tab.new"), Click::Command("tab.new"));
        assert_eq!(parse_click("action:view.zoomIn"), Click::Action("view.zoomIn"));
        assert_eq!(parse_click("href:https://opencode.ai/docs"), Click::Link("https://opencode.ai/docs"));
        assert_eq!(parse_click("buddy:off"), Click::Buddy("off"));
        assert_eq!(parse_click("buddy:compact"), Click::Buddy("compact"));
        assert_eq!(parse_click("buddy:buddy"), Click::Buddy("buddy"));
        assert_eq!(parse_click("buddy:open"), Click::Buddy("open"));
        assert_eq!(parse_click("buddy:reset"), Click::Buddy("reset"));
        assert_eq!(parse_click("quit"), Click::Ignored);
    }

    #[test]
    fn every_command_exists_in_upstreams_menu() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../vendor/opencode/packages/app/src/shell/commands/desktop-menu.ts");
        let Ok(upstream) = std::fs::read_to_string(&path) else {
            eprintln!("skipped: the vendor tree is absent at {}", path.display());
            return;
        };
        for id in COMMAND_IDS {
            assert!(upstream.contains(&format!("command: \"{id}\"")), "upstream's menu has no command {id}");
        }
    }

    #[test]
    fn every_menu_action_is_one_the_dispatcher_runs() {
        // Actions used above; the dispatcher in handlers/window.rs must answer each (not "unknown menu action").
        let source = include_str!("handlers/window.rs");
        for a in [
            "view.reload", "app.relaunch", "window.close", "edit.delete", "view.resetZoom", "view.zoomIn", "view.zoomOut",
            "view.toggleDevTools", "window.new", "app.quit",
        ] {
            assert!(source.contains(&format!("\"{a}\"")), "no handler for {a}");
        }
    }
}
