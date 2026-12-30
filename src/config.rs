//! User configuration (all fields optional), read from:
//! - `config.toml` next to `rterm.exe`, if it exists (portable mode), else
//! - `%APPDATA%\rterm\config.toml` (normal installs; Program Files isn't writable).
//!
//! ```toml
//! shell = "C:\\Program Files\\Git\\bin\\bash.exe"
//! args = ["--login", "-i"]
//! font_size = 15.0
//! font_path = "C:\\Windows\\Fonts\\CascadiaMono.ttf"
//! scrollback = 10000
//! palette_name = "Campbell"
//! ssh_sounds = true
//!
//! [keybindings]          # only changes from the defaults
//! new_tab = "Ctrl+N"
//!
//! [palette]              # written by the Settings window
//! background = "#121214"
//! ```
//!
//! The Settings and Keybindings windows rewrite this file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::colors::Palette;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shell: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub args: Option<Vec<String>>,
    pub font_size: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_path: Option<String>,
    pub scrollback: usize,
    /// Preset the palette was based on ("Custom" once edited).
    pub palette_name: String,
    /// Play a sound when an SSH session connects or disconnects.
    pub ssh_sounds: bool,
    pub keybindings: BTreeMap<String, String>,
    pub palette: Palette,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            shell: None,
            args: None,
            font_size: 15.0,
            font_path: None,
            scrollback: 10_000,
            palette_name: "Campbell".into(),
            ssh_sounds: true,
            keybindings: BTreeMap::new(),
            palette: Palette::default(),
        }
    }
}

impl Config {
    pub fn load() -> Self {
        let Some(path) = config_path() else { return Self::default() };
        match std::fs::read_to_string(&path) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|e| {
                eprintln!("rterm: ignoring invalid {}: {e}", path.display());
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> Result<PathBuf, String> {
        let path = config_path().ok_or("cannot locate a config folder")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(path)
    }

    /// The shell program and arguments to start in each new pane.
    pub fn shell_command(&self) -> (String, Vec<String>) {
        if let Some(shell) = &self.shell {
            return (shell.clone(), self.args.clone().unwrap_or_default());
        }
        if let Some(nu) = find_nu() {
            return (nu.to_string_lossy().into_owned(), self.args.clone().unwrap_or_default());
        }
        let git_bash = Path::new(r"C:\Program Files\Git\bin\bash.exe");
        if git_bash.exists() {
            return (git_bash.to_string_lossy().into_owned(), vec!["--login".into(), "-i".into()]);
        }
        ("cmd.exe".into(), Vec::new())
    }

    /// Font file to use; `None` means egui's built-in monospace font.
    pub fn font_file(&self) -> Option<PathBuf> {
        match self.font_path.as_deref() {
            Some(BUILTIN_FONT) => None,
            Some(p) => Some(PathBuf::from(p)),
            None => crate::fonts::default_font_file(),
        }
    }
}

/// `font_path` value selecting egui's built-in font.
pub const BUILTIN_FONT: &str = "builtin";

pub fn config_path() -> Option<PathBuf> {
    let portable = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("config.toml")));
    if let Some(p) = portable.filter(|p| p.is_file()) {
        return Some(p);
    }
    let appdata = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(appdata).join("rterm").join("config.toml"))
}

fn find_nu() -> Option<PathBuf> {
    let on_path = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .map(|dir| dir.join("nu.exe"));
    // winget's per-user install location, in case PATH is stale for this process.
    let local = std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join(r"Programs\nu\bin\nu.exe"));
    let program_files = Some(PathBuf::from(r"C:\Program Files\nu\bin\nu.exe"));
    on_path.chain(local).chain(program_files).find(|p| p.is_file())
}
