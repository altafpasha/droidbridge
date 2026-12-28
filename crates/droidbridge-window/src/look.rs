use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{App, Hsla, WindowAppearance, WindowBackgroundAppearance, rgba};
use rf_ui::{Theme, look::Material};
use serde_json::Value;

static MOTION: AtomicBool = AtomicBool::new(true);

#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub window: Hsla,
    pub sidebar: Hsla,
    pub content: Hsla,
    pub card: Hsla,
    pub text: Hsla,
    pub secondary: Hsla,
    pub tertiary: Hsla,
    pub border: Hsla,
    pub divider: Hsla,
    pub accent: Hsla,
    pub accent_text: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    pub selection: Hsla,
    pub danger: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
}

#[derive(Clone, PartialEq)]
pub struct Look {
    pub palette: Palette,
    pub rem: f32,
    pub animations: bool,
    dark: bool,
    named: bool,
    font: String,
    material: Material,
}

pub fn path(dir: &Path) -> PathBuf {
    if let Some(p) = std::env::var_os("RUSTYFILES_LOOK").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    dir.ancestors().nth(2).unwrap_or(dir).join("look.json")
}

fn color(value: &Value) -> Option<Hsla> {
    let s = value.as_str()?.strip_prefix('#')?;
    let n = u32::from_str_radix(s, 16).ok()?;
    match s.len() {
        6 => Some(gpui::rgb(n).into()),
        8 => Some(rgba(n).into()),
        _ => None,
    }
}

impl Look {
    pub fn read(path: &Path, fallback: &str, system_dark: bool, last: Option<&Self>) -> Self {
        match std::fs::read(path) {
            Ok(data) => Self::resolve(Some(&data), fallback, system_dark, last),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Self::resolve(None, fallback, system_dark, None)
            }
            Err(_) => Self::resolve(None, fallback, system_dark, last),
        }
    }

    pub fn resolve(data: Option<&[u8]>, fallback: &str, system_dark: bool, last: Option<&Self>) -> Self {
        let parsed = data
            .and_then(|s| serde_json::from_slice::<Value>(s).ok())
            .filter(|v| v["version"] == 1 && v["theme"].is_string() && v["colors"].is_object());
        if parsed.is_none()
            && let Some(last) = last
        {
            return last.clone();
        }
        let v = parsed.unwrap_or_default();
        let theme = v["theme"].as_str().unwrap_or(fallback);
        let black = theme == "black";
        let dark = match theme {
            "dark" | "black" => true,
            "light" => false,
            _ => system_dark,
        };
        let material = if black {
            Material::Solid
        } else {
            match v["material"].as_str() {
                Some("acrylic") => Material::Acrylic,
                _ => Material::Solid,
            }
        };
        let c = &v["colors"];
        let get = |key: &str, d, l| {
            color(&c[key]).unwrap_or_else(|| rgba(if dark { d } else { l }).into())
        };
        let mut palette = Palette {
            window: get("window", 0x1c1c1eff, 0xf5f5f7ff),
            sidebar: get("sidebar", 0x242426ff, 0xebebedff),
            content: get("content", 0x18181aff, 0xffffffff),
            card: get("card", 0x2a2a2dff, 0xf8f8faff),
            text: get("text", 0xfffffff0, 0x141416ff),
            secondary: get("text_secondary", 0xffffffa8, 0x5c5c64ff),
            tertiary: get("text_tertiary", 0xffffff6e, 0x8a8a94ff),
            border: get("border", 0xffffff18, 0x00000018),
            divider: get("divider", 0xffffff14, 0x00000012),
            accent: color(&c["accent"])
                .or_else(|| color(&v["accent"]))
                .unwrap_or_else(|| gpui::rgb(if dark { 0x34d399 } else { 0x15803d }).into()),
            accent_text: get("accent_text", 0x052e16ff, 0xffffffff),
            hover: get("hover", 0xffffff10, 0x00000008),
            pressed: get("pressed", 0xffffff1c, 0x00000012),
            selection: get("selection", 0x34d39924, 0x15803d1a),
            danger: get("danger", 0xf87171ff, 0xdc2626ff),
            success: gpui::rgb(if dark { 0x4ade80 } else { 0x16a34a }).into(),
            warning: gpui::rgb(if dark { 0xfbbf24 } else { 0xd97706 }).into(),
        };
        if black {
            palette.window = gpui::black();
            palette.content = gpui::black();
            palette.sidebar = gpui::black();
        }
        Self {
            palette,
            dark,
            material,
            named: matches!(theme, "light" | "dark" | "black"),
            font: v["font"].as_str().unwrap_or_default().to_string(),
            rem: 16. * v["text_percent"].as_u64().unwrap_or(100).clamp(75, 200) as f32 / 100.,
            animations: v["animations"].as_bool().unwrap_or(v["animations"] != "off"),
        }
    }

    pub fn appearance(&self) -> Option<WindowAppearance> {
        self.named.then_some(if self.dark {
            WindowAppearance::Dark
        } else {
            WindowAppearance::Light
        })
    }

    pub fn background(&self) -> WindowBackgroundAppearance {
        if self.material == Material::Acrylic {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Opaque
        }
    }

    pub fn install(&self, cx: &mut App) {
        MOTION.store(self.animations, Ordering::Relaxed);
        cx.set_window_appearance(self.appearance());
        let p = self.palette;
        let font_family = if self.font.is_empty() {
            rf_ui::theme::system_font(cx)
        } else {
            self.font.clone().into()
        };
        cx.set_global(Theme {
            dark: self.dark,
            card: p.card,
            text: p.text,
            text_secondary: p.secondary,
            border: p.border,
            accent: p.accent,
            material: self.material,
            font_family,
            animations: || MOTION.load(Ordering::Relaxed),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_system_light_and_dark_themes_and_look_json() {
        let light = Look::resolve(None, "light", true, None);
        assert_eq!(light.appearance(), Some(WindowAppearance::Light));

        let look_json = br##"{
            "version": 1,
            "theme": "dark",
            "accent": "#22C55E",
            "font": "SF Pro Text",
            "text_percent": 112,
            "material": "solid",
            "colors": {
                "window": "#18181B",
                "text": "#FAFAFA"
            }
        }"##;
        let resolved = Look::resolve(Some(look_json), "light", false, None);
        assert_eq!(resolved.appearance(), Some(WindowAppearance::Dark));
        assert!((resolved.rem - 17.92).abs() < 0.05);
    }
}
