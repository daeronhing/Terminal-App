//! Colour palette and resolution of terminal colours to egui colours.

use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use egui::Color32;

pub const FOREGROUND: Rgb = Rgb { r: 0xcc, g: 0xcc, b: 0xcc };
pub const BACKGROUND: Rgb = Rgb { r: 0x12, g: 0x12, b: 0x14 };
pub const CURSOR: Rgb = Rgb { r: 0xff, g: 0xcc, b: 0x66 };

/// Base 16 colours (a softened "Campbell" palette).
const BASE16: [Rgb; 16] = [
    Rgb { r: 0x0c, g: 0x0c, b: 0x0c },
    Rgb { r: 0xc5, g: 0x0f, b: 0x1f },
    Rgb { r: 0x13, g: 0xa1, b: 0x0e },
    Rgb { r: 0xc1, g: 0x9c, b: 0x00 },
    Rgb { r: 0x00, g: 0x37, b: 0xda },
    Rgb { r: 0x88, g: 0x17, b: 0x98 },
    Rgb { r: 0x3a, g: 0x96, b: 0xdd },
    Rgb { r: 0xcc, g: 0xcc, b: 0xcc },
    Rgb { r: 0x76, g: 0x76, b: 0x76 },
    Rgb { r: 0xe7, g: 0x48, b: 0x56 },
    Rgb { r: 0x16, g: 0xc6, b: 0x0c },
    Rgb { r: 0xf9, g: 0xf1, b: 0xa5 },
    Rgb { r: 0x3b, g: 0x78, b: 0xff },
    Rgb { r: 0xb4, g: 0x00, b: 0x9e },
    Rgb { r: 0x61, g: 0xd6, b: 0xd6 },
    Rgb { r: 0xf2, g: 0xf2, b: 0xf2 },
];

/// The default xterm 256-colour palette.
pub fn indexed(i: usize) -> Rgb {
    match i {
        0..=15 => BASE16[i],
        16..=231 => {
            let i = i - 16;
            let level = |v: usize| if v == 0 { 0 } else { (55 + v * 40) as u8 };
            Rgb { r: level(i / 36), g: level((i / 6) % 6), b: level(i % 6) }
        }
        232..=255 => {
            let v = (8 + (i - 232) * 10) as u8;
            Rgb { r: v, g: v, b: v }
        }
        _ => FOREGROUND,
    }
}

/// Default for any colour slot (0..=268) the program hasn't overridden.
pub fn default_slot(i: usize) -> Rgb {
    match i {
        0..=255 => indexed(i),
        x if x == NamedColor::Foreground as usize || x == NamedColor::BrightForeground as usize => FOREGROUND,
        x if x == NamedColor::Background as usize => BACKGROUND,
        x if x == NamedColor::Cursor as usize => CURSOR,
        x if x == NamedColor::DimForeground as usize => dim(FOREGROUND),
        x if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize).contains(&x) => {
            dim(BASE16[x - NamedColor::DimBlack as usize])
        }
        _ => FOREGROUND,
    }
}

fn dim(c: Rgb) -> Rgb {
    Rgb { r: (c.r as u16 * 2 / 3) as u8, g: (c.g as u16 * 2 / 3) as u8, b: (c.b as u16 * 2 / 3) as u8 }
}

pub fn slot(colors: &Colors, i: usize) -> Rgb {
    colors[i].unwrap_or_else(|| default_slot(i))
}

pub fn resolve(color: Color, colors: &Colors, bold: bool) -> Rgb {
    match color {
        Color::Spec(rgb) => rgb,
        Color::Indexed(i) => {
            let i = i as usize;
            slot(colors, if bold && i < 8 { i + 8 } else { i })
        }
        Color::Named(n) => {
            let i = n as usize;
            slot(colors, if bold && i < 8 { i + 8 } else { i })
        }
    }
}

pub fn c32(c: Rgb) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}
