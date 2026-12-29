use std::sync::Mutex;

use tauri::menu::{Menu, MenuBuilder, MenuEvent, MenuItem, PredefinedMenuItem, Submenu, SubmenuBuilder};
use tauri::{AppHandle, Emitter, Manager, Runtime};

pub const MENU_ACTION_EVENT: &str = "archseam://menu-action";
pub const MENU_OPEN_RECENT_EVENT: &str = "archseam://menu-open-recent";

const MAX_RECENT_MENU_ITEMS: usize = 10;
const RECENT_ID_PREFIX: &str = "recent:";

const ACTION_OPEN_FOLDER: &str = "file.open_folder";
const ACTION_SEARCH_NODES: &str = "edit.search_nodes";
const ACTION_REFRESH: &str = "view.refresh";
const ACTION_EXPAND_ALL: &str = "view.expand_all";
const ACTION_COLLAPSE_ALL: &str = "view.collapse_all";
const ACTION_TOGGLE_DIFF: &str = "view.toggle_diff";
const ACTION_ZOOM_IN: &str = "view.zoom_in";
const ACTION_ZOOM_OUT: &str = "view.zoom_out";
const ACTION_FIT_TO_SCREEN: &str = "view.fit_to_screen";

/// Tracks the dynamic `Open Recent` submenu and its ordered path lookup table.
pub struct RecentMenuState<R: Runtime> {
    submenu: Submenu<R>,
    paths: Mutex<Vec<String>>,
}

fn path_basename(raw: &str) -> String {
    let trimmed = raw.trim_end_matches(['/', '\\']);
    trimmed
        .rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or(raw)
        .to_string()
}

fn normalize_recent_paths(paths: Vec<String>) -> Vec<String> {
    let mut normalized = Vec::new();
    for raw in paths {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if normalized.iter().any(|existing| existing == trimmed) {
            continue;
        }
        normalized.push(trimmed.to_string());
        if normalized.len() >= MAX_RECENT_MENU_ITEMS {
            break;
        }
    }
    normalized
}

fn populate_recent_submenu<R: Runtime>(
    app: &AppHandle<R>,
    submenu: &Submenu<R>,
    paths: &[String],
) -> tauri::Result<()> {
    let existing = submenu.items()?;
    for item in existing {
        submenu.remove(&item)?;
    }

    if paths.is_empty() {
        let empty_item = MenuItem::with_id(
            app,
            "recent.empty",
            "No Recent Projects",
            false,
            None::<&str>,
        )?;
        submenu.append(&empty_item)?;
        return Ok(());
    }

    for (index, path) in paths.iter().enumerate() {
        let item_id = format!("{RECENT_ID_PREFIX}{index}");
        let label = path_basename(path);
        let item = MenuItem::with_id(app, item_id, label, true, None::<&str>)?;
        submenu.append(&item)?;
    }

    Ok(())
}

/// Replaces the `Open Recent` native submenu items with the provided ordered project paths.
pub fn update_recent_projects<R: Runtime>(
    app: &AppHandle<R>,
    paths: Vec<String>,
) -> Result<(), String> {
    let Some(state) = app.try_state::<RecentMenuState<R>>() else {
        return Ok(());
    };
    let normalized = normalize_recent_paths(paths);
    populate_recent_submenu(app, &state.submenu, &normalized)
        .map_err(|err| format!("failed to update recent projects menu: {err}"))?;
    let mut stored = state
        .paths
        .lock()
        .map_err(|_| "recent projects menu state lock poisoned".to_string())?;
    *stored = normalized;
    Ok(())
}

/// Builds the native ArchSeam application menu bar and registers `RecentMenuState`.
pub fn build_app_menu<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let recent_submenu = SubmenuBuilder::new(app, "Open Recent").build()?;
    populate_recent_submenu(app, &recent_submenu, &[])?;

    app.manage(RecentMenuState {
        submenu: recent_submenu.clone(),
        paths: Mutex::new(Vec::new()),
    });

    let open_folder = MenuItem::with_id(
        app,
        ACTION_OPEN_FOLDER,
        "Open Folder…",
        true,
        Some("CmdOrCtrl+O"),
    )?;
    let search_nodes = MenuItem::with_id(
        app,
        ACTION_SEARCH_NODES,
        "Search Nodes…",
        true,
        Some("CmdOrCtrl+K"),
    )?;
    let refresh = MenuItem::with_id(
        app,
        ACTION_REFRESH,
        "Refresh",
        true,
        Some("CmdOrCtrl+R"),
    )?;
    let expand_all = MenuItem::with_id(
        app,
        ACTION_EXPAND_ALL,
        "Expand All",
        true,
        None::<&str>,
    )?;
    let collapse_all = MenuItem::with_id(
        app,
        ACTION_COLLAPSE_ALL,
        "Collapse All",
        true,
        None::<&str>,
    )?;
    let toggle_diff = MenuItem::with_id(
        app,
        ACTION_TOGGLE_DIFF,
        "Toggle Diff Overlay",
        true,
        None::<&str>,
    )?;
    let zoom_in = MenuItem::with_id(app, ACTION_ZOOM_IN, "Zoom In", true, None::<&str>)?;
    let zoom_out = MenuItem::with_id(app, ACTION_ZOOM_OUT, "Zoom Out", true, None::<&str>)?;
    let fit_to_screen = MenuItem::with_id(
        app,
        ACTION_FIT_TO_SCREEN,
        "Fit to Screen",
        true,
        Some("CmdOrCtrl+0"),
    )?;

    let file_menu = SubmenuBuilder::new(app, "File")
        .item(&open_folder)
        .item(&recent_submenu)
        .separator()
        .quit()
        .build()?;

    let edit_menu = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .separator()
        .item(&search_nodes)
        .build()?;

    let view_menu = SubmenuBuilder::new(app, "View")
        .item(&refresh)
        .item(&expand_all)
        .item(&collapse_all)
        .item(&toggle_diff)
        .separator()
        .item(&zoom_in)
        .item(&zoom_out)
        .item(&fit_to_screen)
        .build()?;

    let window_menu = SubmenuBuilder::new(app, "Window")
        .minimize()
        .maximize()
        .separator()
        .close_window()
        .build()?;

    let about_item = PredefinedMenuItem::about(app, Some("About ArchSeam"), None)?;
    let help_menu = SubmenuBuilder::new(app, "Help")
        .item(&about_item)
        .build()?;

    #[allow(unused_mut)]
    let mut builder = MenuBuilder::new(app);
    #[cfg(target_os = "macos")]
    {
        let app_menu = SubmenuBuilder::new(app, "ArchSeam")
            .about(None)
            .separator()
            .hide()
            .hide_others()
            .show_all()
            .separator()
            .quit()
            .build()?;
        builder = builder.item(&app_menu);
    }

    builder
        .items(&[&file_menu, &edit_menu, &view_menu, &window_menu, &help_menu])
        .build()
}

fn action_payload_for_id(id: &str) -> Option<&'static str> {
    match id {
        ACTION_OPEN_FOLDER => Some("open-folder"),
        ACTION_SEARCH_NODES => Some("search-nodes"),
        ACTION_REFRESH => Some("refresh"),
        ACTION_EXPAND_ALL => Some("expand-all"),
        ACTION_COLLAPSE_ALL => Some("collapse-all"),
        ACTION_TOGGLE_DIFF => Some("toggle-diff"),
        ACTION_ZOOM_IN => Some("zoom-in"),
        ACTION_ZOOM_OUT => Some("zoom-out"),
        ACTION_FIT_TO_SCREEN => Some("fit-to-screen"),
        _ => None,
    }
}

/// Forwards native menu selections to the frontend over Tauri events.
pub fn handle_menu_event<R: Runtime>(app: &AppHandle<R>, event: MenuEvent) {
    let id = event.id().as_ref();
    if let Some(action) = action_payload_for_id(id) {
        let _ = app.emit(MENU_ACTION_EVENT, action);
        return;
    }

    if let Some(index_str) = id.strip_prefix(RECENT_ID_PREFIX) {
        let Ok(index) = index_str.parse::<usize>() else {
            return;
        };
        let Some(state) = app.try_state::<RecentMenuState<R>>() else {
            return;
        };
        let maybe_path = state
            .paths
            .lock()
            .ok()
            .and_then(|paths| paths.get(index).cloned());
        if let Some(path) = maybe_path {
            let _ = app.emit(MENU_OPEN_RECENT_EVENT, path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_recent_paths_trims_deduplicates_and_caps() {
        let input: Vec<String> = vec![
            "".into(),
            "   ".into(),
            "/repo/alpha".into(),
            "/repo/alpha".into(),
            " /repo/beta ".into(),
        ]
        .into_iter()
        .chain((0..15).map(|i| format!("/repo/p{i}")))
        .collect();

        let normalized = normalize_recent_paths(input);
        assert_eq!(normalized.len(), MAX_RECENT_MENU_ITEMS);
        assert_eq!(normalized[0], "/repo/alpha");
        assert_eq!(normalized[1], "/repo/beta");
        assert_eq!(normalized[2], "/repo/p0");
    }

    #[test]
    fn path_basename_handles_unix_and_windows_separators() {
        assert_eq!(path_basename("/Users/dev/my-app/"), "my-app");
        assert_eq!(path_basename(r"C:\src\my-app\"), "my-app");
        assert_eq!(path_basename("/"), "/");
    }

    #[test]
    fn action_payload_for_id_maps_known_items() {
        assert_eq!(action_payload_for_id(ACTION_OPEN_FOLDER), Some("open-folder"));
        assert_eq!(action_payload_for_id(ACTION_SEARCH_NODES), Some("search-nodes"));
        assert_eq!(action_payload_for_id(ACTION_REFRESH), Some("refresh"));
        assert_eq!(action_payload_for_id(ACTION_EXPAND_ALL), Some("expand-all"));
        assert_eq!(action_payload_for_id(ACTION_COLLAPSE_ALL), Some("collapse-all"));
        assert_eq!(action_payload_for_id(ACTION_TOGGLE_DIFF), Some("toggle-diff"));
        assert_eq!(action_payload_for_id(ACTION_ZOOM_IN), Some("zoom-in"));
        assert_eq!(action_payload_for_id(ACTION_ZOOM_OUT), Some("zoom-out"));
        assert_eq!(
            action_payload_for_id(ACTION_FIT_TO_SCREEN),
            Some("fit-to-screen")
        );
        assert_eq!(action_payload_for_id("unknown"), None);
    }
}
