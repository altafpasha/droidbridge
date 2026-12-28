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

    pub fn resolve(
        data: Option<&[u8]>,
        fallback: &str,
        system_dark: bool,
        last: Option<&Self>,
    ) -> Self {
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
                Some("solid") => Material::Solid,
                Some("acrylic") | Some("glass") | Some("translucent") => Material::Acrylic,
                _ => Material::Acrylic,
            }
        };
        let glassy = material == Material::Acrylic;
        let c = &v["colors"];
        let get = |key: &str, d, l| {
            color(&c[key]).unwrap_or_else(|| rgba(if dark { d } else { l }).into())
        };
        let mut palette = Palette {
            window: get(
                "window",
                if glassy { 0x2020207a } else { 0x202020ff },
                if glassy { 0xf3f3f388 } else { 0xf3f3f3ff },
            ),
            sidebar: get("sidebar", 0x00000000, 0x00000000),
            content: get(
                "content",
                if glassy { 0x161618cc } else { 0x161618ff },
                if glassy { 0xffffffd8 } else { 0xffffffff },
            ),
            card: get(
                "card",
                if glassy { 0x2c2c2ed8 } else { 0x2c2c2eff },
                if glassy { 0xf9f9fae6 } else { 0xf9f9faff },
            ),
            text: get("text", 0xfffffff0, 0x000000e6),
            secondary: get("text_secondary", 0xffffffb3, 0x0000009e),
            tertiary: get("text_tertiary", 0xffffff75, 0x00000073),
            border: get("border", 0xffffff16, 0x00000014),
            divider: get("divider", 0xffffff12, 0x00000010),
            accent: color(&c["accent"])
                .or_else(|| color(&v["accent"]))
                .unwrap_or_else(|| gpui::rgb(if dark { 0x60cdff } else { 0x005fb8 }).into()),
            accent_text: get("accent_text", 0x000000e6, 0xffffffff),
            hover: get("hover", 0xffffff10, 0x0000000a),
            pressed: get("pressed", 0xffffff1a, 0x00000012),
            selection: get("selection", 0xffffff15, 0x0000000e),
            danger: get("danger", 0xff99a4ff, 0xc42b1cff),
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
            animations: v["animations"]
                .as_bool()
                .unwrap_or(v["animations"] != "off"),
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
        assert_eq!(light.background(), WindowBackgroundAppearance::Blurred);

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
