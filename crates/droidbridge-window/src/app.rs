use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::*;
use rf_ui::input::{InputEvent, InputState};
use serde_json::json;

use crate::client::{Client, Places};
use crate::clipboard::{
    BrowserLocation, ClipboardItem, ClipboardOp, ClipboardSource, ContextCommand, ContextTarget,
    FileClipboard, MacPlace, MenuCapabilities, ShortcutAction, mac_places, read_local_dir,
    shortcut_action,
};
use crate::launch::Page;
use crate::look::Look;
use crate::model::{
    AppOptions, ConflictProbe, DeviceDetails, DeviceSummary, FileEntry, ServiceSnapshot, SortBy,
    StorageSummary, TransferItem, sort_and_filter,
};

#[derive(Clone, Debug)]
pub enum ContextMenuState {
    Item {
        entry: FileEntry,
        pos: Point<Pixels>,
    },
    Empty {
        pos: Point<Pixels>,
    },
}

#[derive(Clone, Debug)]
pub enum ModalState {
    NewFolder {
        input: Entity<InputState>,
    },
    Rename {
        path: String,
        original: String,
        input: Entity<InputState>,
        is_mac: bool,
    },
    ConfirmDelete {
        targets: Vec<(String, String, bool)>,
        is_mac: bool,
    },
    GetInfo {
        entry: FileEntry,
        location_label: String,
        is_mac: bool,
    },
    ConflictPrompt {
        conflicts: Vec<ConflictProbe>,
        destination: serde_json::Value,
        destination_label: String,
        cut: bool,
        items: Vec<serde_json::Value>,
    },
}

pub struct DroidBridgeApp {
    pub page: Page,
    pub places: Places,
    pub mac_places: Vec<MacPlace>,
    pub location: BrowserLocation,
    pub client: Option<Client>,
    pub owned_daemon: Arc<Mutex<Option<Client>>>,
    pub look: Look,
    pub logo: Arc<Image>,
    pub placement: std::sync::mpsc::Sender<crate::Placement>,
    pub focus: FocusHandle,
    pub search: Entity<InputState>,

    // Service / connection state
    pub loading: bool,
    pub busy: bool,
    pub offline: Option<String>,
    pub error: Option<String>,
    pub notice: Option<String>,

    // Devices & storages
    pub devices: Vec<DeviceSummary>,
    pub selected_device_id: Option<String>,
    pub device_details: Option<DeviceDetails>,
    pub storages: Vec<StorageSummary>,
    pub selected_storage_key: Option<String>,

    // File browser
    pub current_path: String,
    pub raw_entries: Vec<FileEntry>,
    pub visible_entries: Vec<FileEntry>,
    pub selected_paths: HashSet<String>,
    pub last_selected_anchor: Option<usize>,
    pub sort_by: SortBy,
    pub sort_ascending: bool,
    pub browsing: bool,
    pub dragging: bool,
    pub context_menu: Option<ContextMenuState>,
    pub modal: Option<ModalState>,
    pub clipboard: FileClipboard,

    // Transfers & settings
    pub transfers: Vec<TransferItem>,
    pub show_transfers: bool,
    pub options: AppOptions,
    pub default_download_dir: String,
    pub preferred_device: Option<String>,
}

pub struct AppLaunchConfig {
    pub places: Places,
    pub look: Look,
    pub dir: PathBuf,
    pub fallback_theme: String,
    pub initial_page: Page,
    pub preferred_device: Option<String>,
    pub placement: std::sync::mpsc::Sender<crate::Placement>,
    pub owned_daemon: Arc<Mutex<Option<Client>>>,
}

impl DroidBridgeApp {
    pub fn new(config: AppLaunchConfig, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let AppLaunchConfig {
            places,
            look,
            dir,
            fallback_theme,
            initial_page,
            preferred_device,
            placement,
            owned_daemon,
        } = config;
        let focus = cx.focus_handle().tab_stop(true);
        focus.focus(window, cx);

        let search = cx.new(|cx| {
            let mut field = InputState::new(window, cx).placeholder("Filter files and folders");
            field.set_context_menu_enabled(false);
            field
        });
        cx.subscribe_in(
            &search,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => this.rebuild_entries(cx),
                InputEvent::PressEnter { .. } => {
                    this.focus.focus(window, cx);
                }
                _ => cx.notify(),
            },
        )
        .detach();

        // Watch look.json & system Dark/Light mode changes live
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(750))
                    .await;
                let Ok((old, dark)) = this.update_in(cx, |v, _, cx| {
                    (v.look.clone(), rf_ui::theme::dark(cx.window_appearance()))
                }) else {
                    break;
                };
                let (file, theme) = (crate::look::path(&dir), fallback_theme.clone());
                let next = cx
                    .background_spawn(async move { Look::read(&file, &theme, dark, Some(&old)) })
                    .await;
                if this
                    .update_in(cx, |v, window, cx| {
                        if v.look != next {
                            next.install(cx);
                            v.look = next;
                            window.set_background_appearance(v.look.background());
                            window.refresh();
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        let local_places = mac_places();
        let start_loc = BrowserLocation::Mac {
            path: places.downloads.clone(),
        };

        let mut app = Self {
            page: initial_page,
            places,
            mac_places: local_places,
            location: start_loc,
            client: None,
            owned_daemon,
            look,
            logo: Arc::new(Image::from_bytes(
                ImageFormat::PNG,
                include_bytes!("../../../assets/droidbridge-256.png").to_vec(),
            )),
            placement,
            focus,
            search,
            loading: true,
            busy: false,
            offline: None,
            error: None,
            notice: None,
            devices: Vec::new(),
            selected_device_id: None,
            device_details: None,
            storages: Vec::new(),
            selected_storage_key: None,
            current_path: String::new(),
            raw_entries: Vec::new(),
            visible_entries: Vec::new(),
            selected_paths: HashSet::new(),
            last_selected_anchor: None,
            sort_by: SortBy::Name,
            sort_ascending: true,
            browsing: false,
            dragging: false,
            context_menu: None,
            modal: None,
            clipboard: FileClipboard::default(),
            transfers: Vec::new(),
            show_transfers: true,
            options: AppOptions::default(),
            default_download_dir: String::new(),
            preferred_device,
        };

        app.connect_service(cx);

        // Background poll for devices & transfer progress
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let Ok((client, has_active, visible)) = this.update_in(cx, |v, window, _| {
                    let active = v.transfers.iter().any(TransferItem::is_active);
                    (v.client.clone(), active, window.is_visible())
                }) else {
                    break;
                };
                let delay = if has_active {
                    Duration::from_millis(350)
                } else if visible {
                    Duration::from_millis(1200)
                } else {
                    Duration::from_millis(3500)
                };
                cx.background_executor().timer(delay).await;
                let Some(client) = client else { continue };
                let snap = cx.background_spawn(async move { client.snapshot() }).await;
                if this
                    .update_in(cx, |v, _, cx| match snap {
                        Ok(s) => v.apply_snapshot(s, cx),
                        Err(e) => {
                            v.client = None;
                            v.offline = Some(e);
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        app
    }

    pub fn connect_service(&mut self, cx: &mut Context<Self>) {
        self.loading = true;
        self.offline = None;
        self.error = None;
        let places = self.places.clone();
        cx.spawn(async move |this, cx| {
            let res = cx.background_spawn(async move { places.connect() }).await;
            let _ = this.update(cx, |v, cx| {
                v.loading = false;
                match res {
                    Ok((client, snap, spawned)) => {
                        if spawned && let Ok(mut guard) = v.owned_daemon.lock() {
                            *guard = Some(client.clone());
                        }
                        v.client = Some(client);
                        v.apply_snapshot(snap, cx);
                        if v.devices.is_empty() && v.location.is_mac() {
                            v.reload_dir(cx);
                        }
                        v.refresh_devices(cx);
                    }
                    Err(e) => {
                        v.client = None;
                        v.offline = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn apply_snapshot(&mut self, snap: ServiceSnapshot, cx: &mut Context<Self>) {
        let had_active = self.transfers.iter().any(TransferItem::is_active);
        let now_active = snap.transfers.iter().any(TransferItem::is_active);
        self.devices = snap.devices;
        self.transfers = snap.transfers;
        self.options = snap.options;
        self.default_download_dir = snap.default_download_dir;

        // If active device disconnected, clear Android browser listing gracefully
        if let Some(sel) = &self.selected_device_id
            && let Some(dev) = self.devices.iter().find(|d| &d.id == sel)
            && dev.state == "disconnected"
        {
            self.storages.clear();
            self.device_details = None;
            if !self.location.is_mac() {
                self.raw_entries.clear();
                self.visible_entries.clear();
            }
        }

        // Auto-select preferred or first available device if none chosen yet
        if self.selected_device_id.is_none() && !self.devices.is_empty() {
            let target = self
                .preferred_device
                .as_ref()
                .and_then(|id| self.devices.iter().find(|d| &d.id == id))
                .or_else(|| self.devices.iter().find(|d| d.state != "disconnected"))
                .or_else(|| self.devices.first())
                .map(|d| d.id.clone());
            if let Some(id) = target {
                self.select_device(id, cx);
            }
        }

        // Refresh active directory when a transfer batch finishes
        if had_active && !now_active {
            self.reload_dir(cx);
        }
        cx.notify();
    }

    pub fn refresh_devices(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else {
            return self.connect_service(cx);
        };
        self.busy = true;
        self.error = None;
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move { client.refresh_devices() })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.busy = false;
                match res {
                    Ok(devs) => {
                        v.devices = devs;
                        if let Some(sel) = v.selected_device_id.clone() {
                            if let Some(d) = v.devices.iter().find(|d| d.id == sel)
                                && d.state != "disconnected"
                                && v.storages.is_empty()
                                && !v.location.is_mac()
                            {
                                v.select_device(sel, cx);
                            }
                        } else if let Some(first) =
                            v.devices.iter().find(|d| d.state != "disconnected")
                        {
                            v.select_device(first.id.clone(), cx);
                        }
                    }
                    Err(e) => v.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn select_mac_dir(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.location = BrowserLocation::Mac { path };
        self.selected_paths.clear();
        self.last_selected_anchor = None;
        self.context_menu = None;
        self.error = None;
        self.reload_dir(cx);
    }

    pub fn select_device(&mut self, device_id: String, cx: &mut Context<Self>) {
        self.selected_device_id = Some(device_id.clone());
        self.location = BrowserLocation::Android {
            device_id: device_id.clone(),
        };
        self.storages.clear();
        self.selected_storage_key = None;
        self.current_path.clear();
        self.raw_entries.clear();
        self.visible_entries.clear();
        self.selected_paths.clear();
        self.last_selected_anchor = None;
        self.context_menu = None;
        self.error = None;

        let Some(client) = self.client.clone() else {
            return;
        };
        self.browsing = true;
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move { client.connect_device(&device_id) })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.browsing = false;
                match res {
                    Ok(details) => {
                        v.storages = details.storages.clone();
                        if let Some(slot) = v.devices.iter_mut().find(|d| d.id == details.device.id)
                        {
                            *slot = details.device.clone();
                        }
                        v.device_details = Some(details);
                        if let Some(first) = v.storages.first() {
                            let key = first.storage_key.clone();
                            v.select_storage(key, cx);
                        }
                    }
                    Err(e) => {
                        v.error = Some(e);
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn disconnect_device(&mut self, device_id: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move { client.disconnect_device(&device_id) })
                .await;
            let _ = this.update(cx, |v, cx| {
                match res {
                    Ok(dev) => {
                        if let Some(slot) = v.devices.iter_mut().find(|d| d.id == dev.id) {
                            *slot = dev.clone();
                        }
                        if v.selected_device_id.as_ref() == Some(&dev.id) {
                            v.storages.clear();
                            v.selected_storage_key = None;
                            v.current_path.clear();
                            v.device_details = None;
                            if !v.location.is_mac() {
                                v.raw_entries.clear();
                                v.visible_entries.clear();
                            }
                        }
                    }
                    Err(e) => v.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn select_storage(&mut self, storage_key: String, cx: &mut Context<Self>) {
        if let Some(dev) = self.selected_device_id.clone() {
            self.location = BrowserLocation::Android { device_id: dev };
        }
        self.selected_storage_key = Some(storage_key.clone());
        self.navigate_to(storage_key, cx);
    }

    pub fn navigate_to(&mut self, path: String, cx: &mut Context<Self>) {
        if self.location.is_mac() {
            self.location = BrowserLocation::Mac {
                path: PathBuf::from(path),
            };
        } else {
            self.current_path = path;
        }
        self.selected_paths.clear();
        self.last_selected_anchor = None;
        self.context_menu = None;
        self.reload_dir(cx);
    }

    pub fn navigate_up(&mut self, cx: &mut Context<Self>) {
        match &self.location {
            BrowserLocation::Mac { path } => {
                if let Some(parent) = path.parent() {
                    self.select_mac_dir(parent.to_path_buf(), cx);
                }
            }
            BrowserLocation::Android { .. } => {
                if let Some((parent, _)) = self.current_path.rsplit_once('/') {
                    self.navigate_to(parent.to_string(), cx);
                }
            }
        }
    }

    pub fn reload_dir(&mut self, cx: &mut Context<Self>) {
        match &self.location {
            BrowserLocation::Mac { path } => {
                let path = path.clone();
                let show_hidden = self.options.show_hidden_files;
                self.browsing = true;
                self.error = None;
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_spawn(async move { read_local_dir(&path, show_hidden) })
                        .await;
                    let _ = this.update(cx, |v, cx| {
                        v.browsing = false;
                        match res {
                            Ok(entries) => {
                                v.raw_entries = entries;
                                v.rebuild_entries(cx);
                            }
                            Err(e) => {
                                v.raw_entries.clear();
                                v.visible_entries.clear();
                                v.error = Some(e);
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
                cx.notify();
            }
            BrowserLocation::Android { device_id } => {
                let Some(client) = self.client.clone() else {
                    return;
                };
                if self.current_path.is_empty() {
                    return;
                }
                let device_id = device_id.clone();
                let path = self.current_path.clone();
                self.browsing = true;
                self.error = None;
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_spawn(async move { client.list_dir(&device_id, &path) })
                        .await;
                    let _ = this.update(cx, |v, cx| {
                        v.browsing = false;
                        match res {
                            Ok(entries) => {
                                v.raw_entries = entries;
                                v.rebuild_entries(cx);
                            }
                            Err(e) => {
                                v.error = Some(e);
                            }
                        }
                        cx.notify();
                    });
                })
                .detach();
                cx.notify();
            }
        }
    }

    pub fn rebuild_entries(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().to_string();
        self.visible_entries =
            sort_and_filter(&self.raw_entries, &query, self.sort_by, self.sort_ascending);
        cx.notify();
    }

    pub fn set_sort(&mut self, by: SortBy, cx: &mut Context<Self>) {
        if self.sort_by == by {
            self.sort_ascending = !self.sort_ascending;
        } else {
            self.sort_by = by;
            self.sort_ascending = true;
        }
        self.rebuild_entries(cx);
    }

    pub fn select_row(
        &mut self,
        idx: usize,
        entry: &FileEntry,
        ev: &ClickEvent,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        if ev.click_count() >= 2 {
            self.open_entry(entry, cx);
            return;
        }
        if ev.modifiers().shift {
            let anchor = self.last_selected_anchor.unwrap_or(idx);
            let (lo, hi) = if anchor <= idx {
                (anchor, idx)
            } else {
                (idx, anchor)
            };
            if !ev.modifiers().platform {
                self.selected_paths.clear();
            }
            for i in lo..=hi {
                if let Some(row) = self.visible_entries.get(i) {
                    self.selected_paths.insert(row.path.clone());
                }
            }
        } else if ev.modifiers().platform {
            if !self.selected_paths.remove(&entry.path) {
                self.selected_paths.insert(entry.path.clone());
            }
            self.last_selected_anchor = Some(idx);
        } else {
            self.selected_paths.clear();
            self.selected_paths.insert(entry.path.clone());
            self.last_selected_anchor = Some(idx);
        }
        cx.notify();
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.selected_paths = self
            .visible_entries
            .iter()
            .map(|e| e.path.clone())
            .collect();
        self.context_menu = None;
        cx.notify();
    }

    pub fn selected_entries(&self) -> Vec<FileEntry> {
        self.visible_entries
            .iter()
            .filter(|e| self.selected_paths.contains(&e.path))
            .cloned()
            .collect()
    }

    pub fn clipboard_items_from_selection(&self) -> Vec<ClipboardItem> {
        self.selected_entries()
            .into_iter()
            .map(|e| {
                let source = match &self.location {
                    BrowserLocation::Mac { .. } => ClipboardSource::Mac {
                        path: PathBuf::from(&e.path),
                    },
                    BrowserLocation::Android { device_id } => ClipboardSource::Android {
                        device_id: device_id.clone(),
                        storage_key: e.storage_key.clone(),
                        path: e.path.clone(),
                    },
                };
                let is_dir = e.is_dir();
                ClipboardItem {
                    source,
                    name: e.name,
                    is_dir,
                    size: e.size,
                }
            })
            .collect()
    }

    pub fn copy_selected(&mut self, cx: &mut Context<Self>) {
        self.set_clipboard_from_selection(ClipboardOp::Copy, cx);
    }

    pub fn cut_selected(&mut self, cx: &mut Context<Self>) {
        if !self.menu_capabilities(self.current_item_target()).can_cut {
            self.error = Some("This location is read-only and does not support Cut.".into());
            cx.notify();
            return;
        }
        self.set_clipboard_from_selection(ClipboardOp::Cut, cx);
    }

    fn set_clipboard_from_selection(&mut self, op: ClipboardOp, cx: &mut Context<Self>) {
        let items = self.clipboard_items_from_selection();
        if items.is_empty() {
            return;
        }
        let count = items.len();
        let origin = match &self.location {
            BrowserLocation::Mac { path } => path.to_string_lossy().into_owned(),
            BrowserLocation::Android { .. } => self.current_path.clone(),
        };
        self.clipboard.set(op, origin, items);
        self.context_menu = None;
        let noun = if count == 1 { "item" } else { "items" };
        self.notice = Some(match op {
            ClipboardOp::Copy => format!("Copied {count} {noun} to clipboard."),
            ClipboardOp::Cut => format!("Cut {count} {noun} — choose a destination to move."),
        });
        cx.notify();
    }

    pub fn current_destination_endpoint(&self) -> Option<(serde_json::Value, String, bool)> {
        match &self.location {
            BrowserLocation::Mac { path } => Some((
                json!({
                    "transport": "local",
                    "path": path.to_string_lossy(),
                }),
                path.to_string_lossy().into_owned(),
                true,
            )),
            BrowserLocation::Android { device_id } => {
                if self.current_path.is_empty() || self.storages.is_empty() {
                    return None;
                }
                let writable = self
                    .storages
                    .iter()
                    .find(|s| Some(&s.storage_key) == self.selected_storage_key.as_ref())
                    .map(|s| s.is_writable)
                    .unwrap_or(true);
                Some((
                    json!({
                        "transport": "android",
                        "device_id": device_id,
                        "path": self.current_path,
                    }),
                    self.current_path.clone(),
                    writable,
                ))
            }
        }
    }

    pub fn paste_clipboard(&mut self, cx: &mut Context<Self>) {
        self.context_menu = None;
        if self.clipboard.is_empty() {
            return;
        }
        let Some((dest, dest_label, writable)) = self.current_destination_endpoint() else {
            self.error = Some("Open a Mac or Android destination folder first.".into());
            cx.notify();
            return;
        };
        if !writable {
            self.error = Some("Destination storage is read-only.".into());
            cx.notify();
            return;
        }
        let items = self.clipboard.to_wire_endpoints();
        let cut = self.clipboard.op == Some(ClipboardOp::Cut);
        self.paste_items_to(items, dest, dest_label, cut, cx);
    }

    pub fn paste_items_to(
        &mut self,
        items: Vec<serde_json::Value>,
        destination: serde_json::Value,
        destination_label: String,
        cut: bool,
        cx: &mut Context<Self>,
    ) {
        if items.is_empty() {
            return;
        }
        let Some(client) = self.client.clone() else {
            self.error = Some("DroidBridge service is offline.".into());
            cx.notify();
            return;
        };
        self.busy = true;
        self.error = None;
        let check_client = client.clone();
        let probe_items = items.clone();
        let probe_dst = destination.clone();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move {
                    check_client.probe_conflicts(&probe_items, probe_dst, cut, "fail")
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.busy = false;
                match res {
                    Ok(conflicts) if !conflicts.is_empty() => {
                        v.modal = Some(ModalState::ConflictPrompt {
                            conflicts,
                            destination,
                            destination_label,
                            cut,
                            items,
                        });
                    }
                    Ok(_) => {
                        v.execute_paste(items, destination, destination_label, cut, "rename", cx);
                    }
                    Err(e) => v.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn resolve_conflict_prompt(
        &mut self,
        policy: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ModalState::ConflictPrompt {
            destination,
            destination_label,
            cut,
            items,
            ..
        }) = self.modal.take()
        else {
            return;
        };
        self.focus.focus(window, cx);
        if policy == "cancel" {
            self.notice = Some("Paste cancelled.".into());
            cx.notify();
            return;
        }
        self.execute_paste(items, destination, destination_label, cut, policy, cx);
    }

    fn execute_paste(
        &mut self,
        items: Vec<serde_json::Value>,
        destination: serde_json::Value,
        destination_label: String,
        cut: bool,
        conflict_policy: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let policy = conflict_policy.to_string();
        self.show_transfers = true;
        self.busy = true;
        self.error = None;
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move { client.paste(&items, destination, cut, &policy) })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.busy = false;
                match res {
                    Ok(reply) => {
                        if cut {
                            v.clipboard.clear();
                        }
                        if !reply.warnings.is_empty() {
                            v.error = Some(reply.warnings.join(" · "));
                        }
                        let tx_count = reply.transfers.len();
                        let verb = if cut { "Moving" } else { "Copying" };
                        if tx_count > 0 {
                            v.notice =
                                Some(format!("{verb} {tx_count} file(s) to {destination_label}."));
                        } else if reply.created_dirs > 0 {
                            v.notice = Some(format!(
                                "Created {} folder(s) in {destination_label}.",
                                reply.created_dirs
                            ));
                        } else if reply.skipped > 0 {
                            v.notice =
                                Some(format!("Skipped {} conflicting item(s).", reply.skipped));
                        } else {
                            v.notice = Some(format!("Completed paste to {destination_label}."));
                        }
                        v.reload_dir(cx);
                    }
                    Err(e) => v.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn open_entry(&mut self, entry: &FileEntry, cx: &mut Context<Self>) {
        self.context_menu = None;
        match &self.location {
            BrowserLocation::Mac { .. } => {
                if entry.is_dir() {
                    self.select_mac_dir(PathBuf::from(&entry.path), cx);
                } else {
                    let p = entry.path.clone();
                    std::thread::spawn(move || {
                        let _ = std::process::Command::new("/usr/bin/open").arg(&p).status();
                    });
                }
            }
            BrowserLocation::Android { .. } => {
                if entry.is_dir() {
                    self.navigate_to(entry.path.clone(), cx);
                } else {
                    self.download_entry(entry, cx);
                }
            }
        }
    }

    pub fn open_in_finder(&mut self, entry: &FileEntry, cx: &mut Context<Self>) {
        self.context_menu = None;
        if !self.location.is_mac() {
            return;
        }
        let p = entry.path.clone();
        let is_dir = entry.is_dir();
        std::thread::spawn(move || {
            let mut cmd = std::process::Command::new("/usr/bin/open");
            if !is_dir {
                cmd.arg("-R");
            }
            let _ = cmd.arg(&p).status();
        });
        cx.notify();
    }

    pub fn open_get_info(&mut self, entry: &FileEntry, cx: &mut Context<Self>) {
        self.context_menu = None;
        let location_label = match &self.location {
            BrowserLocation::Mac { path } => path.to_string_lossy().into_owned(),
            BrowserLocation::Android { .. } => self.current_path.clone(),
        };
        self.modal = Some(ModalState::GetInfo {
            entry: entry.clone(),
            location_label,
            is_mac: self.location.is_mac(),
        });
        cx.notify();
    }

    pub fn open_new_folder_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self
            .menu_capabilities(self.current_empty_target())
            .can_create_folder
        {
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Folder name"));
        let handle = input.read(cx).focus_handle(cx);
        handle.focus(window, cx);
        self.modal = Some(ModalState::NewFolder { input });
        self.context_menu = None;
        cx.notify();
    }

    pub fn open_rename_modal(
        &mut self,
        entry: &FileEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = entry.name.clone();
        let input = cx.new(|cx| {
            let mut st = InputState::new(window, cx).placeholder("New name");
            st.set_value(name.clone(), window, cx);
            st
        });
        let handle = input.read(cx).focus_handle(cx);
        handle.focus(window, cx);
        self.modal = Some(ModalState::Rename {
            path: entry.path.clone(),
            original: entry.name.clone(),
            input,
            is_mac: self.location.is_mac(),
        });
        self.context_menu = None;
        cx.notify();
    }

    pub fn open_delete_modal(&mut self, entry: &FileEntry, cx: &mut Context<Self>) {
        self.modal = Some(ModalState::ConfirmDelete {
            targets: vec![(entry.path.clone(), entry.name.clone(), entry.is_dir())],
            is_mac: self.location.is_mac(),
        });
        self.context_menu = None;
        cx.notify();
    }

    pub fn open_delete_selected(&mut self, cx: &mut Context<Self>) {
        let targets: Vec<(String, String, bool)> = self
            .selected_entries()
            .into_iter()
            .map(|e| {
                let is_dir = e.is_dir();
                (e.path, e.name, is_dir)
            })
            .collect();
        if targets.is_empty() {
            return;
        }
        if !self
            .menu_capabilities(self.current_item_target())
            .can_delete
        {
            self.error = Some("Delete is not permitted on this storage.".into());
            cx.notify();
            return;
        }
        self.modal = Some(ModalState::ConfirmDelete {
            targets,
            is_mac: self.location.is_mac(),
        });
        self.context_menu = None;
        cx.notify();
    }

    pub fn submit_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(modal) = self.modal.take() else {
            return;
        };
        self.focus.focus(window, cx);

        match modal {
            ModalState::NewFolder { input } => {
                let name = input.read(cx).value().trim().to_string();
                if name.is_empty() {
                    self.error = Some("Folder name cannot be empty.".into());
                    cx.notify();
                    return;
                }
                match &self.location {
                    BrowserLocation::Mac { path } => {
                        let target = path.join(&name);
                        self.busy = true;
                        cx.spawn(async move |this, cx| {
                            let res = cx
                                .background_spawn(async move {
                                    std::fs::create_dir(&target).map_err(|e| e.to_string())
                                })
                                .await;
                            let _ = this.update(cx, |v, cx| {
                                v.busy = false;
                                match res {
                                    Ok(()) => v.reload_dir(cx),
                                    Err(e) => v.error = Some(e),
                                }
                                cx.notify();
                            });
                        })
                        .detach();
                    }
                    BrowserLocation::Android { device_id } => {
                        let Some(client) = self.client.clone() else {
                            return;
                        };
                        let device_id = device_id.clone();
                        let path = format!("{}/{}", self.current_path, name);
                        self.busy = true;
                        cx.spawn(async move |this, cx| {
                            let res = cx
                                .background_spawn(
                                    async move { client.create_dir(&device_id, &path) },
                                )
                                .await;
                            let _ = this.update(cx, |v, cx| {
                                v.busy = false;
                                match res {
                                    Ok(_) => v.reload_dir(cx),
                                    Err(e) => v.error = Some(e),
                                }
                                cx.notify();
                            });
                        })
                        .detach();
                    }
                }
            }
            ModalState::Rename {
                path,
                original,
                input,
                is_mac,
            } => {
                let new_name = input.read(cx).value().trim().to_string();
                if new_name.is_empty() || new_name == original {
                    cx.notify();
                    return;
                }
                if is_mac {
                    let old_path = PathBuf::from(&path);
                    let Some(parent) = old_path.parent().map(PathBuf::from) else {
                        return;
                    };
                    if new_name.contains('/') || new_name.contains('\\') {
                        self.error = Some("Invalid filename.".into());
                        cx.notify();
                        return;
                    }
                    let new_path = parent.join(&new_name);
                    self.busy = true;
                    cx.spawn(async move |this, cx| {
                        let res = cx
                            .background_spawn(async move {
                                std::fs::rename(&old_path, &new_path).map_err(|e| e.to_string())
                            })
                            .await;
                        let _ = this.update(cx, |v, cx| {
                            v.busy = false;
                            match res {
                                Ok(()) => v.reload_dir(cx),
                                Err(e) => v.error = Some(e),
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                } else {
                    let Some(client) = self.client.clone() else {
                        return;
                    };
                    let Some(device_id) = self.selected_device_id.clone() else {
                        return;
                    };
                    self.busy = true;
                    cx.spawn(async move |this, cx| {
                        let res = cx
                            .background_spawn(async move {
                                client.rename_entry(&device_id, &path, &new_name)
                            })
                            .await;
                        let _ = this.update(cx, |v, cx| {
                            v.busy = false;
                            match res {
                                Ok(_) => v.reload_dir(cx),
                                Err(e) => v.error = Some(e),
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
            ModalState::ConfirmDelete { targets, is_mac } => {
                if is_mac {
                    self.busy = true;
                    cx.spawn(async move |this, cx| {
                        let res = cx
                            .background_spawn(async move {
                                for (path, _, is_dir) in targets {
                                    let pb = PathBuf::from(&path);
                                    if is_dir {
                                        std::fs::remove_dir_all(&pb).map_err(|e| e.to_string())?;
                                    } else {
                                        std::fs::remove_file(&pb).map_err(|e| e.to_string())?;
                                    }
                                }
                                Ok::<(), String>(())
                            })
                            .await;
                        let _ = this.update(cx, |v, cx| {
                            v.busy = false;
                            v.selected_paths.clear();
                            match res {
                                Ok(()) => v.reload_dir(cx),
                                Err(e) => v.error = Some(e),
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                } else {
                    let Some(client) = self.client.clone() else {
                        return;
                    };
                    let Some(device_id) = self.selected_device_id.clone() else {
                        return;
                    };
                    self.busy = true;
                    cx.spawn(async move |this, cx| {
                        let res = cx
                            .background_spawn(async move {
                                for (path, _, _) in targets {
                                    client.delete_entry(&device_id, &path)?;
                                }
                                Ok::<(), String>(())
                            })
                            .await;
                        let _ = this.update(cx, |v, cx| {
                            v.busy = false;
                            v.selected_paths.clear();
                            match res {
                                Ok(()) => v.reload_dir(cx),
                                Err(e) => v.error = Some(e),
                            }
                            cx.notify();
                        });
                    })
                    .detach();
                }
            }
            ModalState::GetInfo { .. } | ModalState::ConflictPrompt { .. } => {}
        }
        cx.notify();
    }

    pub fn prompt_upload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.location.is_mac() || self.current_path.is_empty() {
            return;
        }
        let result = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some("Upload files or folders to Android device".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = result.await {
                let _ = this.update(cx, |v, cx| v.upload_paths(paths, cx));
            }
        })
        .detach();
    }

    pub fn upload_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            return;
        }
        let items: Vec<serde_json::Value> = paths
            .into_iter()
            .map(|p| {
                json!({
                    "transport": "local",
                    "path": p.to_string_lossy(),
                })
            })
            .collect();
        if self.location.is_mac() {
            if let Some((dest, label, _)) = self.current_destination_endpoint() {
                self.paste_items_to(items, dest, label, false, cx);
            }
            return;
        }
        let Some(device_id) = self.selected_device_id.clone() else {
            return;
        };
        if self.current_path.is_empty() {
            return;
        }
        let dest = json!({
            "transport": "android",
            "device_id": device_id,
            "path": self.current_path,
        });
        let label = self.current_path.clone();
        self.paste_items_to(items, dest, label, false, cx);
    }

    pub fn download_entry(&mut self, entry: &FileEntry, cx: &mut Context<Self>) {
        let Some(device_id) = self.selected_device_id.clone() else {
            return;
        };
        if entry.is_dir() {
            let dest_dir = self.effective_download_target();
            let items = vec![json!({
                "transport": "android",
                "device_id": device_id,
                "path": entry.path,
            })];
            let dst = json!({
                "transport": "local",
                "path": dest_dir,
            });
            self.paste_items_to(items, dst, dest_dir, false, cx);
            return;
        }
        let Some(client) = self.client.clone() else {
            return;
        };
        let remote = entry.path.clone();
        self.show_transfers = true;
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move { client.download_file(&device_id, &remote, None) })
                .await;
            let _ = this.update(cx, |v, cx| {
                match res {
                    Ok(tx) => {
                        v.notice =
                            Some(format!("Downloading {} to {}", tx.filename, tx.local_path));
                    }
                    Err(e) => v.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn effective_download_target(&self) -> String {
        self.options
            .default_download_dir
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| {
                if !self.default_download_dir.is_empty() {
                    self.default_download_dir.clone()
                } else {
                    self.places.downloads.to_string_lossy().into_owned()
                }
            })
    }

    pub fn download_selected(&mut self, cx: &mut Context<Self>) {
        if self.location.is_mac() {
            return;
        }
        let selected = self.selected_entries();
        if selected.is_empty() {
            return;
        }
        let Some(device_id) = self.selected_device_id.clone() else {
            return;
        };
        let dest_dir = self.effective_download_target();
        let items: Vec<serde_json::Value> = selected
            .into_iter()
            .map(|e| {
                json!({
                    "transport": "android",
                    "device_id": device_id,
                    "path": e.path,
                })
            })
            .collect();
        let dst = json!({
            "transport": "local",
            "path": dest_dir,
        });
        self.paste_items_to(items, dst, dest_dir, false, cx);
    }

    pub fn cancel_transfer(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move { client.cancel_transfer(&id) })
                .await;
            let _ = this.update(cx, |v, cx| {
                if let Err(e) = res {
                    v.error = Some(e);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn retry_transfer(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move { client.retry_transfer(&id) })
                .await;
            let _ = this.update(cx, |v, cx| {
                match res {
                    Ok(tx) => {
                        v.notice = Some(format!("Retrying {}…", tx.filename));
                    }
                    Err(e) => v.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn clear_finished_transfers(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let _ = cx
                .background_spawn(async move { client.clear_finished() })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.transfers.retain(TransferItem::is_active);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn choose_download_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let result = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Select default download folder".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = result.await
                && let Some(dir) = paths.first()
            {
                let path_str = dir.to_string_lossy().into_owned();
                let _ = this.update(cx, |v, cx| {
                    v.update_option(json!({ "default_download_dir": path_str }), cx);
                });
            }
        })
        .detach();
    }

    pub fn update_option(&mut self, patch: serde_json::Value, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_spawn(async move { client.set_options(patch) })
                .await;
            let _ = this.update(cx, |v, cx| {
                match res {
                    Ok(opts) => {
                        if let Some(dir) = &opts.default_download_dir {
                            v.default_download_dir = dir.clone();
                        }
                        v.options = opts;
                    }
                    Err(e) => v.error = Some(e),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn navigate_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        self.modal = None;
        self.context_menu = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    pub fn current_item_target(&self) -> ContextTarget {
        if self.location.is_mac() {
            ContextTarget::MacItem
        } else {
            ContextTarget::AndroidItem
        }
    }

    pub fn current_empty_target(&self) -> ContextTarget {
        if self.location.is_mac() {
            ContextTarget::MacEmpty
        } else {
            ContextTarget::AndroidEmpty
        }
    }

    pub fn menu_capabilities(&self, _target: ContextTarget) -> MenuCapabilities {
        match &self.location {
            BrowserLocation::Mac { .. } => MenuCapabilities {
                selection_count: self.selected_paths.len(),
                has_clipboard: !self.clipboard.is_empty(),
                destination_writable: true,
                has_active_dir: true,
                can_cut: true,
                can_rename: true,
                can_delete: true,
                can_create_folder: true,
                has_entries: !self.visible_entries.is_empty(),
            },
            BrowserLocation::Android { .. } => {
                let has_dir = !self.current_path.is_empty() && !self.storages.is_empty();
                let storage_writable = self
                    .storages
                    .iter()
                    .find(|s| Some(&s.storage_key) == self.selected_storage_key.as_ref())
                    .map(|s| s.is_writable)
                    .unwrap_or(false);
                let details = self.device_details.as_ref();
                let can_delete = details.map(|d| d.can_delete).unwrap_or(false);
                let can_rename = details.map(|d| d.can_rename).unwrap_or(false);
                let can_create = details.map(|d| d.can_create_folder).unwrap_or(false);
                MenuCapabilities {
                    selection_count: self.selected_paths.len(),
                    has_clipboard: !self.clipboard.is_empty(),
                    destination_writable: storage_writable,
                    has_active_dir: has_dir,
                    can_cut: can_delete,
                    can_rename,
                    can_delete,
                    can_create_folder: can_create && has_dir,
                    has_entries: !self.visible_entries.is_empty(),
                }
            }
        }
    }

    pub fn run_context_command(
        &mut self,
        cmd: ContextCommand,
        entry: Option<FileEntry>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.context_menu = None;
        match cmd {
            ContextCommand::Open => {
                if let Some(e) = entry.or_else(|| self.selected_entries().into_iter().next()) {
                    self.open_entry(&e, cx);
                }
            }
            ContextCommand::OpenInFinder => {
                if let Some(e) = entry.or_else(|| self.selected_entries().into_iter().next()) {
                    self.open_in_finder(&e, cx);
                }
            }
            ContextCommand::Copy => self.copy_selected(cx),
            ContextCommand::Cut => self.cut_selected(cx),
            ContextCommand::Paste => self.paste_clipboard(cx),
            ContextCommand::NewFolder => self.open_new_folder_modal(window, cx),
            ContextCommand::Refresh => self.reload_dir(cx),
            ContextCommand::Rename => {
                if let Some(e) = entry.or_else(|| self.selected_entries().into_iter().next()) {
                    self.open_rename_modal(&e, window, cx);
                }
            }
            ContextCommand::Delete => {
                if self.selected_paths.len() > 1 {
                    self.open_delete_selected(cx);
                } else if let Some(e) = entry.or_else(|| self.selected_entries().into_iter().next())
                {
                    self.open_delete_modal(&e, cx);
                }
            }
            ContextCommand::GetInfo => {
                if let Some(e) = entry.or_else(|| self.selected_entries().into_iter().next()) {
                    self.open_get_info(&e, cx);
                }
            }
            ContextCommand::SelectAll => self.select_all(cx),
        }
    }

    pub fn handle_shortcut(
        &mut self,
        key: &str,
        platform_mod: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let input_focused = self.search.read(cx).focus_handle(cx).is_focused(window);
        let modal_open = self.modal.is_some();
        let Some(action) = shortcut_action(key, platform_mod, input_focused, modal_open) else {
            return false;
        };
        if self.page != Page::Browser {
            return false;
        }
        match action {
            ShortcutAction::Copy => self.copy_selected(cx),
            ShortcutAction::Cut => self.cut_selected(cx),
            ShortcutAction::Paste => self.paste_clipboard(cx),
            ShortcutAction::SelectAll => self.select_all(cx),
            ShortcutAction::Delete => self.open_delete_selected(cx),
            ShortcutAction::Open => {
                let selected = self.selected_entries();
                if selected.len() == 1 {
                    self.open_entry(&selected[0], cx);
                }
            }
        }
        true
    }
}
