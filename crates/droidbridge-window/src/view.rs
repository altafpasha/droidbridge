use gpui::*;
use rf_ui::input::Input;
use rf_ui::title_bar::{Labels, Surface, TitleBar};
use rf_ui::tokens::{self, BORDER, caption, icon, radius, space, typography as ty};
use rf_ui::{FluentBuilder as _, Icon, IconName as I, h_flex, tooltip, v_flex};
use serde_json::json;

use crate::app::{ContextMenuState, DroidBridgeApp, ModalState};
use crate::clipboard::{BrowserLocation, ClipboardOp, context_menu_spec, local_breadcrumbs};
use crate::launch::Page;
use crate::look::Palette;
use crate::model::{DeviceSummary, FileEntry, SortBy, breadcrumbs, bytes, format_timestamp_ms};

#[derive(Clone)]
struct InternalDrag {
    items: Vec<serde_json::Value>,
    label: String,
}

struct DragPreview {
    label: String,
    bg: Hsla,
    border: Hsla,
    text: Hsla,
}

impl Render for DragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        h_flex()
            .px(space::SM)
            .py(space::XS)
            .rounded(radius::MEDIUM)
            .bg(self.bg)
            .border(BORDER)
            .border_color(self.border)
            .gap(space::XS)
            .items_center()
            .child(Icon::new(I::Files).size(icon::SM).text_color(self.text))
            .child(
                ty::CAPTION
                    .apply(div())
                    .text_color(self.text)
                    .child(self.label.clone()),
            )
    }
}

fn btn(id: impl Into<ElementId>, label: impl Into<SharedString>, p: Palette) -> Stateful<Div> {
    let label = label.into();
    h_flex()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .focusable()
        .tab_stop(true)
        .flex_shrink_0()
        .items_center()
        .justify_center()
        .gap(space::XS)
        .rounded(radius::SMALL)
        .border(px(1.))
        .border_color(transparent_black())
        .cursor_pointer()
        .hover(|s| s.bg(p.hover))
        .active(|s| s.bg(p.pressed))
        .focus_visible(|s| s.border_color(p.accent))
        .tooltip(move |_, cx| tooltip::text(label.clone(), cx))
}

fn icon_btn(icon_name: I, label: &'static str, p: Palette) -> Stateful<Div> {
    btn(label, label, p)
        .size(rems(1.875))
        .child(Icon::new(icon_name).size(icon::MD).text_color(p.secondary))
}

fn file_icon(entry: &FileEntry) -> I {
    if entry.is_dir() {
        return I::Folder;
    }
    match entry.mime_hint.as_deref() {
        Some("image") => I::FileImage,
        Some("video") => I::FileVideoCamera,
        Some("audio") => I::FileMusic,
        _ => {
            let lower = entry.name.to_lowercase();
            if lower.ends_with(".zip")
                || lower.ends_with(".tar")
                || lower.ends_with(".gz")
                || lower.ends_with(".7z")
            {
                I::FileArchive
            } else if lower.ends_with(".txt")
                || lower.ends_with(".md")
                || lower.ends_with(".pdf")
                || lower.ends_with(".json")
            {
                I::FileText
            } else {
                I::File
            }
        }
    }
}

fn device_status_badge(dev: &DeviceSummary, p: Palette) -> (&'static str, Hsla, I) {
    match dev.state.as_str() {
        "ready" => ("Connected", p.success, I::CircleCheck),
        "locked_or_no_storage" => ("Locked / Select File Transfer", p.warning, I::Lock),
        "exclusive_access" => ("USB Busy (Another App)", p.warning, I::TriangleAlert),
        "connecting" => ("Connecting…", p.secondary, I::LoaderCircle),
        "disconnected" => ("Disconnected", p.tertiary, I::Plug),
        "error" => ("Error", p.danger, I::CircleAlert),
        _ => ("Available", p.secondary, I::Usb),
    }
}

impl DroidBridgeApp {
    fn title_bar(&self, window: &Window, cx: &Context<Self>) -> TitleBar {
        let p = self.look.palette;
        let scale = self.look.rem / 16.0;
        let focused = self.search.focus_handle(cx).is_focused(window);
        let content = if self.page == Page::Settings {
            h_flex()
                .w_full()
                .items_center()
                .gap(space::MD)
                .pr(space::MD)
                .child(
                    icon_btn(I::ArrowLeft, "Back to file browser", p)
                        .occlude()
                        .on_click(cx.listener(|v, _, window, cx| {
                            v.navigate_page(Page::Browser, window, cx)
                        })),
                )
                .child(ty::LABEL.apply(div()).child("DroidBridge Settings"))
        } else {
            let search_field = Input::new(&self.search, |_, _, _, _| {})
                .appearance(false)
                .prefix(Icon::new(I::Search).size(icon::MD).text_color(p.secondary))
                .clear_button("Clear filter")
                .rounded(radius::SMALL)
                .bg(p.card)
                .h(rems(1.875))
                .py(px(2.))
                .border(px(1.))
                .border_color(if focused { p.accent } else { p.border });

            h_flex()
                .w_full()
                .min_w_0()
                .items_center()
                .gap(space::MD)
                .pr(space::MD)
                .child(img(self.logo.clone()).size(rems(1.375)).flex_shrink_0())
                .child(ty::LABEL.apply(div()).child("DroidBridge"))
                .child(
                    h_flex().flex_1().min_w_0().justify_center().child(
                        div()
                            .id("search-box")
                            .occlude()
                            .w_full()
                            .max_w(rems(22.))
                            .child(search_field),
                    ),
                )
                .child(
                    icon_btn(I::RefreshCw, "Refresh USB devices", p)
                        .occlude()
                        .on_click(cx.listener(|v, _, _, cx| v.refresh_devices(cx))),
                )
                .child(icon_btn(I::Settings, "Settings", p).occlude().on_click(
                    cx.listener(|v, _, window, cx| v.navigate_page(Page::Settings, window, cx)),
                ))
        };

        TitleBar {
            height: caption::HEIGHT.max(px(46. * scale)),
            surface: Surface::Window {
                background: transparent_black(),
                text: p.text,
                hover: p.hover,
                pressed: p.pressed,
            },
            labels: Labels {
                minimize: "Minimize",
                maximize: "Maximize",
                restore: "Restore",
                close: "Close",
            },
            content: content.into_any_element(),
        }
    }

    fn sidebar(&self, cx: &Context<Self>) -> Div {
        let p = self.look.palette;
        let mut mac_list = v_flex().gap(space::XXS);
        for place in &self.mac_places {
            let selected = match &self.location {
                BrowserLocation::Mac { path } => path == &place.path,
                _ => false,
            };
            let target_path = place.path.clone();
            let drop_path = place.path.clone();
            let drop_label = place.label.clone();
            let icon_name = match place.id {
                "mac-downloads" => I::Download,
                "mac-desktop" => I::Monitor,
                "mac-documents" => I::FileText,
                "mac-home" => I::House,
                _ => I::HardDrive,
            };
            mac_list = mac_list.child(
                btn(place.id, place.label.clone(), p)
                    .w_full()
                    .relative()
                    .px(space::SM)
                    .h(rems(1.875))
                    .rounded(radius::MEDIUM)
                    .justify_start()
                    .when(selected, |d| {
                        d.bg(p.selection).border_color(p.border).child(
                            div()
                                .absolute()
                                .left_0()
                                .w(px(2.))
                                .h(rems(1.))
                                .rounded_full()
                                .bg(p.accent),
                        )
                    })
                    .drag_over::<InternalDrag>(move |s, _, _, _| {
                        s.bg(p.selection).border_color(p.accent)
                    })
                    .on_drop(cx.listener(move |v, drag: &InternalDrag, _, cx| {
                        let dst = json!({
                            "transport": "local",
                            "path": drop_path.to_string_lossy(),
                        });
                        v.paste_items_to(drag.items.clone(), dst, drop_label.clone(), false, cx);
                    }))
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .gap(space::XS)
                            .items_center()
                            .child(Icon::new(icon_name).size(icon::SM).text_color(if selected {
                                p.accent
                            } else {
                                p.secondary
                            }))
                            .child(
                                ty::BODY
                                    .apply(div())
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(place.label.clone()),
                            ),
                    )
                    .on_click(
                        cx.listener(move |v, _, _, cx| v.select_mac_dir(target_path.clone(), cx)),
                    ),
            );
        }

        let mut device_list = v_flex().gap(space::XXS);

        if self.devices.is_empty() {
            device_list =
                device_list.child(
                    v_flex()
                        .p(space::SM)
                        .gap(space::XS)
                        .rounded(radius::MEDIUM)
                        .bg(p.card)
                        .border(BORDER)
                        .border_color(p.border)
                        .child(
                            ty::CAPTION
                                .apply(div())
                                .text_color(p.secondary)
                                .child("No Android phones detected"),
                        )
                        .child(ty::CAPTION.apply(div()).text_color(p.tertiary).child(
                            "Connect via USB, unlock the phone, and pick File Transfer (MTP).",
                        )),
                );
        } else {
            for dev in &self.devices {
                let selected =
                    !self.location.is_mac() && self.selected_device_id.as_ref() == Some(&dev.id);
                let (status_text, status_color, status_icon) = device_status_badge(dev, p);
                let dev_id = dev.id.clone();
                device_list = device_list.child(
                    btn(("device", dev.location_id as usize), dev.name.clone(), p)
                        .w_full()
                        .relative()
                        .px(space::SM)
                        .py(space::XS)
                        .rounded(radius::MEDIUM)
                        .justify_start()
                        .when(selected, |d| {
                            d.bg(p.selection).border_color(p.border).child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .w(px(2.))
                                    .h(rems(1.))
                                    .rounded_full()
                                    .bg(p.accent),
                            )
                        })
                        .child(
                            v_flex()
                                .w_full()
                                .min_w_0()
                                .gap(px(2.))
                                .child(
                                    h_flex()
                                        .gap(space::XS)
                                        .items_center()
                                        .child(
                                            Icon::new(status_icon)
                                                .size(icon::SM)
                                                .text_color(status_color),
                                        )
                                        .child(
                                            ty::BODY
                                                .apply(div())
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .child(dev.name.clone()),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .justify_between()
                                        .items_center()
                                        .child(
                                            ty::CAPTION
                                                .apply(div())
                                                .truncate()
                                                .text_color(status_color)
                                                .child(status_text),
                                        )
                                        .when(dev.state == "ready", |d| {
                                            let disc_id = dev.id.clone();
                                            d.child(
                                                btn(
                                                    ("disc", dev.location_id as usize),
                                                    "Disconnect",
                                                    p,
                                                )
                                                .px(space::XS)
                                                .h(rems(1.25))
                                                .text_color(p.secondary)
                                                .child(ty::CAPTION.apply(div()).child("Eject"))
                                                .on_click(cx.listener(move |v, _, _, cx| {
                                                    cx.stop_propagation();
                                                    v.disconnect_device(disc_id.clone(), cx);
                                                })),
                                            )
                                        }),
                                ),
                        )
                        .on_click(
                            cx.listener(move |v, _, _, cx| v.select_device(dev_id.clone(), cx)),
                        ),
                );
            }
        }

        let mut storage_list = v_flex().gap(space::XXS);
        for st in &self.storages {
            let selected = !self.location.is_mac()
                && self.selected_storage_key.as_ref() == Some(&st.storage_key);
            let key = st.storage_key.clone();
            let drop_key = st.storage_key.clone();
            let drop_label = st.description.clone();
            let drop_dev = self.selected_device_id.clone();
            let used = st.total_capacity.saturating_sub(st.free_space);
            let frac = if st.total_capacity > 0 {
                (used as f32 / st.total_capacity as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            storage_list = storage_list.child(
                btn(
                    ("storage", st.storage_id as usize),
                    st.description.clone(),
                    p,
                )
                .w_full()
                .relative()
                .px(space::SM)
                .py(space::XS)
                .rounded(radius::MEDIUM)
                .justify_start()
                .when(selected, |d| {
                    d.bg(p.selection).child(
                        div()
                            .absolute()
                            .left_0()
                            .w(px(2.))
                            .h(rems(1.))
                            .rounded_full()
                            .bg(p.accent),
                    )
                })
                .drag_over::<InternalDrag>(move |s, _, _, _| {
                    s.bg(p.selection).border_color(p.accent)
                })
                .on_drop(cx.listener(move |v, drag: &InternalDrag, _, cx| {
                    if let Some(dev_id) = &drop_dev {
                        let dst = json!({
                            "transport": "android",
                            "device_id": dev_id,
                            "path": drop_key,
                        });
                        v.paste_items_to(drag.items.clone(), dst, drop_label.clone(), false, cx);
                    }
                }))
                .child(
                    v_flex()
                        .w_full()
                        .min_w_0()
                        .gap(px(4.))
                        .child(
                            h_flex()
                                .gap(space::XS)
                                .items_center()
                                .child(
                                    Icon::new(I::HardDrive)
                                        .size(icon::SM)
                                        .text_color(if selected { p.accent } else { p.secondary }),
                                )
                                .child(
                                    ty::BODY
                                        .apply(div())
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .child(st.description.clone()),
                                ),
                        )
                        .when(st.total_capacity > 0, |d| {
                            d.child(
                                div().w_full().h(px(4.)).rounded_full().bg(p.divider).child(
                                    div()
                                        .h_full()
                                        .w(relative(frac))
                                        .rounded_full()
                                        .bg(if frac > 0.9 { p.danger } else { p.accent }),
                                ),
                            )
                            .child(
                                ty::CAPTION
                                    .apply(div())
                                    .text_color(p.tertiary)
                                    .child(format!(
                                        "{} free of {}",
                                        bytes(st.free_space),
                                        bytes(st.total_capacity)
                                    )),
                            )
                        }),
                )
                .on_click(cx.listener(move |v, _, _, cx| v.select_storage(key.clone(), cx))),
            );
        }

        v_flex()
            .w(rems(15.))
            .h_full()
            .flex_shrink_0()
            .bg(p.sidebar)
            .p(space::SM)
            .gap(space::MD)
            .child(
                v_flex()
                    .gap(space::XS)
                    .child(
                        ty::CAPTION
                            .apply(div())
                            .px(space::XS)
                            .text_color(p.secondary)
                            .child("MAC PLACES"),
                    )
                    .child(mac_list),
            )
            .child(div().h(BORDER).bg(p.divider))
            .child(
                v_flex()
                    .gap(space::XS)
                    .child(
                        h_flex()
                            .justify_between()
                            .items_center()
                            .px(space::XS)
                            .child(
                                ty::CAPTION
                                    .apply(div())
                                    .text_color(p.secondary)
                                    .child("ANDROID DEVICES"),
                            )
                            .child(
                                btn("scan-usb", "Scan USB", p)
                                    .px(space::XS)
                                    .h(rems(1.5))
                                    .text_color(p.accent)
                                    .child(ty::CAPTION.apply(div()).child("Scan"))
                                    .on_click(cx.listener(|v, _, _, cx| v.refresh_devices(cx))),
                            ),
                    )
                    .child(device_list),
            )
            .when(!self.storages.is_empty(), |d| {
                d.child(div().h(BORDER).bg(p.divider)).child(
                    v_flex()
                        .gap(space::XS)
                        .child(
                            ty::CAPTION
                                .apply(div())
                                .px(space::XS)
                                .text_color(p.secondary)
                                .child("STORAGE VOLUMES"),
                        )
                        .child(storage_list),
                )
            })
            .child(div().flex_1())
            .when(!self.transfers.is_empty(), |d| {
                let active = self.transfers.iter().filter(|t| t.is_active()).count();
                d.child(
                    btn("toggle-queue", "Toggle transfer queue", p)
                        .w_full()
                        .h(rems(2.))
                        .px(space::SM)
                        .justify_between()
                        .bg(p.card)
                        .border_color(p.border)
                        .child(ty::CAPTION.apply(div()).child(if active > 0 {
                            format!("{active} active transfer(s)")
                        } else {
                            format!("{} transfer(s)", self.transfers.len())
                        }))
                        .child(
                            Icon::new(I::PanelBottom)
                                .size(icon::SM)
                                .text_color(p.secondary),
                        )
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.show_transfers = !v.show_transfers;
                            cx.notify();
                        })),
                )
            })
    }

    fn browser_toolbar(&self, cx: &Context<Self>) -> Div {
        let p = self.look.palette;
        let is_mac = self.location.is_mac();
        let crumbs = match &self.location {
            BrowserLocation::Mac { path } => local_breadcrumbs(path),
            BrowserLocation::Android { .. } => self
                .storages
                .iter()
                .find(|s| Some(&s.storage_key) == self.selected_storage_key.as_ref())
                .map(|s| breadcrumbs(s, &self.current_path))
                .unwrap_or_default(),
        };
        let can_up = match &self.location {
            BrowserLocation::Mac { path } => path.parent().is_some(),
            BrowserLocation::Android { .. } => self.current_path.contains('/'),
        };
        let has_dir = is_mac || (!self.current_path.is_empty() && !self.storages.is_empty());
        let has_sel = !self.selected_paths.is_empty();
        let can_paste = has_dir
            && !self.clipboard.is_empty()
            && self
                .current_destination_endpoint()
                .map(|(_, _, w)| w)
                .unwrap_or(false);

        let mut crumb_row = h_flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(2.))
            .overflow_hidden();
        for (idx, c) in crumbs.iter().enumerate() {
            if idx > 0 {
                crumb_row = crumb_row.child(
                    Icon::new(I::ChevronRight)
                        .size(icon::XS)
                        .text_color(p.tertiary),
                );
            }
            let target = c.path.clone();
            let is_last = idx + 1 == crumbs.len();
            crumb_row = crumb_row.child(
                btn(("crumb", idx), c.label.clone(), p)
                    .h(rems(1.75))
                    .px(space::XS)
                    .text_color(if is_last { p.text } else { p.secondary })
                    .child(ty::BODY.apply(div()).truncate().child(c.label.clone()))
                    .on_click(cx.listener(move |v, _, _, cx| v.navigate_to(target.clone(), cx))),
            );
        }

        h_flex()
            .w_full()
            .h(rems(2.75))
            .px(space::MD)
            .gap(space::XS)
            .items_center()
            .border_b(BORDER)
            .border_color(p.divider)
            .child(
                btn("up", "Up one folder", p)
                    .size(rems(1.875))
                    .when(!can_up, |d| d.opacity(0.4))
                    .child(Icon::new(I::ArrowUp).size(icon::MD).text_color(p.secondary))
                    .on_click(cx.listener(|v, _, _, cx| v.navigate_up(cx))),
            )
            .child(crumb_row)
            .when(!self.clipboard.is_empty(), |d| {
                let count = self.clipboard.items.len();
                let verb = if self.clipboard.op == Some(ClipboardOp::Cut) {
                    "cut"
                } else {
                    "copied"
                };
                d.child(
                    h_flex()
                        .gap(px(2.))
                        .items_center()
                        .rounded(radius::SMALL)
                        .bg(p.card)
                        .border(BORDER)
                        .border_color(p.border)
                        .pl(space::XS)
                        .child(
                            btn("toolbar-paste", "Paste here (⌘V)", p)
                                .h(rems(1.625))
                                .px(space::XS)
                                .when(!can_paste, |b| b.opacity(0.4))
                                .child(
                                    Icon::new(I::ClipboardPaste)
                                        .size(icon::SM)
                                        .text_color(p.accent),
                                )
                                .child(
                                    ty::CAPTION
                                        .apply(div())
                                        .child(format!("Paste {count} {verb}")),
                                )
                                .on_click(cx.listener(|v, _, _, cx| v.paste_clipboard(cx))),
                        )
                        .child(
                            btn("toolbar-clear-cb", "Clear clipboard", p)
                                .size(rems(1.5))
                                .child(Icon::new(I::X).size(icon::XS).text_color(p.tertiary))
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.clipboard.clear();
                                    cx.notify();
                                })),
                        ),
                )
            })
            .when(has_dir, |d| {
                d.child(
                    btn("new-folder", "New folder", p)
                        .h(rems(1.875))
                        .px(space::SM)
                        .child(
                            Icon::new(I::FolderPlus)
                                .size(icon::SM)
                                .text_color(p.secondary),
                        )
                        .child(ty::CAPTION.apply(div()).child("New Folder"))
                        .on_click(
                            cx.listener(|v, _, window, cx| v.open_new_folder_modal(window, cx)),
                        ),
                )
                .when(!is_mac, |b| {
                    b.child(
                        btn("upload", "Upload files or folders from Mac", p)
                            .h(rems(1.875))
                            .px(space::SM)
                            .bg(p.accent)
                            .text_color(p.accent_text)
                            .hover(|s| s.bg(p.accent.opacity(0.9)))
                            .child(Icon::new(I::Upload).size(icon::SM))
                            .child(ty::CAPTION.apply(div()).child("Upload"))
                            .on_click(cx.listener(|v, _, window, cx| v.prompt_upload(window, cx))),
                    )
                    .when(has_sel, |d2| {
                        d2.child(
                            btn("download-sel", "Download selected items", p)
                                .h(rems(1.875))
                                .px(space::SM)
                                .bg(p.card)
                                .border_color(p.border)
                                .child(Icon::new(I::Download).size(icon::SM).text_color(p.accent))
                                .child(ty::CAPTION.apply(div()).child("Download"))
                                .on_click(cx.listener(|v, _, _, cx| v.download_selected(cx))),
                        )
                    })
                })
                .child(
                    btn("sort-cycle", format!("Sort: {}", self.sort_by.label()), p)
                        .h(rems(1.875))
                        .px(space::SM)
                        .text_color(p.secondary)
                        .child(Icon::new(I::ArrowDownWideNarrow).size(icon::SM))
                        .child(ty::CAPTION.apply(div()).child(self.sort_by.label()))
                        .on_click(cx.listener(|v, _, _, cx| {
                            let next = match v.sort_by {
                                SortBy::Name => SortBy::Size,
                                SortBy::Size => SortBy::Modified,
                                SortBy::Modified => SortBy::Name,
                            };
                            v.set_sort(next, cx);
                        })),
                )
            })
    }

    fn status_banners(&self, cx: &Context<Self>) -> Div {
        let p = self.look.palette;
        let mut stack = v_flex();

        if let Some(dev) = self
            .selected_device_id
            .as_ref()
            .and_then(|id| self.devices.iter().find(|d| &d.id == id))
            && matches!(
                dev.state.as_str(),
                "locked_or_no_storage" | "exclusive_access" | "disconnected" | "error"
            )
            && let Some(msg) = &dev.status_message
        {
            let dev_id = dev.id.clone();
            stack = stack.child(
                h_flex()
                    .px(space::MD)
                    .py(space::XS)
                    .gap(space::SM)
                    .items_center()
                    .bg(p.warning.opacity(0.14))
                    .border_b(BORDER)
                    .border_color(p.warning.opacity(0.35))
                    .child(
                        Icon::new(I::TriangleAlert)
                            .size(icon::MD)
                            .text_color(p.warning),
                    )
                    .child(ty::CAPTION.apply(div()).flex_1().child(msg.clone()))
                    .child(
                        btn("retry-connect", "Retry connection", p)
                            .h(rems(1.625))
                            .px(space::SM)
                            .bg(p.card)
                            .border_color(p.border)
                            .child(ty::CAPTION.apply(div()).child("Retry"))
                            .on_click(
                                cx.listener(move |v, _, _, cx| v.select_device(dev_id.clone(), cx)),
                            ),
                    ),
            );
        }

        if let Some(err) = &self.error {
            stack = stack.child(
                h_flex()
                    .px(space::MD)
                    .py(space::XS)
                    .gap(space::SM)
                    .items_center()
                    .bg(p.danger.opacity(0.14))
                    .border_b(BORDER)
                    .border_color(p.danger.opacity(0.35))
                    .child(
                        Icon::new(I::CircleAlert)
                            .size(icon::MD)
                            .text_color(p.danger),
                    )
                    .child(
                        ty::CAPTION
                            .apply(div())
                            .flex_1()
                            .text_color(p.danger)
                            .child(err.clone()),
                    )
                    .child(icon_btn(I::X, "Dismiss error", p).on_click(cx.listener(
                        |v, _, _, cx| {
                            v.error = None;
                            cx.notify();
                        },
                    ))),
            );
        }

        if let Some(note) = &self.notice {
            stack = stack.child(
                h_flex()
                    .px(space::MD)
                    .py(space::XS)
                    .gap(space::SM)
                    .items_center()
                    .bg(p.card)
                    .border_b(BORDER)
                    .border_color(p.divider)
                    .child(Icon::new(I::Info).size(icon::MD).text_color(p.accent))
                    .child(
                        ty::CAPTION
                            .apply(div())
                            .flex_1()
                            .text_color(p.secondary)
                            .child(note.clone()),
                    )
                    .child(icon_btn(I::X, "Dismiss notice", p).on_click(cx.listener(
                        |v, _, _, cx| {
                            v.notice = None;
                            cx.notify();
                        },
                    ))),
            );
        }

        stack
    }

    fn empty_browser(&self, cx: &Context<Self>) -> Stateful<Div> {
        let p = self.look.palette;
        let is_mac = self.location.is_mac();
        let (icon_name, title, subtitle, action_label) = if self.loading || self.browsing {
            (
                I::LoaderCircle,
                "Loading folder…",
                if is_mac {
                    "Reading local Mac folder contents."
                } else {
                    "Reading device storage over USB MTP."
                },
                None,
            )
        } else if let Some(msg) = &self.offline {
            (
                I::CircleAlert,
                "Background service unavailable",
                msg.as_str(),
                Some("Reconnect"),
            )
        } else if !is_mac && self.devices.is_empty() {
            (
                I::Usb,
                "Connect an Android phone via USB",
                "Unlock your phone and select File Transfer (MTP) when prompted.",
                Some("Scan USB Devices"),
            )
        } else if !is_mac && self.storages.is_empty() {
            (
                I::Lock,
                "Waiting for phone storage",
                "Unlock your Android phone and switch USB mode to File Transfer (MTP), then click Retry.",
                Some("Retry Connect"),
            )
        } else if !self.raw_entries.is_empty() && self.visible_entries.is_empty() {
            (
                I::SearchX,
                "No matching items",
                "Try a different filter or clear the search field.",
                Some("Clear Filter"),
            )
        } else if is_mac {
            (
                I::Inbox,
                "This Mac folder is empty",
                if self.clipboard.is_empty() {
                    "Right-click to create a New Folder or Copy files from Android first."
                } else {
                    "Right-click empty space and choose Paste (or press ⌘V) to transfer here."
                },
                if !self.clipboard.is_empty() {
                    Some("Paste Here")
                } else {
                    None
                },
            )
        } else {
            (
                I::Inbox,
                "This folder is empty",
                "Right-click to Paste, drop files here, or click Upload to transfer to your phone.",
                Some("Upload Files"),
            )
        };

        v_flex()
            .id("empty-browser")
            .flex_1()
            .items_center()
            .justify_center()
            .gap(space::SM)
            .p(space::LG)
            .text_center()
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|v, ev: &MouseDownEvent, _, cx| {
                    v.context_menu = Some(ContextMenuState::Empty { pos: ev.position });
                    cx.notify();
                }),
            )
            .child(Icon::new(icon_name).size(px(36.)).text_color(p.secondary))
            .child(ty::LABEL.apply(div()).child(title))
            .child(
                ty::BODY
                    .apply(div())
                    .max_w(rems(26.))
                    .text_color(p.secondary)
                    .child(subtitle.to_string()),
            )
            .when_some(action_label, |d, label| {
                d.child(
                    btn("empty-cta", label, p)
                        .h(rems(2.))
                        .px(space::LG)
                        .mt(space::XS)
                        .bg(p.accent)
                        .text_color(p.accent_text)
                        .child(label)
                        .on_click(cx.listener(move |v, _, window, cx| match label {
                            "Reconnect" => v.connect_service(cx),
                            "Scan USB Devices" => v.refresh_devices(cx),
                            "Retry Connect" => {
                                if let Some(id) = v.selected_device_id.clone() {
                                    v.select_device(id, cx);
                                }
                            }
                            "Clear Filter" => {
                                v.search.update(cx, |s, cx| s.set_value("", window, cx));
                                v.rebuild_entries(cx);
                            }
                            "Paste Here" => v.paste_clipboard(cx),
                            "Upload Files" => v.prompt_upload(window, cx),
                            _ => {}
                        })),
                )
            })
    }

    fn file_table(&self, cx: &Context<Self>) -> Div {
        let p = self.look.palette;
        let is_mac = self.location.is_mac();
        let header = ty::CAPTION
            .apply(h_flex())
            .h(rems(2.))
            .px(space::MD)
            .gap(space::SM)
            .text_color(p.secondary)
            .border_b(BORDER)
            .border_color(p.divider)
            .child(div().flex_1().min_w_0().child("Name"))
            .child(div().w(rems(6.5)).text_right().child("Size"))
            .child(div().w(rems(9.5)).text_right().child("Modified"))
            .child(div().w(rems(7.5)));

        let mut rows = v_flex()
            .id("file-rows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(space::XS)
            .gap(px(2.))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|v, ev: &MouseDownEvent, _, cx| {
                    v.context_menu = Some(ContextMenuState::Empty { pos: ev.position });
                    cx.notify();
                }),
            );

        for (ix, entry) in self.visible_entries.iter().enumerate() {
            let selected = self.selected_paths.contains(&entry.path);
            let is_cut = self.clipboard.is_cut_entry(entry, &self.location);
            let e_click = entry.clone();
            let e_ctx = entry.clone();
            let e_dl = entry.clone();
            let e_ren_btn = entry.clone();
            let e_del = entry.clone();
            let e_drop = entry.clone();
            let size_label = if entry.is_dir() {
                "—".to_string()
            } else {
                bytes(entry.size)
            };
            let date_label = format_timestamp_ms(entry.modified_unix_ms);

            // Build drag payload (multi-selection if dragging a selected item, otherwise this row)
            let drag_items = if selected {
                self.clipboard_items_from_selection()
                    .into_iter()
                    .map(|i| i.source.to_wire_endpoint())
                    .collect()
            } else {
                vec![match &self.location {
                    BrowserLocation::Mac { .. } => json!({
                        "transport": "local",
                        "path": entry.path,
                    }),
                    BrowserLocation::Android { device_id } => json!({
                        "transport": "android",
                        "device_id": device_id,
                        "path": entry.path,
                    }),
                }]
            };
            let drag_label = if drag_items.len() > 1 {
                format!("{} items", drag_items.len())
            } else {
                entry.name.clone()
            };

            let row_dev = self.selected_device_id.clone();

            rows = rows.child(
                h_flex()
                    .id(("entry", ix))
                    .w_full()
                    .h(rems(2.25))
                    .px(space::SM)
                    .gap(space::SM)
                    .items_center()
                    .rounded(radius::SMALL)
                    .border(px(1.))
                    .border_color(transparent_black())
                    .cursor_pointer()
                    .when(is_cut, |d| d.opacity(0.55))
                    .when(selected, |d| d.bg(p.selection))
                    .hover(|s| {
                        s.bg(if selected {
                            p.selection.blend(p.hover)
                        } else {
                            p.hover
                        })
                    })
                    .on_drag(
                        InternalDrag {
                            items: drag_items,
                            label: drag_label,
                        },
                        move |drag, _offset, _window, cx| {
                            cx.new(|_| DragPreview {
                                label: drag.label.clone(),
                                bg: p.card,
                                border: p.accent,
                                text: p.text,
                            })
                        },
                    )
                    .when(entry.is_dir(), |d| {
                        let drop_entry = e_drop.clone();
                        let drop_dev = row_dev.clone();
                        d.drag_over::<InternalDrag>(move |s, _, _, _| {
                            s.bg(p.selection).border_color(p.accent)
                        })
                        .on_drop(cx.listener(
                            move |v, drag: &InternalDrag, _, cx| {
                                let dst = if is_mac {
                                    json!({
                                        "transport": "local",
                                        "path": drop_entry.path,
                                    })
                                } else if let Some(dev_id) = &drop_dev {
                                    json!({
                                        "transport": "android",
                                        "device_id": dev_id,
                                        "path": drop_entry.path,
                                    })
                                } else {
                                    return;
                                };
                                v.paste_items_to(
                                    drag.items.clone(),
                                    dst,
                                    drop_entry.name.clone(),
                                    false,
                                    cx,
                                );
                            },
                        ))
                    })
                    .on_click(cx.listener(move |v, ev: &ClickEvent, window, cx| {
                        v.focus.focus(window, cx);
                        v.select_row(ix, &e_click, ev, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |v, ev: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            v.focus.focus(window, cx);
                            if !v.selected_paths.contains(&e_ctx.path) {
                                v.selected_paths.clear();
                                v.selected_paths.insert(e_ctx.path.clone());
                                v.last_selected_anchor = Some(ix);
                            }
                            v.context_menu = Some(ContextMenuState::Item {
                                entry: e_ctx.clone(),
                                pos: ev.position,
                            });
                            cx.notify();
                        }),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(space::SM)
                            .items_center()
                            .child(Icon::new(file_icon(entry)).size(icon::MD).text_color(
                                if entry.is_dir() {
                                    p.accent
                                } else {
                                    p.secondary
                                },
                            ))
                            .child(
                                ty::BODY
                                    .apply(div())
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .child(entry.name.clone()),
                            ),
                    )
                    .child(
                        ty::CAPTION
                            .apply(div())
                            .w(rems(6.5))
                            .text_right()
                            .text_color(p.secondary)
                            .child(size_label),
                    )
                    .child(
                        ty::CAPTION
                            .apply(div())
                            .w(rems(9.5))
                            .text_right()
                            .text_color(p.secondary)
                            .child(date_label),
                    )
                    .child(
                        h_flex()
                            .w(rems(7.5))
                            .justify_end()
                            .gap(px(2.))
                            .when(!is_mac, |d| {
                                d.child(icon_btn(I::Download, "Download to Mac", p).on_click(
                                    cx.listener(move |v, _, _, cx| {
                                        cx.stop_propagation();
                                        v.download_entry(&e_dl, cx);
                                    }),
                                ))
                            })
                            .child(icon_btn(I::Pencil, "Rename", p).on_click(cx.listener(
                                move |v, _, window, cx| {
                                    cx.stop_propagation();
                                    v.open_rename_modal(&e_ren_btn, window, cx);
                                },
                            )))
                            .child(icon_btn(I::Trash, "Delete", p).on_click(cx.listener(
                                move |v, _, _, cx| {
                                    cx.stop_propagation();
                                    v.open_delete_modal(&e_del, cx);
                                },
                            ))),
                    ),
            );
        }

        v_flex().flex_1().min_h_0().child(header).child(rows)
    }

    fn transfer_panel(&self, cx: &Context<Self>) -> Option<Div> {
        if !self.show_transfers || self.transfers.is_empty() {
            return None;
        }
        let p = self.look.palette;
        let mut rows = v_flex()
            .id("tx-rows")
            .max_h(rems(13.))
            .overflow_y_scroll()
            .px(space::MD)
            .pb(space::XS)
            .gap(space::XS);

        for tx in &self.transfers {
            let tx_id = tx.id.clone();
            let retry_id = tx.id.clone();
            let dir_icon = if tx.direction == "upload" {
                I::Upload
            } else if tx.direction == "device_to_device" {
                I::ArrowLeftRight
            } else {
                I::Download
            };
            let status_detail = match tx.state.as_str() {
                "completed" => {
                    let size_txt = tx
                        .total_bytes
                        .map(bytes)
                        .unwrap_or_else(|| bytes(tx.bytes_transferred));
                    if let Some(warn) = &tx.warning {
                        format!("Completed ({size_txt}) · Warning: {warn}")
                    } else if tx.cut && tx.source_deleted {
                        format!("Moved · {size_txt}")
                    } else {
                        format!("Completed · {size_txt}")
                    }
                }
                "cancelled" => "Cancelled".to_string(),
                "failed" => format!("Failed · {}", tx.error.as_deref().unwrap_or("Error")),
                "queued" => {
                    let total = tx
                        .total_bytes
                        .map(bytes)
                        .unwrap_or_else(|| "Pending".into());
                    format!("Queued · {total}")
                }
                _ => {
                    let total = tx.total_bytes.map(bytes).unwrap_or_else(|| "?".into());
                    let pct = (tx.fraction() * 100.0).round() as u32;
                    let speed = if tx.speed_bps > 0 {
                        format!(" · {}/s", bytes(tx.speed_bps))
                    } else {
                        String::new()
                    };
                    let eta = tx
                        .eta_seconds
                        .map(|s| format!(" · {s}s left"))
                        .unwrap_or_default();
                    format!(
                        "{} / {total} ({pct}%){speed}{eta}",
                        bytes(tx.bytes_transferred)
                    )
                }
            };
            let src_label = if tx.source_label.is_empty() {
                if tx.direction == "upload" {
                    tx.local_path.clone()
                } else {
                    tx.remote_path.clone()
                }
            } else {
                tx.source_label.clone()
            };
            let dst_label = if tx.destination_label.is_empty() {
                if tx.direction == "upload" {
                    tx.remote_path.clone()
                } else {
                    tx.local_path.clone()
                }
            } else {
                tx.destination_label.clone()
            };
            let status_color = if tx.state == "failed" {
                p.danger
            } else if tx.warning.is_some() {
                p.warning
            } else if tx.state == "completed" {
                p.success
            } else {
                p.secondary
            };

            rows = rows.child(
                v_flex()
                    .p(space::XS)
                    .gap(px(4.))
                    .rounded(radius::SMALL)
                    .bg(p.card)
                    .border(BORDER)
                    .border_color(p.border)
                    .child(
                        h_flex()
                            .items_center()
                            .gap(space::SM)
                            .child(Icon::new(dir_icon).size(icon::SM).text_color(p.accent))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(1.))
                                    .child(
                                        h_flex()
                                            .gap(space::XS)
                                            .items_center()
                                            .child(
                                                ty::BODY
                                                    .apply(div())
                                                    .truncate()
                                                    .child(tx.filename.clone()),
                                            )
                                            .child(
                                                ty::CAPTION
                                                    .apply(div())
                                                    .px(px(5.))
                                                    .rounded(radius::SMALL)
                                                    .bg(p.window)
                                                    .text_color(p.tertiary)
                                                    .child(tx.direction_label()),
                                            ),
                                    )
                                    .child(
                                        ty::CAPTION
                                            .apply(div())
                                            .truncate()
                                            .text_color(p.tertiary)
                                            .child(format!("{src_label}  →  {dst_label}")),
                                    ),
                            )
                            .child(
                                ty::CAPTION
                                    .apply(div())
                                    .max_w(rems(18.))
                                    .truncate()
                                    .text_color(status_color)
                                    .child(status_detail),
                            )
                            .when(tx.is_active(), |d| {
                                d.child(icon_btn(I::X, "Cancel transfer", p).on_click(cx.listener(
                                    move |v, _, _, cx| v.cancel_transfer(tx_id.clone(), cx),
                                )))
                            })
                            .when(tx.is_retryable(), |d| {
                                d.child(icon_btn(I::RotateCcw, "Retry transfer", p).on_click(
                                    cx.listener(move |v, _, _, cx| {
                                        v.retry_transfer(retry_id.clone(), cx)
                                    }),
                                ))
                            }),
                    )
                    .when(tx.is_active(), |d| {
                        d.child(
                            div().w_full().h(px(3.)).rounded_full().bg(p.divider).child(
                                div()
                                    .h_full()
                                    .w(relative(tx.fraction()))
                                    .rounded_full()
                                    .bg(p.accent),
                            ),
                        )
                    }),
            );
        }

        Some(
            v_flex()
                .flex_shrink_0()
                .bg(p.window)
                .border_t(BORDER)
                .border_color(p.divider)
                .child(
                    h_flex()
                        .px(space::MD)
                        .py(space::XS)
                        .items_center()
                        .justify_between()
                        .child(
                            ty::CAPTION
                                .apply(div())
                                .text_color(p.secondary)
                                .child("TRANSFER QUEUE"),
                        )
                        .child(
                            btn("clear-tx", "Clear finished transfers", p)
                                .px(space::XS)
                                .h(rems(1.5))
                                .text_color(p.secondary)
                                .child(ty::CAPTION.apply(div()).child("Clear finished"))
                                .on_click(
                                    cx.listener(|v, _, _, cx| v.clear_finished_transfers(cx)),
                                ),
                        ),
                )
                .child(rows),
        )
    }

    fn settings_page(&self, cx: &Context<Self>) -> Div {
        let p = self.look.palette;
        let policy = self.options.conflict_policy.as_str();
        let show_hidden = self.options.show_hidden_files;
        let preserve_ts = self.options.preserve_timestamps;

        v_flex()
            .flex_1()
            .min_h_0()
            .bg(p.content)
            .p(space::LG)
            .gap(space::MD)
            .child(
                v_flex()
                    .max_w(rems(42.))
                    .gap(space::MD)
                    .child(
                        v_flex()
                            .p(space::MD)
                            .gap(space::XS)
                            .rounded(radius::MEDIUM)
                            .bg(p.card)
                            .border(BORDER)
                            .border_color(p.border)
                            .child(ty::LABEL.apply(div()).child("Default download folder"))
                            .child(
                                ty::CAPTION
                                    .apply(div())
                                    .text_color(p.secondary)
                                    .child(self.default_download_dir.clone()),
                            )
                            .child(
                                h_flex().pt(space::XS).child(
                                    btn("pick-dl-dir", "Choose folder", p)
                                        .h(rems(1.875))
                                        .px(space::SM)
                                        .bg(p.accent)
                                        .text_color(p.accent_text)
                                        .child("Choose Folder…")
                                        .on_click(cx.listener(|v, _, window, cx| {
                                            v.choose_download_folder(window, cx)
                                        })),
                                ),
                            ),
                    )
                    .child(
                        v_flex()
                            .p(space::MD)
                            .gap(space::XS)
                            .rounded(radius::MEDIUM)
                            .bg(p.card)
                            .border(BORDER)
                            .border_color(p.border)
                            .child(ty::LABEL.apply(div()).child("File conflict policy"))
                            .child(
                                h_flex().gap(space::XS).pt(space::XS).children(
                                    ["rename", "fail", "skip", "overwrite"]
                                        .into_iter()
                                        .enumerate()
                                        .map(|(ix, opt)| {
                                            let active = policy == opt;
                                            btn(("policy", ix), opt, p)
                                                .h(rems(1.875))
                                                .px(space::SM)
                                                .when(active, |d| {
                                                    d.bg(p.selection).border_color(p.accent)
                                                })
                                                .child(ty::CAPTION.apply(div()).child(opt))
                                                .on_click(cx.listener(move |v, _, _, cx| {
                                                    v.update_option(
                                                        json!({ "conflict_policy": opt }),
                                                        cx,
                                                    );
                                                }))
                                        }),
                                ),
                            ),
                    )
                    .child(
                        h_flex()
                            .p(space::MD)
                            .justify_between()
                            .items_center()
                            .rounded(radius::MEDIUM)
                            .bg(p.card)
                            .border(BORDER)
                            .border_color(p.border)
                            .child(
                                v_flex()
                                    .child(
                                        ty::LABEL
                                            .apply(div())
                                            .child("Show hidden files (dotfiles)"),
                                    )
                                    .child(ty::CAPTION.apply(div()).text_color(p.secondary).child(
                                        "Include files starting with '.' in Android directories.",
                                    )),
                            )
                            .child(
                                btn("toggle-hidden", "Toggle hidden files", p)
                                    .h(rems(1.875))
                                    .px(space::SM)
                                    .when(show_hidden, |d| d.bg(p.selection).border_color(p.accent))
                                    .child(if show_hidden { "On" } else { "Off" })
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        v.update_option(
                                            json!({ "show_hidden_files": !show_hidden }),
                                            cx,
                                        );
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .p(space::MD)
                            .justify_between()
                            .items_center()
                            .rounded(radius::MEDIUM)
                            .bg(p.card)
                            .border(BORDER)
                            .border_color(p.border)
                            .child(
                                v_flex()
                                    .child(ty::LABEL.apply(div()).child("Preserve file timestamps"))
                                    .child(
                                        ty::CAPTION
                                            .apply(div())
                                            .text_color(p.secondary)
                                            .child("Send local modification times during uploads."),
                                    ),
                            )
                            .child(
                                btn("toggle-ts", "Toggle preserve timestamps", p)
                                    .h(rems(1.875))
                                    .px(space::SM)
                                    .when(preserve_ts, |d| d.bg(p.selection).border_color(p.accent))
                                    .child(if preserve_ts { "On" } else { "Off" })
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        v.update_option(
                                            json!({ "preserve_timestamps": !preserve_ts }),
                                            cx,
                                        );
                                    })),
                            ),
                    ),
            )
    }

    fn context_menu_overlay(&self, window: &Window, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let menu_state = self.context_menu.as_ref()?;
        let p = self.look.palette;
        let (target, pos, item_entry) = match menu_state {
            ContextMenuState::Item { entry, pos } => {
                (self.current_item_target(), *pos, Some(entry.clone()))
            }
            ContextMenuState::Empty { pos } => (self.current_empty_target(), *pos, None),
        };
        let specs = context_menu_spec(target, self.menu_capabilities(target));
        let vp = window.viewport_size();
        let menu_w = px(210.);
        let est_h = px((specs.len() as f32) * 32.0 + 16.0);
        let x = pos.x.min((vp.width - menu_w - px(8.)).max(px(8.)));
        let y = pos.y.min((vp.height - est_h - px(8.)).max(px(8.)));

        let mut menu = tokens::raised(v_flex())
            .id("ctx-menu")
            .absolute()
            .left(x)
            .top(y)
            .occlude()
            .w(menu_w)
            .p(space::XS)
            .gap(px(2.))
            .bg(p.card)
            .border_color(p.border)
            .on_mouse_down_out(cx.listener(|v, _, _, cx| {
                v.context_menu = None;
                cx.notify();
            }));

        for (ix, spec) in specs.into_iter().enumerate() {
            let cmd = spec.command;
            let row_entry = item_entry.clone();
            let row_color = if !spec.enabled {
                p.tertiary
            } else if spec.danger {
                p.danger
            } else {
                p.text
            };
            let mut row = h_flex()
                .id(("ctx-item", ix))
                .w_full()
                .h(rems(1.875))
                .px(space::SM)
                .rounded(radius::SMALL)
                .items_center()
                .justify_between()
                .text_color(row_color)
                .child(ty::BODY.apply(div()).child(spec.label))
                .when_some(spec.shortcut, |d, sc| {
                    d.child(ty::CAPTION.apply(div()).text_color(p.tertiary).child(sc))
                });
            if spec.enabled {
                row = row
                    .cursor_pointer()
                    .hover(|s| s.bg(p.hover))
                    .active(|s| s.bg(p.pressed))
                    .on_click(cx.listener(move |v, _, window, cx| {
                        v.run_context_command(cmd, row_entry.clone(), window, cx);
                    }));
            } else {
                row = row.opacity(0.45);
            }
            menu = menu.child(row);
        }
        Some(menu)
    }

    fn modal_overlay(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let modal = self.modal.as_ref()?;
        let p = self.look.palette;

        let card = match modal {
            ModalState::GetInfo {
                entry,
                location_label,
                is_mac,
            } => {
                let kind_label = if entry.is_dir() { "Folder" } else { "File" };
                let size_label = if entry.is_dir() {
                    "Directory".to_string()
                } else {
                    format!("{} ({} bytes)", bytes(entry.size), entry.size)
                };
                let modified = format_timestamp_ms(entry.modified_unix_ms);
                let origin = if *is_mac {
                    "Mac Local Filesystem"
                } else {
                    "Android USB (MTP)"
                };
                tokens::raised(v_flex())
                    .w(rems(26.))
                    .p(space::MD)
                    .gap(space::SM)
                    .bg(p.card)
                    .border_color(p.border)
                    .child(
                        ty::LABEL
                            .apply(div())
                            .child(format!("Info — {}", entry.name)),
                    )
                    .child(
                        v_flex()
                            .p(space::SM)
                            .gap(space::XS)
                            .rounded(radius::SMALL)
                            .bg(p.window)
                            .border(BORDER)
                            .border_color(p.border)
                            .child(
                                ty::CAPTION
                                    .apply(div())
                                    .text_color(p.secondary)
                                    .child(format!("Source: {origin}")),
                            )
                            .child(
                                ty::CAPTION
                                    .apply(div())
                                    .text_color(p.secondary)
                                    .child(format!("Kind: {kind_label}")),
                            )
                            .child(
                                ty::CAPTION
                                    .apply(div())
                                    .text_color(p.secondary)
                                    .child(format!("Size: {size_label}")),
                            )
                            .child(
                                ty::CAPTION
                                    .apply(div())
                                    .text_color(p.secondary)
                                    .child(format!("Modified: {modified}")),
                            )
                            .child(
                                ty::CAPTION
                                    .apply(div())
                                    .text_color(p.secondary)
                                    .child(format!("Folder: {location_label}")),
                            )
                            .child(
                                ty::CAPTION
                                    .apply(div())
                                    .text_color(p.tertiary)
                                    .child(format!("Path: {}", entry.path)),
                            ),
                    )
                    .child(
                        h_flex().justify_end().child(
                            btn("modal-close-info", "Close", p)
                                .h(rems(1.875))
                                .px(space::MD)
                                .bg(p.accent)
                                .text_color(p.accent_text)
                                .child("Done")
                                .on_click(cx.listener(|v, _, window, cx| {
                                    v.modal = None;
                                    v.focus.focus(window, cx);
                                    cx.notify();
                                })),
                        ),
                    )
            }
            ModalState::ConflictPrompt {
                conflicts,
                destination_label,
                cut,
                ..
            } => {
                let first = conflicts.first().map(|c| c.name.as_str()).unwrap_or("item");
                let summary = if conflicts.len() == 1 {
                    format!(
                        "An item named \"{first}\" already exists in {destination_label}. How would you like to handle this?"
                    )
                } else {
                    format!(
                        "{} conflicting items (starting with \"{first}\") already exist in {destination_label}. Choose how to handle conflicts (applies recursively inside folders):",
                        conflicts.len()
                    )
                };
                let verb = if *cut {
                    "Move conflict"
                } else {
                    "Copy conflict"
                };
                tokens::raised(v_flex())
                    .w(rems(28.))
                    .p(space::MD)
                    .gap(space::MD)
                    .bg(p.card)
                    .border_color(p.border)
                    .child(ty::LABEL.apply(div()).child(verb))
                    .child(ty::BODY.apply(div()).text_color(p.secondary).child(summary))
                    .child(
                        h_flex()
                            .justify_end()
                            .gap(space::XS)
                            .child(
                                btn("conflict-cancel", "Cancel", p)
                                    .h(rems(1.875))
                                    .px(space::SM)
                                    .child("Cancel")
                                    .on_click(cx.listener(|v, _, window, cx| {
                                        v.resolve_conflict_prompt("cancel", window, cx)
                                    })),
                            )
                            .child(
                                btn("conflict-skip", "Skip", p)
                                    .h(rems(1.875))
                                    .px(space::SM)
                                    .child("Skip")
                                    .on_click(cx.listener(|v, _, window, cx| {
                                        v.resolve_conflict_prompt("skip", window, cx)
                                    })),
                            )
                            .child(
                                btn("conflict-keep", "Keep Both", p)
                                    .h(rems(1.875))
                                    .px(space::SM)
                                    .child("Keep Both")
                                    .on_click(cx.listener(|v, _, window, cx| {
                                        v.resolve_conflict_prompt("rename", window, cx)
                                    })),
                            )
                            .child(
                                btn("conflict-replace", "Replace", p)
                                    .h(rems(1.875))
                                    .px(space::SM)
                                    .bg(p.accent)
                                    .text_color(p.accent_text)
                                    .child("Replace")
                                    .on_click(cx.listener(|v, _, window, cx| {
                                        v.resolve_conflict_prompt("overwrite", window, cx)
                                    })),
                            ),
                    )
            }
            _ => {
                let (title, body, confirm_label, danger) = match modal {
                    ModalState::NewFolder { input } => (
                        "New Folder",
                        Input::new(input, |_, _, _, _| {})
                            .appearance(false)
                            .rounded(radius::SMALL)
                            .bg(p.window)
                            .border(BORDER)
                            .border_color(p.border)
                            .h(rems(2.))
                            .px(space::SM)
                            .into_any_element(),
                        "Create",
                        false,
                    ),
                    ModalState::Rename { input, .. } => (
                        "Rename",
                        Input::new(input, |_, _, _, _| {})
                            .appearance(false)
                            .rounded(radius::SMALL)
                            .bg(p.window)
                            .border(BORDER)
                            .border_color(p.border)
                            .h(rems(2.))
                            .px(space::SM)
                            .into_any_element(),
                        "Rename",
                        false,
                    ),
                    ModalState::ConfirmDelete { targets, is_mac } => {
                        let title = if *is_mac {
                            "Delete from Mac?"
                        } else {
                            "Delete from Android device?"
                        };
                        let msg = if targets.len() == 1 {
                            let (_, name, is_dir) = &targets[0];
                            if *is_dir {
                                format!("Permanently delete folder '{name}' and all its contents?")
                            } else {
                                format!("Permanently delete '{name}'?")
                            }
                        } else {
                            format!(
                                "Permanently delete {} selected items? This cannot be undone.",
                                targets.len()
                            )
                        };
                        (
                            title,
                            ty::BODY
                                .apply(div())
                                .text_color(p.secondary)
                                .child(msg)
                                .into_any_element(),
                            "Delete",
                            true,
                        )
                    }
                    ModalState::GetInfo { .. } | ModalState::ConflictPrompt { .. } => {
                        unreachable!()
                    }
                };
                tokens::raised(v_flex())
                    .w(rems(24.))
                    .p(space::MD)
                    .gap(space::MD)
                    .bg(p.card)
                    .border_color(p.border)
                    .child(ty::LABEL.apply(div()).child(title))
                    .child(body)
                    .child(
                        h_flex()
                            .justify_end()
                            .gap(space::XS)
                            .child(
                                btn("modal-cancel", "Cancel", p)
                                    .h(rems(1.875))
                                    .px(space::MD)
                                    .child("Cancel")
                                    .on_click(cx.listener(|v, _, window, cx| {
                                        v.modal = None;
                                        v.focus.focus(window, cx);
                                        cx.notify();
                                    })),
                            )
                            .child(
                                btn("modal-ok", confirm_label, p)
                                    .h(rems(1.875))
                                    .px(space::MD)
                                    .bg(if danger { p.danger } else { p.accent })
                                    .text_color(if danger { gpui::white() } else { p.accent_text })
                                    .child(confirm_label)
                                    .on_click(
                                        cx.listener(|v, _, window, cx| v.submit_modal(window, cx)),
                                    ),
                            ),
                    )
            }
        };

        Some(
            v_flex()
                .id("modal-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .items_center()
                .justify_center()
                .bg(rgba(0x00000066))
                .child(card),
        )
    }
}

impl Render for DroidBridgeApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.look.palette;
        let rem = px(self.look.rem);
        if window.rem_size() != rem {
            window.set_rem_size(rem);
        }

        let main_pane = if self.page == Page::Settings {
            h_flex().flex_1().min_h_0().px(px(8.)).pb(px(8.)).child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .rounded(radius::LARGE)
                    .border(BORDER)
                    .border_color(p.border)
                    .bg(p.content)
                    .overflow_hidden()
                    .child(self.settings_page(cx)),
            )
        } else {
            let content_area = if self.visible_entries.is_empty() {
                self.empty_browser(cx).into_any_element()
            } else {
                self.file_table(cx).into_any_element()
            };
            h_flex()
                .flex_1()
                .min_h_0()
                .items_stretch()
                .child(self.sidebar(cx))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .mr(px(8.))
                        .mb(px(8.))
                        .rounded(radius::LARGE)
                        .border(BORDER)
                        .border_color(p.border)
                        .bg(p.content)
                        .overflow_hidden()
                        .child(self.status_banners(cx))
                        .child(self.browser_toolbar(cx))
                        .child(content_area)
                        .children(self.transfer_panel(cx)),
                )
        };

        ty::BODY
            .apply(v_flex())
            .id("root")
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .bg(p.window)
            .text_color(p.text)
            .font_family(cx.global::<rf_ui::Theme>().font_family.clone())
            .on_key_down(cx.listener(|v, ev: &KeyDownEvent, window, cx| {
                if ev.keystroke.key == "escape" {
                    if v.modal.is_some() {
                        v.modal = None;
                        v.focus.focus(window, cx);
                        cx.notify();
                    } else if v.context_menu.is_some() {
                        v.context_menu = None;
                        cx.notify();
                    } else if v.page == Page::Settings {
                        v.navigate_page(Page::Browser, window, cx);
                    }
                } else if ev.keystroke.key == "enter" && v.modal.is_some() {
                    v.submit_modal(window, cx);
                } else if ev.keystroke.modifiers.platform && ev.keystroke.key == "f" {
                    v.search.read(cx).focus_handle(cx).focus(window, cx);
                } else if ev.keystroke.modifiers.platform && ev.keystroke.key == "r" {
                    if v.location.is_mac() {
                        v.reload_dir(cx);
                    } else {
                        v.refresh_devices(cx);
                    }
                } else {
                    v.handle_shortcut(
                        ev.keystroke.key.as_str(),
                        ev.keystroke.modifiers.platform,
                        window,
                        cx,
                    );
                }
            }))
            .on_drag_move(cx.listener(|v, _: &DragMoveEvent<ExternalPaths>, _, cx| {
                if !v.dragging {
                    v.dragging = true;
                    cx.notify();
                }
            }))
            .on_file_drop_exit(cx.listener(|v, _, _, cx| {
                v.dragging = false;
                cx.notify();
            }))
            .on_drop(cx.listener(|v, paths: &ExternalPaths, _, cx| {
                v.dragging = false;
                v.upload_paths(paths.paths().to_vec(), cx);
            }))
            .child(self.title_bar(window, cx))
            .child(main_pane)
            .children(self.context_menu_overlay(window, cx))
            .children(self.modal_overlay(cx))
            .when(self.dragging, |d| {
                d.child(
                    v_flex()
                        .id("drop-overlay")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .items_center()
                        .justify_center()
                        .bg(p.content.opacity(0.92))
                        .border(px(2.))
                        .border_color(p.accent)
                        .gap(space::SM)
                        .child(Icon::new(I::Upload).size(icon::XL).text_color(p.accent))
                        .child(ty::TITLE.apply(div()).child(if self.location.is_mac() {
                            "Drop files or folders to copy into Mac folder"
                        } else {
                            "Drop files or folders to upload to Android device"
                        })),
                )
            })
    }
}
