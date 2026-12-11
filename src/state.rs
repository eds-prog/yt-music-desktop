//! What the app remembers between runs: the window's place and size, and the tray setting.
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

#[derive(Clone, Debug)]
pub struct Settings {
    pub window: Option<Geometry>,
    /// Closing the window hides it to the tray (music keeps playing) instead of quitting.
    pub close_to_tray: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { window: None, close_to_tray: true }
    }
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
                "close_to_tray" => s.close_to_tray = v != "false",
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
        let mut out = format!("close_to_tray={}\n", self.close_to_tray);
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
