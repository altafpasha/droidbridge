use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::*;
use rf_ui::input::{InputEvent, InputState};
use serde_json::json;

use crate::client::{Client, Places};
use crate::launch::Page;
use crate::look::Look;
use crate::model::{
    AppOptions, DeviceDetails, DeviceSummary, FileEntry, ServiceSnapshot, SortBy, StorageSummary,
    TransferItem, sort_and_filter,
};

#[derive(Clone, Debug)]
pub enum ModalState {
    NewFolder {
        input: Entity<InputState>,
    },
    Rename {
        path: String,
        original: String,
        input: Entity<InputState>,
    },
    ConfirmDelete {
        path: String,
        name: String,
        is_dir: bool,
    },
}

pub struct DroidBridgeApp {
    pub page: Page,
    pub places: Places,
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
    pub sort_by: SortBy,
    pub sort_ascending: bool,
    pub browsing: bool,
    pub dragging: bool,
    pub context_menu: Option<(FileEntry, Point<Pixels>)>,
    pub modal: Option<ModalState>,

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

        let mut app = Self {
            page: initial_page,
            places,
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
            sort_by: SortBy::Name,
            sort_ascending: true,
            browsing: false,
            dragging: false,
            context_menu: None,
            modal: None,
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

        // If active device disconnected, clear directory listing gracefully
        if let Some(sel) = &self.selected_device_id
            && let Some(dev) = self.devices.iter().find(|d| &d.id == sel)
            && dev.state == "disconnected"
        {
            self.storages.clear();
            self.raw_entries.clear();
            self.visible_entries.clear();
            self.device_details = None;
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

        // Refresh active folder when a transfer just finished
        if had_active
            && !now_active
            && self.selected_device_id.is_some()
            && !self.current_path.is_empty()
        {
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

    pub fn select_device(&mut self, device_id: String, cx: &mut Context<Self>) {
        self.selected_device_id = Some(device_id.clone());
        self.storages.clear();
        self.selected_storage_key = None;
        self.current_path.clear();
        self.raw_entries.clear();
        self.visible_entries.clear();
        self.selected_paths.clear();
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
                            v.raw_entries.clear();
                            v.visible_entries.clear();
                            v.device_details = None;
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
        self.selected_storage_key = Some(storage_key.clone());
        self.navigate_to(storage_key, cx);
    }

    pub fn navigate_to(&mut self, path: String, cx: &mut Context<Self>) {
        self.current_path = path.clone();
        self.selected_paths.clear();
        self.context_menu = None;
        self.reload_dir(cx);
    }

    pub fn navigate_up(&mut self, cx: &mut Context<Self>) {
        if let Some((parent, _)) = self.current_path.rsplit_once('/') {
            self.navigate_to(parent.to_string(), cx);
        }
    }

    pub fn reload_dir(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let Some(device_id) = self.selected_device_id.clone() else {
            return;
        };
        if self.current_path.is_empty() {
            return;
        }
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

    pub fn open_new_folder_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.current_path.is_empty() {
            return;
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Folder name"));
        let handle = input.read(cx).focus_handle(cx);
        handle.focus(window, cx);
        self.modal = Some(ModalState::NewFolder { input });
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
        });
        self.context_menu = None;
        cx.notify();
    }

    pub fn open_delete_modal(&mut self, entry: &FileEntry, cx: &mut Context<Self>) {
        self.modal = Some(ModalState::ConfirmDelete {
            path: entry.path.clone(),
            name: entry.name.clone(),
            is_dir: entry.is_dir(),
        });
        self.context_menu = None;
        cx.notify();
    }

    pub fn submit_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(modal) = self.modal.take() else {
            return;
        };
        let Some(client) = self.client.clone() else {
            return;
        };
        let Some(device_id) = self.selected_device_id.clone() else {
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
                let path = format!("{}/{}", self.current_path, name);
                self.busy = true;
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_spawn(async move { client.create_dir(&device_id, &path) })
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
            ModalState::Rename {
                path,
                original,
                input,
            } => {
                let new_name = input.read(cx).value().trim().to_string();
                if new_name.is_empty() || new_name == original {
                    cx.notify();
                    return;
                }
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
            ModalState::ConfirmDelete { path, .. } => {
                self.busy = true;
                cx.spawn(async move |this, cx| {
                    let res = cx
                        .background_spawn(async move { client.delete_entry(&device_id, &path) })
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
        }
        cx.notify();
    }

    pub fn prompt_upload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.current_path.is_empty() {
            return;
        }
        let result = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Upload files to Android device".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = result.await {
                let _ = this.update(cx, |v, cx| v.upload_paths(paths, cx));
            }
        })
        .detach();
    }

    pub fn upload_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some(client) = self.client.clone() else {
            return;
        };
        let Some(device_id) = self.selected_device_id.clone() else {
            return;
        };
        if self.current_path.is_empty() {
            return;
        }
        let base = self.current_path.clone();
        self.show_transfers = true;
        cx.spawn(async move |this, cx| {
            let mut last_err = None;
            for local in paths {
                if !local.is_file() {
                    continue;
                }
                let Some(name) = local
                    .file_name()
                    .and_then(|s| s.to_str())
                    .map(str::to_string)
                else {
                    continue;
                };
                let remote = format!("{base}/{name}");
                let local_str = local.to_string_lossy().into_owned();
                let c = client.clone();
                let d = device_id.clone();
                let res = cx
                    .background_spawn(async move { c.upload_file(&d, &local_str, &remote) })
                    .await;
                if let Err(e) = res {
                    last_err = Some(e);
                }
            }
            let _ = this.update(cx, |v, cx| {
                if let Some(e) = last_err {
                    v.error = Some(e);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn download_entry(&mut self, entry: &FileEntry, cx: &mut Context<Self>) {
        if entry.is_dir() {
            return;
        }
        let Some(client) = self.client.clone() else {
            return;
        };
        let Some(device_id) = self.selected_device_id.clone() else {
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

    pub fn download_selected(&mut self, cx: &mut Context<Self>) {
        let selected: Vec<FileEntry> = self
            .visible_entries
            .iter()
            .filter(|e| !e.is_dir() && self.selected_paths.contains(&e.path))
            .cloned()
            .collect();
        for entry in selected {
            self.download_entry(&entry, cx);
        }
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
}
