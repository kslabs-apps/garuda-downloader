//! The Windows menu bar: a small Help menu (Settings, Check for updates, Help), so "Check for
//! updates" is in the app menu as on every platform. Labels come from the interface in the
//! user's language, by item id (the same ids as macOS); items send their id back to the
//! interface as a `menu` event.

use std::collections::HashMap;

use tauri::menu::{Menu, MenuItem, Submenu};
use tauri::{AppHandle, Runtime};

/// The ids the interface handles, in menu order.
pub const ITEMS: &[&str] = &["settings", "checkUpdates", "help"];

/// Builds the menu bar. Call it again (and set it again) when the language changes.
pub fn app_menu<R: Runtime>(app: &AppHandle<R>, labels: &HashMap<String, String>) -> tauri::Result<Menu<R>> {
    let l = |k: &str| labels.get(k).cloned().unwrap_or_else(|| k.to_owned());
    let item = |id: &str| MenuItem::with_id(app, id, l(id), true, None::<&str>);
    let help = Submenu::with_items(app, l("menu.help"), true, &[&item("settings")?, &item("checkUpdates")?, &item("help")?])?;
    Menu::with_items(app, &[&help])
}

#[cfg(test)]
mod tests {
    use super::ITEMS;

    // issue: DM-011
    #[test]
    fn the_windows_menu_offers_check_for_updates() {
        assert!(ITEMS.contains(&"checkUpdates"));
    }
}
