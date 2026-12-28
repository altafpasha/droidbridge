use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::model::{Breadcrumb, FileEntry};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardOp {
    Copy,
    Cut,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClipboardSource {
    Mac {
        path: PathBuf,
    },
    Android {
        device_id: String,
        storage_key: String,
        path: String,
    },
}

impl ClipboardSource {
    pub fn to_wire_endpoint(&self) -> Value {
        match self {
            Self::Mac { path } => json!({
                "transport": "local",
                "path": path.to_string_lossy(),
            }),
            Self::Android {
                device_id, path, ..
            } => json!({
                "transport": "android",
                "device_id": device_id,
                "path": path,
            }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardItem {
    pub source: ClipboardSource,
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileClipboard {
    pub op: Option<ClipboardOp>,
    pub origin_label: String,
    pub items: Vec<ClipboardItem>,
}

impl FileClipboard {
    pub fn set(&mut self, op: ClipboardOp, origin_label: String, items: Vec<ClipboardItem>) {
        if items.is_empty() {
            self.clear();
            return;
        }
        self.op = Some(op);
        self.origin_label = origin_label;
        self.items = items;
    }

    pub fn clear(&mut self) {
        self.op = None;
        self.origin_label.clear();
        self.items.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty() || self.op.is_none()
    }

    pub fn is_cut_entry(&self, entry: &FileEntry, location: &BrowserLocation) -> bool {
        if self.op != Some(ClipboardOp::Cut) {
            return false;
        }
        self.items
            .iter()
            .any(|item| match (&item.source, location) {
                (ClipboardSource::Mac { path }, BrowserLocation::Mac { .. }) => {
                    path.to_string_lossy() == entry.path
                }
                (
                    ClipboardSource::Android {
                        device_id, path, ..
                    },
                    BrowserLocation::Android {
                        device_id: active_dev,
                    },
                ) => device_id == active_dev && path == &entry.path,
                _ => false,
            })
    }

    pub fn to_wire_endpoints(&self) -> Vec<Value> {
        self.items
            .iter()
            .map(|i| i.source.to_wire_endpoint())
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserLocation {
    Android { device_id: String },
    Mac { path: PathBuf },
}

impl BrowserLocation {
    pub fn is_mac(&self) -> bool {
        matches!(self, Self::Mac { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MacPlace {
    pub id: &'static str,
    pub label: String,
    pub path: PathBuf,
}

pub fn mac_places() -> Vec<MacPlace> {
    let mut places = Vec::new();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        for (id, label, sub) in [
            ("mac-downloads", "Downloads", Some("Downloads")),
            ("mac-desktop", "Desktop", Some("Desktop")),
            ("mac-documents", "Documents", Some("Documents")),
            ("mac-home", "Home", None),
        ] {
            let p = match sub {
                Some(s) => home.join(s),
                None => home.clone(),
            };
            if p.is_dir() {
                places.push(MacPlace {
                    id,
                    label: label.to_string(),
                    path: p,
                });
            }
        }
    }
    places.push(MacPlace {
        id: "mac-root",
        label: "Macintosh HD".to_string(),
        path: PathBuf::from("/"),
    });
    places
}

pub fn read_local_dir(path: &Path, show_hidden: bool) -> Result<Vec<FileEntry>, String> {
    let rd =
        std::fs::read_dir(path).map_err(|e| format!("Could not open '{}': {e}", path.display()))?;
    let mut entries = Vec::new();
    for item in rd.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        if !show_hidden && name.starts_with('.') {
            continue;
        }
        let Ok(meta) = item.metadata() else {
            continue;
        };
        let is_dir = meta.is_dir();
        let modified_unix_ms = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64);
        let mime_hint = if is_dir {
            Some("inode/directory".to_string())
        } else {
            infer_mime_hint(&name)
        };
        entries.push(FileEntry {
            path: item.path().to_string_lossy().into_owned(),
            storage_key: "mac".to_string(),
            name,
            kind: if is_dir {
                "directory".to_string()
            } else {
                "file".to_string()
            },
            size: if is_dir { 0 } else { meta.len() },
            modified_unix_ms,
            created_unix_ms: None,
            format_code: 0,
            mime_hint,
        });
    }
    Ok(entries)
}

fn infer_mime_hint(name: &str) -> Option<String> {
    let lower = name.to_lowercase();
    if lower.ends_with(".jpg")
        || lower.ends_with(".jpeg")
        || lower.ends_with(".png")
        || lower.ends_with(".webp")
        || lower.ends_with(".heic")
        || lower.ends_with(".gif")
    {
        Some("image".to_string())
    } else if lower.ends_with(".mp4")
        || lower.ends_with(".mov")
        || lower.ends_with(".mkv")
        || lower.ends_with(".webm")
    {
        Some("video".to_string())
    } else if lower.ends_with(".mp3")
        || lower.ends_with(".m4a")
        || lower.ends_with(".flac")
        || lower.ends_with(".wav")
    {
        Some("audio".to_string())
    } else {
        None
    }
}

pub fn local_breadcrumbs(path: &Path) -> Vec<Breadcrumb> {
    let mut crumbs = vec![Breadcrumb {
        label: "Macintosh HD".to_string(),
        path: "/".to_string(),
    }];
    let mut acc = PathBuf::from("/");
    for comp in path.components() {
        if let std::path::Component::Normal(seg) = comp {
            acc.push(seg);
            crumbs.push(Breadcrumb {
                label: seg.to_string_lossy().into_owned(),
                path: acc.to_string_lossy().into_owned(),
            });
        }
    }
    crumbs
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextTarget {
    AndroidItem,
    AndroidEmpty,
    MacItem,
    MacEmpty,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextCommand {
    Open,
    OpenInFinder,
    Copy,
    Cut,
    Paste,
    NewFolder,
    Refresh,
    Rename,
    Delete,
    GetInfo,
    SelectAll,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextMenuItemSpec {
    pub command: ContextCommand,
    pub label: &'static str,
    pub shortcut: Option<&'static str>,
    pub enabled: bool,
    pub danger: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MenuCapabilities {
    pub selection_count: usize,
    pub has_clipboard: bool,
    pub destination_writable: bool,
    pub has_active_dir: bool,
    pub can_cut: bool,
    pub can_rename: bool,
    pub can_delete: bool,
    pub can_create_folder: bool,
    pub has_entries: bool,
}

pub fn context_menu_spec(
    target: ContextTarget,
    caps: MenuCapabilities,
) -> Vec<ContextMenuItemSpec> {
    let item = |command, label, shortcut, enabled, danger| ContextMenuItemSpec {
        command,
        label,
        shortcut,
        enabled,
        danger,
    };
    let single = caps.selection_count == 1;
    match target {
        ContextTarget::AndroidItem => vec![
            item(ContextCommand::Open, "Open", Some("↩"), single, false),
            item(
                ContextCommand::Copy,
                "Copy",
                Some("⌘C"),
                caps.selection_count > 0,
                false,
            ),
            item(
                ContextCommand::Cut,
                "Cut",
                Some("⌘X"),
                caps.selection_count > 0 && caps.can_cut,
                false,
            ),
            item(
                ContextCommand::Rename,
                "Rename",
                None,
                single && caps.can_rename,
                false,
            ),
            item(
                ContextCommand::Delete,
                "Delete",
                Some("⌫"),
                caps.selection_count > 0 && caps.can_delete,
                true,
            ),
            item(ContextCommand::GetInfo, "Get Info", None, single, false),
            item(
                ContextCommand::SelectAll,
                "Select All",
                Some("⌘A"),
                caps.has_entries,
                false,
            ),
        ],
        ContextTarget::AndroidEmpty => vec![
            item(
                ContextCommand::Paste,
                "Paste",
                Some("⌘V"),
                caps.has_clipboard && caps.has_active_dir && caps.destination_writable,
                false,
            ),
            item(
                ContextCommand::NewFolder,
                "New Folder",
                None,
                caps.has_active_dir && caps.can_create_folder,
                false,
            ),
            item(
                ContextCommand::Refresh,
                "Refresh",
                Some("⌘R"),
                caps.has_active_dir,
                false,
            ),
            item(
                ContextCommand::SelectAll,
                "Select All",
                Some("⌘A"),
                caps.has_entries,
                false,
            ),
        ],
        ContextTarget::MacItem => vec![
            item(
                ContextCommand::OpenInFinder,
                "Open in Finder",
                None,
                caps.selection_count > 0,
                false,
            ),
            item(
                ContextCommand::Copy,
                "Copy",
                Some("⌘C"),
                caps.selection_count > 0,
                false,
            ),
            item(
                ContextCommand::Cut,
                "Cut",
                Some("⌘X"),
                caps.selection_count > 0 && caps.can_cut,
                false,
            ),
            item(
                ContextCommand::Rename,
                "Rename",
                None,
                single && caps.can_rename,
                false,
            ),
            item(
                ContextCommand::Delete,
                "Delete",
                Some("⌫"),
                caps.selection_count > 0 && caps.can_delete,
                true,
            ),
            item(ContextCommand::GetInfo, "Get Info", None, single, false),
        ],
        ContextTarget::MacEmpty => vec![
            item(
                ContextCommand::Paste,
                "Paste",
                Some("⌘V"),
                caps.has_clipboard && caps.has_active_dir && caps.destination_writable,
                false,
            ),
            item(
                ContextCommand::NewFolder,
                "New Folder",
                None,
                caps.has_active_dir && caps.can_create_folder,
                false,
            ),
            item(
                ContextCommand::Refresh,
                "Refresh",
                Some("⌘R"),
                caps.has_active_dir,
                false,
            ),
        ],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShortcutAction {
    Copy,
    Cut,
    Paste,
    SelectAll,
    Delete,
    Open,
}

pub fn shortcut_action(
    key: &str,
    platform_mod: bool,
    input_focused: bool,
    modal_open: bool,
) -> Option<ShortcutAction> {
    if input_focused || modal_open {
        return None;
    }
    if platform_mod {
        match key {
            "c" => Some(ShortcutAction::Copy),
            "x" => Some(ShortcutAction::Cut),
            "v" => Some(ShortcutAction::Paste),
            "a" => Some(ShortcutAction::SelectAll),
            "backspace" | "delete" => Some(ShortcutAction::Delete),
            _ => None,
        }
    } else {
        match key {
            "backspace" | "delete" => Some(ShortcutAction::Delete),
            "enter" | "return" => Some(ShortcutAction::Open),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_preserves_multi_item_references_across_navigation() {
        let mut cb = FileClipboard::default();
        assert!(cb.is_empty());

        let items = vec![
            ClipboardItem {
                source: ClipboardSource::Android {
                    device_id: "phone-1".into(),
                    storage_key: "00010001".into(),
                    path: "00010001/DCIM/a.jpg".into(),
                },
                name: "a.jpg".into(),
                is_dir: false,
                size: 1024,
            },
            ClipboardItem {
                source: ClipboardSource::Android {
                    device_id: "phone-1".into(),
                    storage_key: "00010001".into(),
                    path: "00010001/DCIM/Vacation".into(),
                },
                name: "Vacation".into(),
                is_dir: true,
                size: 0,
            },
        ];
        cb.set(ClipboardOp::Cut, "00010001/DCIM".into(), items);
        assert_eq!(cb.items.len(), 2);

        // Moving browser location to Mac does not alter clipboard state
        let mac_loc = BrowserLocation::Mac {
            path: PathBuf::from("/Users/Apple/Downloads"),
        };
        assert!(mac_loc.is_mac());
        assert!(!cb.is_empty());
        let wire = cb.to_wire_endpoints();
        assert_eq!(wire[0]["transport"], "android");
        assert_eq!(wire[1]["path"], "00010001/DCIM/Vacation");

        // Cut highlight applies only on originating device + matching entry
        let entry = FileEntry {
            path: "00010001/DCIM/a.jpg".into(),
            storage_key: "00010001".into(),
            name: "a.jpg".into(),
            kind: "file".into(),
            size: 1024,
            modified_unix_ms: None,
            created_unix_ms: None,
            format_code: 0,
            mime_hint: None,
        };
        assert!(cb.is_cut_entry(
            &entry,
            &BrowserLocation::Android {
                device_id: "phone-1".into()
            }
        ));
        assert!(!cb.is_cut_entry(&entry, &mac_loc));
    }

    #[test]
    fn context_menus_cover_required_items_and_disable_unavailable() {
        let android_item = context_menu_spec(
            ContextTarget::AndroidItem,
            MenuCapabilities {
                selection_count: 1,
                has_clipboard: false,
                destination_writable: true,
                has_active_dir: true,
                can_cut: true,
                can_rename: true,
                can_delete: true,
                can_create_folder: true,
                has_entries: true,
            },
        );
        let labels: Vec<&str> = android_item.iter().map(|i| i.label).collect();
        assert_eq!(
            labels,
            vec![
                "Open",
                "Copy",
                "Cut",
                "Rename",
                "Delete",
                "Get Info",
                "Select All"
            ]
        );
        assert!(android_item.iter().all(|i| i.enabled));

        // Multi-select disables Open / Rename / Get Info cleanly
        let android_multi = context_menu_spec(
            ContextTarget::AndroidItem,
            MenuCapabilities {
                selection_count: 3,
                has_clipboard: false,
                destination_writable: true,
                has_active_dir: true,
                can_cut: true,
                can_rename: true,
                can_delete: true,
                can_create_folder: true,
                has_entries: true,
            },
        );
        assert!(!android_multi[0].enabled); // Open
        assert!(android_multi[1].enabled); // Copy
        assert!(!android_multi[3].enabled); // Rename
        assert!(android_multi[4].enabled); // Delete

        // Empty Android space without clipboard disables Paste
        let android_empty = context_menu_spec(
            ContextTarget::AndroidEmpty,
            MenuCapabilities {
                selection_count: 0,
                has_clipboard: false,
                destination_writable: true,
                has_active_dir: true,
                can_cut: true,
                can_rename: true,
                can_delete: true,
                can_create_folder: true,
                has_entries: false,
            },
        );
        assert_eq!(
            android_empty.iter().map(|i| i.label).collect::<Vec<_>>(),
            vec!["Paste", "New Folder", "Refresh", "Select All"]
        );
        assert!(!android_empty[0].enabled); // Paste
        assert!(android_empty[1].enabled); // New Folder
        assert!(!android_empty[3].enabled); // Select All

        let mac_item = context_menu_spec(
            ContextTarget::MacItem,
            MenuCapabilities {
                selection_count: 1,
                has_clipboard: true,
                destination_writable: true,
                has_active_dir: true,
                can_cut: true,
                can_rename: true,
                can_delete: true,
                can_create_folder: true,
                has_entries: true,
            },
        );
        assert_eq!(
            mac_item.iter().map(|i| i.label).collect::<Vec<_>>(),
            vec![
                "Open in Finder",
                "Copy",
                "Cut",
                "Rename",
                "Delete",
                "Get Info"
            ]
        );

        let mac_empty = context_menu_spec(
            ContextTarget::MacEmpty,
            MenuCapabilities {
                selection_count: 0,
                has_clipboard: true,
                destination_writable: true,
                has_active_dir: true,
                can_cut: true,
                can_rename: true,
                can_delete: true,
                can_create_folder: true,
                has_entries: true,
            },
        );
        assert_eq!(
            mac_empty.iter().map(|i| i.label).collect::<Vec<_>>(),
            vec!["Paste", "New Folder", "Refresh"]
        );
        assert!(mac_empty.iter().all(|i| i.enabled));
    }

    #[test]
    fn shortcuts_map_correctly_and_ignore_focused_inputs() {
        assert_eq!(
            shortcut_action("c", true, false, false),
            Some(ShortcutAction::Copy)
        );
        assert_eq!(
            shortcut_action("x", true, false, false),
            Some(ShortcutAction::Cut)
        );
        assert_eq!(
            shortcut_action("v", true, false, false),
            Some(ShortcutAction::Paste)
        );
        assert_eq!(
            shortcut_action("a", true, false, false),
            Some(ShortcutAction::SelectAll)
        );
        assert_eq!(
            shortcut_action("backspace", false, false, false),
            Some(ShortcutAction::Delete)
        );
        assert_eq!(
            shortcut_action("delete", false, false, false),
            Some(ShortcutAction::Delete)
        );
        assert_eq!(
            shortcut_action("enter", false, false, false),
            Some(ShortcutAction::Open)
        );

        // Suppressed when search/rename input is focused or modal is open
        assert_eq!(shortcut_action("c", true, true, false), None);
        assert_eq!(shortcut_action("v", true, true, false), None);
        assert_eq!(shortcut_action("backspace", false, true, false), None);
        assert_eq!(shortcut_action("a", true, false, true), None);
    }

    #[test]
    fn read_local_dir_and_breadcrumbs_work() {
        let root = std::env::temp_dir().join(format!("db-clipboard-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let sub = root.join("Photos");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(root.join("pic.jpg"), b"1234").unwrap();
        std::fs::write(root.join(".hidden"), b"x").unwrap();

        let visible = read_local_dir(&root, false).unwrap();
        assert_eq!(visible.len(), 2);
        assert!(visible.iter().any(|e| e.name == "Photos" && e.is_dir()));
        assert!(visible.iter().any(|e| e.name == "pic.jpg"
            && e.size == 4
            && e.mime_hint.as_deref() == Some("image")));

        let all = read_local_dir(&root, true).unwrap();
        assert_eq!(all.len(), 3);

        let crumbs = local_breadcrumbs(&sub);
        assert_eq!(crumbs[0].label, "Macintosh HD");
        assert_eq!(crumbs.last().unwrap().label, "Photos");
        let _ = std::fs::remove_dir_all(&root);
    }
}
