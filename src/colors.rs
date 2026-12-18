//! Colour palettes (editable at runtime) and resolution of terminal colours to egui colours.

use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use egui::Color32;
use serde::{Deserialize, Serialize};

/// Foreground, background, cursor and the 16 ANSI colours, as `[r, g, b]`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Palette {
    #[serde(with = "hex")]
    pub foreground: [u8; 3],
    #[serde(with = "hex")]
    pub background: [u8; 3],
    #[serde(with = "hex")]
    pub cursor: [u8; 3],
    #[serde(with = "hex16")]
    pub ansi: [[u8; 3]; 16],
}

pub const ANSI_NAMES: [&str; 16] = [
    "Black", "Red", "Green", "Yellow", "Blue", "Magenta", "Cyan", "White", "Bright black", "Bright red",
    "Bright green", "Bright yellow", "Bright blue", "Bright magenta", "Bright cyan", "Bright white",
];

const fn h(v: u32) -> [u8; 3] {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

const fn palette(fg: u32, bg: u32, cursor: u32, ansi: [u32; 16]) -> Palette {
    let mut a = [[0u8; 3]; 16];
    let mut i = 0;
    while i < 16 {
        a[i] = h(ansi[i]);
        i += 1;
    }
    Palette { foreground: h(fg), background: h(bg), cursor: h(cursor), ansi: a }
}

/// Built-in palettes: (name, palette).
pub fn presets() -> Vec<(&'static str, Palette)> {
    vec![
        (
            "Campbell",
            palette(0xcccccc, 0x121214, 0xffcc66, [
                0x0c0c0c, 0xc50f1f, 0x13a10e, 0xc19c00, 0x0037da, 0x881798, 0x3a96dd, 0xcccccc, 0x767676,
                0xe74856, 0x16c60c, 0xf9f1a5, 0x3b78ff, 0xb4009e, 0x61d6d6, 0xf2f2f2,
            ]),
        ),
        (
            "One Half Dark",
            palette(0xdcdfe4, 0x282c34, 0xa3b3cc, [
                0x282c34, 0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xdcdfe4, 0x5a6374,
                0xe06c75, 0x98c379, 0xe5c07b, 0x61afef, 0xc678dd, 0x56b6c2, 0xdcdfe4,
            ]),
        ),
        (
            "Solarized Dark",
            palette(0x839496, 0x002b36, 0x93a1a1, [
                0x073642, 0xdc322f, 0x859900, 0xb58900, 0x268bd2, 0xd33682, 0x2aa198, 0xeee8d5, 0x002b36,
                0xcb4b16, 0x586e75, 0x657b83, 0x839496, 0x6c71c4, 0x93a1a1, 0xfdf6e3,
            ]),
        ),
        (
            "Gruvbox Dark",
            palette(0xebdbb2, 0x282828, 0xebdbb2, [
                0x282828, 0xcc241d, 0x98971a, 0xd79921, 0x458588, 0xb16286, 0x689d6a, 0xa89984, 0x928374,
                0xfb4934, 0xb8bb26, 0xfabd2f, 0x83a598, 0xd3869b, 0x8ec07c, 0xebdbb2,
            ]),
        ),
        (
            "Tango Light",
            palette(0x2e3436, 0xfafafa, 0x2e3436, [
                0x000000, 0xcc0000, 0x4e9a06, 0xc4a000, 0x3465a4, 0x75507b, 0x06989a, 0xd3d7cf, 0x555753,
                0xef2929, 0x8ae234, 0xfce94f, 0x729fcf, 0xad7fa8, 0x34e2e2, 0xeeeeec,
            ]),
        ),
    ]
}

impl Default for Palette {
    fn default() -> Self {
        presets().remove(0).1
    }
}

fn rgb(c: [u8; 3]) -> Rgb {
    Rgb { r: c[0], g: c[1], b: c[2] }
}

fn dim(c: Rgb) -> Rgb {
    Rgb { r: (c.r as u16 * 2 / 3) as u8, g: (c.g as u16 * 2 / 3) as u8, b: (c.b as u16 * 2 / 3) as u8 }
}

impl Palette {
    /// The xterm 256-colour palette plus named slots (0..=268).
    pub fn default_slot(&self, i: usize) -> Rgb {
        match i {
            0..=15 => rgb(self.ansi[i]),
            16..=231 => {
                let i = i - 16;
                let level = |v: usize| if v == 0 { 0 } else { (55 + v * 40) as u8 };
                Rgb { r: level(i / 36), g: level((i / 6) % 6), b: level(i % 6) }
            }
            232..=255 => {
                let v = (8 + (i - 232) * 10) as u8;
                Rgb { r: v, g: v, b: v }
            }
            x if x == NamedColor::Foreground as usize || x == NamedColor::BrightForeground as usize => {
                rgb(self.foreground)
            }
            x if x == NamedColor::Background as usize => rgb(self.background),
            x if x == NamedColor::Cursor as usize => rgb(self.cursor),
            x if x == NamedColor::DimForeground as usize => dim(rgb(self.foreground)),
            x if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize).contains(&x) => {
                dim(rgb(self.ansi[x - NamedColor::DimBlack as usize]))
            }
            _ => rgb(self.foreground),
        }
    }

    /// A slot, honouring colours the running program changed (OSC 4/10/11).
    pub fn slot(&self, colors: &Colors, i: usize) -> Rgb {
        colors[i].unwrap_or_else(|| self.default_slot(i))
    }

    pub fn resolve(&self, color: Color, colors: &Colors, bold: bool) -> Rgb {
        let brighten = |i: usize| if bold && i < 8 { i + 8 } else { i };
        match color {
            Color::Spec(rgb) => rgb,
            Color::Indexed(i) => self.slot(colors, brighten(i as usize)),
            Color::Named(n) => self.slot(colors, brighten(n as usize)),
        }
    }
}

pub fn c32(c: Rgb) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

pub fn arr32(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn to_hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn from_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some(h(v))
}

mod hex {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(c: &[u8; 3], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&super::to_hex(*c))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 3], D::Error> {
        let s = String::deserialize(d)?;
        super::from_hex(&s).ok_or_else(|| D::Error::custom(format!("bad colour {s:?}, expected #rrggbb")))
    }
}

mod hex16 {
    use serde::{Deserialize, Deserializer, Serializer, de::Error, ser::SerializeSeq};

    pub fn serialize<S: Serializer>(c: &[[u8; 3]; 16], s: S) -> Result<S::Ok, S::Error> {
        let mut seq = s.serialize_seq(Some(16))?;
        for x in c {
            seq.serialize_element(&super::to_hex(*x))?;
        }
        seq.end()
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[[u8; 3]; 16], D::Error> {
        let v = Vec::<String>::deserialize(d)?;
        if v.len() != 16 {
            return Err(D::Error::custom("ansi needs exactly 16 colours"));
        }
        let mut out = [[0u8; 3]; 16];
        for (o, s) in out.iter_mut().zip(&v) {
            *o = super::from_hex(s).ok_or_else(|| D::Error::custom(format!("bad colour {s:?}")))?;
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_toml_round_trip() {
        for (_, p) in presets() {
            let text = toml::to_string(&p).unwrap();
            assert_eq!(toml::from_str::<Palette>(&text).unwrap(), p);
        }
        assert_eq!(from_hex("#12ab3C"), Some([0x12, 0xab, 0x3c]));
    }
}
