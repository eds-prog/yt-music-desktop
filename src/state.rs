//! What the app remembers between runs: the window's place and size, and what closing does.
//! A plain `key=value` file in the data folder; a missing or broken file means defaults.

use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    /// Outer position and inner size, in physical pixels, of the window when not maximized.
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

/// What closing the window does.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum OnClose {
    /// Ask each time: hide to the tray or quit.
    #[default]
    Ask,
    /// Hide to the tray; the music keeps playing (audio only).
    Tray,
    Quit,
}

impl OnClose {
    fn as_str(self) -> &'static str {
        match self {
            OnClose::Ask => "ask",
            OnClose::Tray => "tray",
            OnClose::Quit => "quit",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Settings {
    pub window: Option<Geometry>,
    pub on_close: OnClose,
    /// When updates were last looked for (seconds since 1970), to look at most once a day.
    pub last_update_check: u64,
}

fn file(dir: &Path) -> PathBuf {
    dir.join("settings.txt")
}

impl Settings {
    pub fn load(dir: &Path) -> Settings {
        let text = match std::fs::read_to_string(file(dir)) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Settings::default(),
            Err(e) => {
                log::warn!("settings unreadable, using defaults: {e}");
                return Settings::default();
            }
        };
        let mut s = Settings::default();
        let (mut x, mut y, mut w, mut h, mut max) = (None, None, None, None, false);
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "x" => x = v.parse().ok(),
                "y" => y = v.parse().ok(),
                "width" => w = v.parse().ok(),
                "height" => h = v.parse().ok(),
                "maximized" => max = v == "true",
                "on_close" => {
                    s.on_close = match v {
                        "tray" => OnClose::Tray,
                        "quit" => OnClose::Quit,
                        _ => OnClose::Ask,
                    }
                }
                "last_update_check" => s.last_update_check = v.parse().unwrap_or(0),
                // 0.2.0's setting, never chosen by the user (it defaulted on): ask instead
                "close_to_tray" => {}
                other => log::debug!("settings: unknown key {other}"),
            }
        }
        if let (Some(x), Some(y), Some(width), Some(height)) = (x, y, w, h) {
            if width >= 200 && height >= 150 {
                s.window = Some(Geometry { x, y, width, height, maximized: max });
            }
        }
        s
    }

    pub fn save(&self, dir: &Path) {
        let mut out = format!("on_close={}\nlast_update_check={}\n", self.on_close.as_str(), self.last_update_check);
        if let Some(g) = self.window {
            out += &format!(
                "x={}\ny={}\nwidth={}\nheight={}\nmaximized={}\n",
                g.x, g.y, g.width, g.height, g.maximized
            );
        }
        // write beside, then rename: a crash mid-write never leaves half a file
        let path = file(dir);
        let tmp = path.with_extension("tmp");
        let r = std::fs::write(&tmp, out).and_then(|()| std::fs::rename(&tmp, &path));
        if let Err(e) = r {
            log::warn!("couldn't save settings to {}: {e}", path.display());
        }
    }
}
