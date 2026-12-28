mod app;
mod client;
mod clipboard;
mod launch;
mod look;
mod model;
mod view;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui::*;
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
pub struct Placement {
    rect: [f32; 4],
    maximized: bool,
}

impl Placement {
    fn bounds(&self, cx: &App) -> Option<WindowBounds> {
        let [x, y, w, h] = self.rect;
        if w < 640. || h < 420. {
            return None;
        }
        let mut rect = Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
        let area = cx
            .displays()
            .into_iter()
            .map(|d| d.visible_bounds())
            .find(|b| b.contains(&rect.center()))?;
        rect.size.width = rect.size.width.min(area.size.width);
        rect.size.height = rect.size.height.min(area.size.height);
        rect.origin.x = rect
            .origin
            .x
            .clamp(area.left(), area.right() - rect.size.width);
        rect.origin.y = rect
            .origin
            .y
            .clamp(area.top(), area.bottom() - rect.size.height);
        Some(if self.maximized {
            WindowBounds::Maximized(rect)
        } else {
            WindowBounds::Windowed(rect)
        })
    }

    fn watch(
        path: PathBuf,
        window: &mut Window,
        cx: &Context<app::DroidBridgeApp>,
    ) -> std::sync::mpsc::Sender<Self> {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(mut last) = rx.recv() {
                while let Ok(next) = rx.recv_timeout(Duration::from_millis(200)) {
                    last = next;
                }
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                if let Ok(data) = serde_json::to_vec(&last) {
                    let _ = std::fs::write(&path, data);
                }
            }
        });
        cx.observe_window_bounds(window, move |v, window, _| {
            if window.is_visible() {
                v.remember_placement(window);
            }
        })
        .detach();
        tx
    }
}

impl app::DroidBridgeApp {
    pub fn remember_placement(&self, window: &Window) {
        let bounds = window.window_bounds();
        let b = bounds.get_bounds();
        let rect = [
            b.origin.x.into(),
            b.origin.y.into(),
            b.size.width.into(),
            b.size.height.into(),
        ];
        let _ = self.placement.send(Placement {
            rect,
            maximized: matches!(bounds, WindowBounds::Maximized(_)),
        });
    }
}

fn main() {
    let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
    else {
        return;
    };
    let places = client::Places::read(&dir);
    let args = std::env::args_os()
        .skip(1)
        .map(|s| s.to_string_lossy().into_owned());
    let launch_args = launch::parse(args);

    let window_json = places.data.join("window.json");
    let saved = client::read_json::<Placement>(&window_json);
    let initial_look = std::fs::read(look::path(&dir)).ok();

    gpui_platform::application()
        .with_assets(rf_ui::IconAssets)
        .run(move |cx| {
            rf_ui::init(cx, rf_ui::Interface::Workspace);
            let dark = rf_ui::theme::dark(cx.window_appearance());
            let look = look::Look::resolve(initial_look.as_deref(), &launch_args.theme, dark, None);
            look.install(cx);

            let bounds = saved.and_then(|s| s.bounds(cx)).unwrap_or_else(|| {
                WindowBounds::Windowed(Bounds::centered(None, size(px(1020.), px(660.)), cx))
            });
            let options = WindowOptions {
                window_bounds: Some(bounds),
                window_min_size: Some(size(px(640.), px(420.))),
                window_background: look.background(),
                ..rf_ui::title_bar::window_options()
            };
            let owned_daemon = Arc::new(Mutex::new(None::<client::Client>));
            let quit_daemon = Arc::clone(&owned_daemon);
            cx.on_app_quit(move |_| {
                let client = quit_daemon.lock().ok().and_then(|mut g| g.take());
                async move {
                    if let Some(client) = client {
                        let _ = client.shutdown();
                    }
                }
            })
            .detach();
            cx.on_window_closed(|cx, _| cx.quit()).detach();
            let opened = rf_ui::root::open(options, cx, move |window, cx| {
                window.set_window_title("DroidBridge");
                cx.new(|cx| {
                    let placement = Placement::watch(window_json, window, cx);
                    app::DroidBridgeApp::new(
                        app::AppLaunchConfig {
                            places,
                            look,
                            dir,
                            fallback_theme: launch_args.theme,
                            initial_page: launch_args.page,
                            preferred_device: launch_args.device_id,
                            placement,
                            owned_daemon,
                        },
                        window,
                        cx,
                    )
                })
            });
            if opened.is_err() {
                cx.quit();
            }
        });
}
