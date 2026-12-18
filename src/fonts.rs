//! Discovering installed fonts (for the Settings font picker) and loading the chosen one.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct FontInfo {
    pub family: String,
    pub path: PathBuf,
    pub monospace: bool,
}

/// Scan system and per-user font folders. Slow-ish: call from a background thread.
pub fn scan() -> Vec<FontInfo> {
    let mut dirs = Vec::new();
    if let Some(w) = std::env::var_os("WINDIR") {
        dirs.push(PathBuf::from(w).join("Fonts"));
    }
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(PathBuf::from(l).join(r"Microsoft\Windows\Fonts"));
    }
    // family -> (is_regular, info); prefer the regular face of each family.
    let mut by_family: BTreeMap<String, (bool, FontInfo)> = BTreeMap::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            if !matches!(ext.as_str(), "ttf" | "otf") {
                continue;
            }
            if entry.metadata().is_ok_and(|m| m.len() > 16 * 1024 * 1024) {
                continue;
            }
            let Some((family, regular, monospace)) = inspect(&path) else { continue };
            let replace = match by_family.get(&family) {
                None => true,
                Some((was_regular, _)) => regular && !was_regular,
            };
            if replace {
                by_family.insert(family.clone(), (regular, FontInfo { family, path, monospace }));
            }
        }
    }
    by_family.into_values().map(|(_, f)| f).collect()
}

fn inspect(path: &Path) -> Option<(String, bool, bool)> {
    let data = std::fs::read(path).ok()?;
    let face = ttf_parser::Face::parse(&data, 0).ok()?;
    let name_of = |id| {
        face.names()
            .into_iter()
            .filter(|n| n.name_id == id && n.is_unicode())
            .find_map(|n| n.to_string())
    };
    let family = name_of(ttf_parser::name_id::TYPOGRAPHIC_FAMILY).or_else(|| name_of(ttf_parser::name_id::FAMILY))?;
    let advance = |c| face.glyph_index(c).and_then(|g| face.glyph_hor_advance(g));
    let same_width = matches!((advance('i'), advance('M')), (Some(a), Some(b)) if a == b && a > 0);
    let monospace = face.is_monospaced() || same_width;
    let regular = face.is_regular() || (!face.is_bold() && !face.is_italic());
    Some((family, regular, monospace))
}

/// The font file to use when none is configured.
pub fn default_font_file() -> Option<PathBuf> {
    let fonts = std::env::var("WINDIR").map(|w| PathBuf::from(w).join("Fonts")).ok()?;
    ["CascadiaMono.ttf", "consola.ttf"].iter().map(|f| fonts.join(f)).find(|p| p.exists())
}

/// Install `path` (or egui's built-in monospace font if `None`) as the terminal font.
pub fn install(ctx: &egui::Context, path: Option<&Path>) -> Result<(), String> {
    let mut fonts = egui::FontDefinitions::default();
    if let Some(path) = path {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        ttf_parser::Face::parse(&bytes, 0).map_err(|e| format!("{}: {e}", path.display()))?;
        fonts.font_data.insert("term".to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
        if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
            family.insert(0, "term".to_owned());
        }
    }
    ctx.set_fonts(fonts);
    Ok(())
}

/// Short display name for a font file path.
pub fn display_name(path: Option<&Path>, known: &[FontInfo]) -> String {
    match path {
        None => "Built-in (Hack)".into(),
        Some(p) => known
            .iter()
            .find(|f| f.path == p)
            .map(|f| f.family.clone())
            .unwrap_or_else(|| p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()),
    }
}
