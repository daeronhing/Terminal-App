//! Painting a pane's terminal grid with egui.

use alacritty_terminal::index::Point;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::{CursorShape, NamedColor, Rgb};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

use crate::colors::{Palette, c32};
use crate::pane::{GridSize, Pane};

pub const PAD: f32 = 4.0;
const SELECTION_BG: Color32 = Color32::from_rgb(0x3a, 0x50, 0x78);

#[derive(Clone)]
pub struct Metrics {
    pub font: FontId,
    pub cw: f32,
    pub ch: f32,
}

impl Metrics {
    pub fn new(ctx: &egui::Context, size: f32) -> Self {
        let font = FontId::monospace(size);
        let (cw, ch) = ctx.fonts_mut(|f| (f.glyph_width(&font, 'M'), f.row_height(&font)));
        Self { font, cw: cw.max(1.0), ch: ch.max(1.0) }
    }

    pub fn grid_size(&self, rect: Rect) -> GridSize {
        let cols = ((rect.width() - 2.0 * PAD) / self.cw).floor().max(2.0) as usize;
        let rows = ((rect.height() - 2.0 * PAD) / self.ch).floor().max(1.0) as usize;
        GridSize { cols, rows }
    }

    pub fn cell_px(&self, ppp: f32) -> (u16, u16) {
        ((self.cw * ppp).round() as u16, (self.ch * ppp).round() as u16)
    }

    /// Grid point under a screen position, plus whether it's on the cell's right half.
    pub fn point_at(&self, rect: Rect, pos: Pos2, size: GridSize, display_offset: usize) -> (Point, bool) {
        let x = ((pos.x - rect.min.x - PAD) / self.cw).max(0.0);
        let y = ((pos.y - rect.min.y - PAD) / self.ch).max(0.0);
        let col = (x as usize).min(size.cols - 1);
        let row = (y as usize).min(size.rows - 1);
        let line = row as i32 - display_offset as i32;
        (Point::new(alacritty_terminal::index::Line(line), alacritty_terminal::index::Column(col)), x.fract() >= 0.5)
    }
}

struct Run {
    pos: Pos2,
    row: i32,
    next_col: usize,
    color: Rgb,
    text: String,
}

pub fn draw_pane(painter: &Painter, rect: Rect, pane: &Pane, m: &Metrics, pal: &Palette, focused: bool) {
    let term = pane.term.lock();
    let content = term.renderable_content();
    let colors = content.colors;
    let default_bg = pal.slot(colors, NamedColor::Background as usize);
    painter.rect_filled(rect, 0.0, c32(default_bg));

    let origin = rect.min + vec2(PAD, PAD);
    let offset = content.display_offset as i32;
    let rows = pane.size.rows as i32;
    let selection = content.selection;
    let cursor = content.cursor;
    let mut run: Option<Run> = None;

    let flush = |run: &mut Option<Run>| {
        if let Some(r) = run.take() {
            let text = r.text.trim_end();
            if !text.is_empty() {
                painter.text(r.pos, Align2::LEFT_TOP, text, m.font.clone(), c32(r.color));
            }
        }
    };

    for cell in content.display_iter {
        let row = cell.point.line.0 + offset;
        if row < 0 || row >= rows {
            continue;
        }
        let col = cell.point.column.0;
        let flags = cell.flags;
        if flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        let mut fg = pal.resolve(cell.fg, colors, flags.contains(Flags::BOLD));
        let mut bg = pal.resolve(cell.bg, colors, false);
        if flags.contains(Flags::DIM) {
            fg = Rgb { r: fg.r / 3 * 2, g: fg.g / 3 * 2, b: fg.b / 3 * 2 };
        }
        if flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        let pos = origin + vec2(col as f32 * m.cw, row as f32 * m.ch);
        let width = if flags.contains(Flags::WIDE_CHAR) { 2.0 * m.cw } else { m.cw };
        let cell_rect = Rect::from_min_size(pos, vec2(width, m.ch));

        let selected = selection.is_some_and(|s| s.contains(cell.point));
        if selected {
            painter.rect_filled(cell_rect, 0.0, SELECTION_BG);
        } else if bg != default_bg {
            painter.rect_filled(cell_rect, 0.0, c32(bg));
        }

        if flags.intersects(Flags::ALL_UNDERLINES) {
            let y = pos.y + m.ch - 1.5;
            painter.line_segment([pos2(pos.x, y), pos2(pos.x + width, y)], Stroke::new(1.0, c32(fg)));
        }
        if flags.contains(Flags::STRIKEOUT) {
            let y = pos.y + m.ch / 2.0;
            painter.line_segment([pos2(pos.x, y), pos2(pos.x + width, y)], Stroke::new(1.0, c32(fg)));
        }

        let c = cell.c;
        if flags.contains(Flags::HIDDEN) {
            flush(&mut run);
            continue;
        }
        let simple = c.is_ascii() && !flags.contains(Flags::WIDE_CHAR) && cell.zerowidth().is_none();
        if simple {
            let extends = run.as_ref().is_some_and(|r| r.row == row && r.next_col == col && r.color == fg);
            if extends {
                let r = run.as_mut().unwrap();
                r.text.push(c);
                r.next_col += 1;
            } else if c != ' ' {
                flush(&mut run);
                run = Some(Run { pos, row, next_col: col + 1, color: fg, text: c.to_string() });
            }
        } else {
            flush(&mut run);
            let mut s = c.to_string();
            if let Some(extra) = cell.zerowidth() {
                s.extend(extra);
            }
            painter.text(pos, Align2::LEFT_TOP, s, m.font.clone(), c32(fg));
        }
    }
    flush(&mut run);

    // Cursor (only when viewing the live screen).
    let crow = cursor.point.line.0 + offset;
    if cursor.shape != CursorShape::Hidden && crow >= 0 && crow < rows {
        let pos = origin + vec2(cursor.point.column.0 as f32 * m.cw, crow as f32 * m.ch);
        let cell = &term.grid()[cursor.point];
        let width = if cell.flags.contains(Flags::WIDE_CHAR) { 2.0 * m.cw } else { m.cw };
        let r = Rect::from_min_size(pos, vec2(width, m.ch));
        let color = c32(pal.slot(colors, NamedColor::Cursor as usize));
        match (focused, cursor.shape) {
            (false, _) | (_, CursorShape::HollowBlock) => {
                painter.rect_stroke(r.shrink(0.5), 0.0, Stroke::new(1.0, color), StrokeKind::Inside);
            }
            (true, CursorShape::Block) => {
                painter.rect_filled(r, 0.0, color);
                if cell.c != ' ' && cell.c != '\0' {
                    painter.text(pos, Align2::LEFT_TOP, cell.c.to_string(), m.font.clone(), c32(default_bg));
                }
            }
            (true, CursorShape::Beam) => {
                painter.rect_filled(Rect::from_min_size(pos, vec2(2.0, m.ch)), 0.0, color);
            }
            (true, CursorShape::Underline) => {
                painter.rect_filled(Rect::from_min_size(pos + vec2(0.0, m.ch - 2.0), vec2(width, 2.0)), 0.0, color);
            }
            (true, CursorShape::Hidden) => {}
        }
    }
}
