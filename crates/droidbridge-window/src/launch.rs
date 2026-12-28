#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Browser,
    Settings,
}

#[derive(Debug, PartialEq, Eq)]
pub struct LaunchArgs {
    pub page: Page,
    pub theme: String,
    pub device_id: Option<String>,
}

pub fn parse(args: impl IntoIterator<Item = String>) -> LaunchArgs {
    let mut args = args.into_iter();
    let mut page = Page::Browser;
    let mut theme = "system".to_string();
    let mut device_id = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--theme" => {
                if let Some(val) = args.next() {
                    theme = val;
                }
            }
            "--lang" => {
                let _ = args.next();
            }
            "--settings" => page = Page::Settings,
            "--device" => {
                device_id = args.next().filter(|s| !s.trim().is_empty());
            }
            _ => {}
        }
    }

    LaunchArgs {
        page,
        theme,
        device_id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rustyfiles_theme_lang_and_settings_flags() {
        let out = parse(
            [
                "--theme",
                "dark",
                "--lang",
                "en",
                "--settings",
                "--unknown",
                "foo",
            ]
            .into_iter()
            .map(String::from),
        );
        assert_eq!(
            out,
            LaunchArgs {
                page: Page::Settings,
                theme: "dark".into(),
                device_id: None,
            }
        );
    }

    #[test]
    fn parses_device_selection_flag() {
        let out = parse(["--device", "PIXEL-9-123"].into_iter().map(String::from));
        assert_eq!(out.page, Page::Browser);
        assert_eq!(out.device_id.as_deref(), Some("PIXEL-9-123"));
    }
}
