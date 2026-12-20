//! The window's menu bar (owner, 2026-12-17: "a drop down menu from the top using the traditional
//! File/edit/view/jobs/options menu structure"). A native menu, because the video stage is a native
//! surface at the top of the window (ADR-0005) that a menu drawn in the page would sit under
//! (ADR-0010). The table in `src/lib/menu-table.json` is shared with the UI: Rust builds the menu with the
//! English labels, the UI translates them and sets what is enabled and checked (`menu_update`), and a
//! click reaches the UI as the event `menu://command` with the item id.
use crate::state::{ApiError, ApiResult};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use tauri::menu::{
    CheckMenuItemBuilder, Menu, MenuBuilder, MenuItem, MenuItemBuilder, MenuItemKind, SubmenuBuilder,
};
use tauri::{Emitter, Manager, Runtime};

const TABLE: &str = include_str!("../../src/lib/menu-table.json");
const EN: &str = include_str!("../../src/lib/locales/en.json");

/// Event carrying the id of a clicked menu item.
pub const EVENT: &str = "menu://command";

/// File › Open Recent: a submenu whose items the UI sets (`MenuUpdate::recent`).
pub const RECENT: &str = "file.recent";
/// At most this many projects in File › Open Recent.
pub const MAX_RECENT: usize = 8;

/// The id of the `n`-th entry of File › Open Recent (from 0, newest first).
pub fn recent_id(n: usize) -> String {
    format!("{RECENT}.{n}")
}

/// A project name as menu text: `&` marks a mnemonic in menu labels, so a literal one is doubled.
pub fn menu_text(name: &str) -> String {
    name.replace('&', "&&")
}

/// One menu of the bar (File, Edit…).
#[derive(Debug, Clone, Deserialize)]
pub struct Submenu {
    pub id: String,
    /// Translation key.
    pub label: String,
    pub items: Vec<Item>,
}

/// One entry of a menu: an item, a check item or a separator.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Item {
    pub id: String,
    /// Translation key.
    pub label: String,
    pub accel: Option<String>,
    pub check: bool,
    pub separator: bool,
    /// A submenu filled at run time (File › Open Recent).
    pub submenu: bool,
}

/// The menu table.
pub fn table() -> Vec<Submenu> {
    serde_json::from_str(TABLE).expect("src/lib/menu-table.json is valid")
}

/// The English texts, by translation key.
pub fn en_labels() -> HashMap<String, String> {
    serde_json::from_str(EN).expect("src/lib/locales/en.json is valid")
}

/// Ids of the items (separators left out), in table order.
pub fn item_ids(t: &[Submenu]) -> Vec<String> {
    t.iter()
        .flat_map(|s| s.items.iter())
        .filter(|i| !i.separator)
        .map(|i| i.id.clone())
        .collect()
}

/// New texts and states from the UI, by id (menus and items).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MenuUpdate {
    pub labels: HashMap<String, String>,
    pub enabled: HashMap<String, bool>,
    pub checked: HashMap<String, bool>,
    /// New entries of File › Open Recent (project names, newest first); None leaves them.
    pub recent: Option<Vec<String>>,
}

/// Refuse ids that are not in the table, checks on items that are not check items, and empty
/// labels.
pub fn validate_update(t: &[Submenu], u: &MenuUpdate) -> ApiResult<()> {
    let menus: HashSet<&str> = t.iter().map(|s| s.id.as_str()).collect();
    let items: Vec<&Item> = t
        .iter()
        .flat_map(|s| s.items.iter())
        .filter(|i| !i.separator)
        .collect();
    let item = |id: &str| items.iter().find(|i| i.id == id).copied();
    let unknown = |id: &str| ApiError::invalid(format!("unknown menu item '{id}'"));
    for (id, text) in &u.labels {
        if !menus.contains(id.as_str()) && item(id).is_none() {
            return Err(unknown(id));
        }
        if text.trim().is_empty() {
            return Err(ApiError::invalid(format!("empty label for menu item '{id}'")));
        }
    }
    for id in u.enabled.keys() {
        if !menus.contains(id.as_str()) && item(id).is_none() {
            return Err(unknown(id));
        }
    }
    for id in u.checked.keys() {
        match item(id) {
            Some(i) if i.check => {}
            Some(_) => return Err(ApiError::invalid(format!("menu item '{id}' cannot be checked"))),
            None => return Err(unknown(id)),
        }
    }
    if let Some(r) = &u.recent {
        if r.len() > MAX_RECENT {
            return Err(ApiError::invalid(format!("at most {MAX_RECENT} recent projects")));
        }
        if r.iter().any(|n| n.trim().is_empty()) {
            return Err(ApiError::invalid("empty name in the recent projects"));
        }
    }
    Ok(())
}

/// The built menu and its entries by id, kept to apply `menu_update`.
pub struct AppMenu<R: Runtime> {
    app: tauri::AppHandle<R>,
    table: Vec<Submenu>,
    entries: HashMap<String, MenuItemKind<R>>,
    /// The items now in File › Open Recent.
    recent: Mutex<Vec<MenuItem<R>>>,
}

/// Build the menu bar from the table with the English labels.
pub fn build<R: Runtime, M: Manager<R>>(app: &M) -> tauri::Result<(Menu<R>, AppMenu<R>)> {
    let t = table();
    let en = en_labels();
    let text = |key: &str| en.get(key).cloned().unwrap_or_else(|| key.to_string());
    let mut entries = HashMap::new();
    let mut bar = MenuBuilder::new(app);
    for s in &t {
        let mut sub = SubmenuBuilder::with_id(app, &s.id, text(&s.label));
        for i in &s.items {
            if i.separator {
                sub = sub.separator();
                continue;
            }
            let kind = if i.submenu {
                // empty (and disabled) until the UI sends the list
                MenuItemKind::Submenu(
                    SubmenuBuilder::with_id(app, &i.id, text(&i.label))
                        .enabled(false)
                        .build()?,
                )
            } else if i.check {
                let mut b = CheckMenuItemBuilder::with_id(&i.id, text(&i.label)).checked(false);
                if let Some(a) = &i.accel {
                    b = b.accelerator(a);
                }
                MenuItemKind::Check(b.build(app)?)
            } else {
                let mut b = MenuItemBuilder::with_id(&i.id, text(&i.label));
                if let Some(a) = &i.accel {
                    b = b.accelerator(a);
                }
                MenuItemKind::MenuItem(b.build(app)?)
            };
            sub = sub.item(&kind);
            entries.insert(i.id.clone(), kind);
        }
        let built = sub.build()?;
        entries.insert(s.id.clone(), MenuItemKind::Submenu(built.clone()));
        bar = bar.item(&built);
    }
    Ok((
        bar.build()?,
        AppMenu {
            app: app.app_handle().clone(),
            table: t,
            entries,
            recent: Mutex::new(Vec::new()),
        },
    ))
}

impl<R: Runtime> AppMenu<R> {
    /// Apply new labels and states (validated first: nothing changes on an error).
    pub fn update(&self, u: &MenuUpdate) -> ApiResult<()> {
        validate_update(&self.table, u)?;
        let fail = |e: tauri::Error| ApiError::new("processing", format!("menu: {e}"));
        for (id, text) in &u.labels {
            match &self.entries[id] {
                MenuItemKind::MenuItem(m) => m.set_text(text).map_err(fail)?,
                MenuItemKind::Check(m) => m.set_text(text).map_err(fail)?,
                MenuItemKind::Submenu(m) => m.set_text(text).map_err(fail)?,
                _ => {}
            }
        }
        for (id, on) in &u.enabled {
            match &self.entries[id] {
                MenuItemKind::MenuItem(m) => m.set_enabled(*on).map_err(fail)?,
                MenuItemKind::Check(m) => m.set_enabled(*on).map_err(fail)?,
                MenuItemKind::Submenu(m) => m.set_enabled(*on).map_err(fail)?,
                _ => {}
            }
        }
        for (id, on) in &u.checked {
            if let MenuItemKind::Check(m) = &self.entries[id] {
                m.set_checked(*on).map_err(fail)?;
            }
        }
        if let (Some(names), Some(MenuItemKind::Submenu(sub))) = (&u.recent, self.entries.get(RECENT)) {
            let mut items = self.recent.lock().unwrap_or_else(|e| e.into_inner());
            // an item that could not be removed stays tracked, so a later update tries it again
            let mut kept = Vec::new();
            let mut first_err = None;
            for old in items.drain(..) {
                if let Err(e) = sub.remove(&old) {
                    first_err.get_or_insert(e);
                    kept.push(old);
                }
            }
            if let Some(e) = first_err {
                *items = kept;
                return Err(fail(e));
            }
            for (n, name) in names.iter().enumerate() {
                let item = MenuItemBuilder::with_id(recent_id(n), menu_text(name))
                    .build(&self.app)
                    .map_err(fail)?;
                sub.append(&item).map_err(fail)?;
                items.push(item);
            }
            sub.set_enabled(!names.is_empty()).map_err(fail)?;
        }
        Ok(())
    }
}

/// Send menu clicks to the UI; File › Quit closes the main window here, so a running recording is
/// stopped and saved as on any other close.
pub fn forward_clicks<R: Runtime>(app: &tauri::AppHandle<R>) {
    app.on_menu_event(|app, e| {
        let id = e.id().0.as_str();
        if id == "file.quit" {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.close();
            }
            return;
        }
        let _ = app.emit(EVENT, id);
    });
}
