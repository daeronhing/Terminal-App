//! User configuration: `config.toml` next to `rterm.exe` (all fields optional).
//!
//! ```toml
//! shell = "C:\\Program Files\\Git\\bin\\bash.exe"
//! args = ["--login", "-i"]
//! font_size = 15.0
//! font_path = "C:\\Windows\\Fonts\\CascadiaMono.ttf"
//! scrollback = 10000
//! ```

use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    pub shell: Option<String>,
    pub args: Option<Vec<String>>,
    pub font_size: f32,
    pub font_path: Option<String>,
    pub scrollback: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self { shell: None, args: None, font_size: 15.0, font_path: None, scrollback: 10_000 }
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

    /// Monospace font file to use; falls back to egui's built-in font if none exists.
    pub fn font_file(&self) -> Option<PathBuf> {
        if let Some(p) = &self.font_path {
            return Some(PathBuf::from(p));
        }
        let fonts = std::env::var("WINDIR").map(|w| PathBuf::from(w).join("Fonts")).ok()?;
        ["CascadiaMono.ttf", "consola.ttf"].iter().map(|f| fonts.join(f)).find(|p| p.exists())
    }
}

fn config_path() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join("config.toml"))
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
