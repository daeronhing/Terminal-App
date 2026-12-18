//! The window: tab bar, split panes, hotkeys, and event plumbing.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};

use alacritty_terminal::event::Event as TermEvent;
use alacritty_terminal::grid::Scroll;
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::index::Side;
use alacritty_terminal::term::TermMode;
use egui::{Color32, Event, Key, Modifiers, Rect, Sense, Stroke, StrokeKind};

use crate::colors::{BACKGROUND, c32, slot};
use crate::config::Config;
use crate::input::key_bytes;
use crate::layout::{Axis, Dir, PaneId, neighbor};
use crate::pane::{Pane, SpawnArgs};
use crate::render::{Metrics, draw_pane};
use crate::tabs::{Tab, Tabs};

const GAP: f32 = 4.0;
const ACCENT: Color32 = Color32::from_rgb(0x4a, 0x9e, 0xff);
const RESIZE_STEP: f32 = 0.05;

pub struct App {
    cfg: Config,
    shell: (String, Vec<String>),
    tabs: Tabs,
    panes: HashMap<PaneId, Pane>,
    next_id: PaneId,
    tx: Sender<(PaneId, TermEvent)>,
    rx: Receiver<(PaneId, TermEvent)>,
    ctx: egui::Context,
    font_size: f32,
    metrics: Option<(f32, Metrics)>,
    /// Keyboard events taken from egui before it can use them (Tab focus etc).
    pending: Vec<Event>,
    swallow_text: bool,
    last_mods: Modifiers,
    clipboard: Option<arboard::Clipboard>,
    rects: Vec<(PaneId, Rect)>,
    error: Option<String>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, cfg: Config) -> Self {
        let ctx = cc.egui_ctx.clone();
        install_font(&ctx, &cfg);
        ctx.set_visuals(egui::Visuals::dark());
        let (tx, rx) = channel();
        let shell = cfg.shell_command();
        let mut app = Self {
            font_size: cfg.font_size,
            cfg,
            shell,
            tabs: Tabs::new(),
            panes: HashMap::new(),
            next_id: 1,
            tx,
            rx,
            ctx,
            metrics: None,
            pending: Vec::new(),
            swallow_text: false,
            last_mods: Modifiers::NONE,
            clipboard: arboard::Clipboard::new().ok(),
            rects: Vec::new(),
            error: None,
        };
        app.new_tab();
        app
    }

    fn spawn_pane(&mut self) -> Option<PaneId> {
        let id = self.next_id;
        self.next_id += 1;
        let args = SpawnArgs {
            id,
            program: &self.shell.0,
            args: &self.shell.1,
            scrollback: self.cfg.scrollback,
            ctx: self.ctx.clone(),
            tx: self.tx.clone(),
        };
        match Pane::spawn(args) {
            Ok(p) => {
                self.panes.insert(id, p);
                Some(id)
            }
            Err(e) => {
                self.error = Some(format!("Failed to start {}: {e}", self.shell.0));
                None
            }
        }
    }

    fn new_tab(&mut self) {
        if let Some(id) = self.spawn_pane() {
            self.tabs.push(Tab::new(id));
        }
    }

    fn split(&mut self, axis: Axis) {
        if self.tabs.active().is_none() {
            return;
        }
        if let Some(id) = self.spawn_pane() {
            self.tabs.active_mut().unwrap().split(axis, id);
        }
    }

    fn close_pane(&mut self, id: PaneId) {
        self.panes.remove(&id);
        self.tabs.remove_pane(id);
        if self.tabs.list.is_empty() {
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn close_tab(&mut self, i: usize) {
        for id in self.tabs.all_panes(i) {
            self.close_pane(id);
        }
    }

    fn focused(&self) -> Option<PaneId> {
        self.tabs.active().map(|t| t.focused)
    }

    fn focused_pane(&self) -> Option<&Pane> {
        self.focused().and_then(|id| self.panes.get(&id))
    }

    fn copy_selection(&mut self) {
        let text = self.focused_pane().and_then(|p| p.term.lock().selection_to_string());
        if let (Some(text), Some(cb)) = (text, self.clipboard.as_mut()) {
            let _ = cb.set_text(text);
        }
    }

    fn paste_clipboard(&mut self) {
        let text = self.clipboard.as_mut().and_then(|cb| cb.get_text().ok());
        if let (Some(text), Some(p)) = (text, self.focused_pane()) {
            p.paste(&text);
        }
    }

    fn set_font_size(&mut self, size: f32) {
        self.font_size = size.clamp(6.0, 48.0);
    }

    /// Returns true if the key was an app hotkey.
    fn hotkey(&mut self, key: Key, m: Modifiers) -> bool {
        let ctrl = m.ctrl && !m.alt;
        match key {
            // Tabs
            Key::T if ctrl && m.shift => self.new_tab(),
            Key::W if ctrl && m.shift => {
                if let Some(id) = self.focused() {
                    self.close_pane(id);
                }
            }
            Key::Tab if ctrl && m.shift => self.tabs.prev(),
            Key::Tab if ctrl => self.tabs.next(),
            Key::Num1 | Key::Num2 | Key::Num3 | Key::Num4 | Key::Num5 | Key::Num6 | Key::Num7 | Key::Num8
            | Key::Num9
                if m.ctrl && m.alt && !m.shift =>
            {
                let n = key.name().parse::<usize>().unwrap_or(1);
                self.tabs.goto(n - 1);
            }
            // Splits
            Key::Equals | Key::Plus if m.alt && m.shift && !m.ctrl => self.split(Axis::Horizontal),
            Key::Minus if m.alt && m.shift && !m.ctrl => self.split(Axis::Vertical),
            // Pane focus / resize
            Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown if m.alt && !m.ctrl => {
                let dir = match key {
                    Key::ArrowLeft => Dir::Left,
                    Key::ArrowRight => Dir::Right,
                    Key::ArrowUp => Dir::Up,
                    _ => Dir::Down,
                };
                let rects = self.rects.clone();
                if let Some(tab) = self.tabs.active_mut() {
                    if m.shift {
                        tab.root.resize(tab.focused, dir, RESIZE_STEP);
                    } else if let Some(n) = neighbor(&rects, tab.focused, dir) {
                        tab.focused = n;
                    }
                }
            }
            // Clipboard
            Key::C if ctrl && m.shift => self.copy_selection(),
            Key::V if ctrl && m.shift => self.paste_clipboard(),
            // Scrollback
            Key::PageUp | Key::PageDown if m.shift && !m.ctrl && !m.alt => {
                if let Some(p) = self.focused_pane() {
                    let rows = p.size.rows as i32;
                    let delta = if key == Key::PageUp { rows } else { -rows };
                    p.term.lock().scroll_display(Scroll::Delta(delta));
                }
            }
            // Font size
            Key::Equals | Key::Plus if ctrl && !m.shift => self.set_font_size(self.font_size + 1.0),
            Key::Minus if ctrl && !m.shift => self.set_font_size(self.font_size - 1.0),
            Key::Num0 if ctrl && !m.shift => self.set_font_size(self.cfg.font_size),
            _ => return false,
        }
        true
    }

    fn handle_keyboard(&mut self) {
        for event in std::mem::take(&mut self.pending) {
            match event {
                Event::Key { key, physical_key, pressed: true, modifiers, .. } => {
                    if std::env::var_os("RTERM_DEBUG").is_some() {
                        eprintln!("key {key:?} physical {physical_key:?} mods {modifiers:?}");
                    }
                    self.last_mods = modifiers;
                    self.swallow_text = false;
                    // Try the logical key, then the physical one, so Shift (e.g. '-' vs '_')
                    // or the keyboard layout doesn't change which shortcut fires.
                    let handled = self.hotkey(key, modifiers)
                        || physical_key.is_some_and(|p| p != key && self.hotkey(p, modifiers));
                    if handled {
                        self.swallow_text = true;
                        continue;
                    }
                    let Some(pane) = self.focused_pane() else { continue };
                    let app_cursor = pane.term.lock().mode().contains(TermMode::APP_CURSOR);
                    if let Some(bytes) = key_bytes(key, modifiers, app_cursor) {
                        pane.write_input(bytes);
                        self.swallow_text = true;
                    }
                }
                Event::Text(text) => {
                    if std::env::var_os("RTERM_DEBUG").is_some() {
                        eprintln!("text {text:?} swallow {}", self.swallow_text);
                    }
                    if std::mem::take(&mut self.swallow_text) {
                        continue;
                    }
                    let Some(pane) = self.focused_pane() else { continue };
                    let mut bytes = Vec::new();
                    if self.last_mods.alt && !self.last_mods.ctrl {
                        bytes.push(0x1b);
                    }
                    bytes.extend_from_slice(text.as_bytes());
                    pane.write_input(bytes);
                }
                // egui-winit turns Ctrl+C / Ctrl+X / Ctrl+V into these; in a terminal
                // Ctrl+C and Ctrl+X are control characters and Ctrl+V pastes.
                Event::Copy => {
                    if let Some(p) = self.focused_pane() {
                        p.write_input(vec![0x03]);
                    }
                }
                Event::Cut => {
                    if let Some(p) = self.focused_pane() {
                        p.write_input(vec![0x18]);
                    }
                }
                Event::Paste(text) => {
                    if let Some(p) = self.focused_pane() {
                        p.paste(&text);
                    }
                }
                _ => {}
            }
        }
    }

    fn handle_term_events(&mut self) {
        while let Ok((id, event)) = self.rx.try_recv() {
            match event {
                TermEvent::Title(t) => {
                    if let Some(p) = self.panes.get_mut(&id) {
                        p.title = t;
                    }
                }
                TermEvent::PtyWrite(s) => {
                    if let Some(p) = self.panes.get(&id) {
                        p.write(s.into_bytes());
                    }
                }
                TermEvent::ClipboardStore(_, s) => {
                    if let Some(cb) = self.clipboard.as_mut() {
                        let _ = cb.set_text(s);
                    }
                }
                TermEvent::ClipboardLoad(_, format) => {
                    let text = self.clipboard.as_mut().and_then(|cb| cb.get_text().ok()).unwrap_or_default();
                    if let Some(p) = self.panes.get(&id) {
                        p.write(format(&text).into_bytes());
                    }
                }
                TermEvent::ColorRequest(i, format) => {
                    if let Some(p) = self.panes.get(&id) {
                        let rgb = slot(p.term.lock().colors(), i);
                        p.write(format(rgb).into_bytes());
                    }
                }
                TermEvent::TextAreaSizeRequest(format) => {
                    if let Some(p) = self.panes.get(&id) {
                        p.write(format(p.window_size()).into_bytes());
                    }
                }
                TermEvent::Exit | TermEvent::ChildExit(_) => {
                    if self.panes.contains_key(&id) {
                        self.close_pane(id);
                    }
                }
                _ => {}
            }
        }
    }

    fn tab_title(&self, tab: &Tab) -> String {
        let t = self.panes.get(&tab.focused).map(|p| p.title.as_str()).unwrap_or("shell");
        let t = t.rsplit(['\\', '/']).next().unwrap_or(t);
        let mut s: String = t.chars().take(24).collect();
        if t.chars().count() > 24 {
            s.push('…');
        }
        if tab.root.leaves().len() > 1 {
            s = format!("{s} [{}]", tab.root.leaves().len());
        }
        s
    }

    fn tab_bar(&mut self, ui: &mut egui::Ui) {
        let mut switch = None;
        let mut close = None;
        let mut add = false;
        ui.horizontal(|ui| {
            for (i, tab) in self.tabs.list.iter().enumerate() {
                let title = self.tab_title(tab);
                if ui.selectable_label(i == self.tabs.active, format!(" {title} ")).clicked() {
                    switch = Some(i);
                }
                if ui.small_button("×").on_hover_text("Close tab (Ctrl+Shift+W closes pane)").clicked() {
                    close = Some(i);
                }
                ui.separator();
            }
            if ui.button("+").on_hover_text("New tab (Ctrl+Shift+T)").clicked() {
                add = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak("Alt+Shift+= / Alt+Shift+-  split   ·   Alt+Arrows  focus");
            });
        });
        if let Some(i) = switch {
            self.tabs.goto(i);
        }
        if let Some(i) = close {
            self.close_tab(i);
        }
        if add {
            self.new_tab();
        }
    }

    fn panes_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if self.metrics.as_ref().is_none_or(|(s, _)| *s != self.font_size) {
            self.metrics = Some((self.font_size, Metrics::new(&ctx, self.font_size)));
        }
        let m = self.metrics.as_ref().unwrap().1.clone();
        let area = ui.available_rect_before_wrap();
        let painter = ui.painter().clone();
        painter.rect_filled(area, 0.0, Color32::from_gray(0x2a));

        let Some(tab) = self.tabs.active() else { return };
        let focused = tab.focused;
        self.rects = tab.root.rects(area, GAP);
        let ppp = ctx.pixels_per_point();
        let multi = self.rects.len() > 1;
        let mut new_focus = None;
        let (scroll, pointer) = ui.input(|i| (i.smooth_scroll_delta.y, i.pointer.hover_pos()));

        for (id, rect) in self.rects.clone() {
            let Some(pane) = self.panes.get_mut(&id) else { continue };
            pane.resize(m.grid_size(rect), m.cell_px(ppp));

            // Mouse: focus, selection, copy/paste, scrolling.
            let resp = ui.interact(rect, ui.make_persistent_id(("pane", id)), Sense::click_and_drag());
            let display_offset = pane.term.lock().grid().display_offset();
            if resp.clicked() || resp.drag_started() || resp.secondary_clicked() {
                new_focus = Some(id);
            }
            if resp.drag_started() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let (pt, right) = m.point_at(rect, pos, pane.size, display_offset);
                    let side = if right { Side::Right } else { Side::Left };
                    pane.term.lock().selection = Some(Selection::new(SelectionType::Simple, pt, side));
                }
            } else if resp.dragged() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let (pt, right) = m.point_at(rect, pos, pane.size, display_offset);
                    let side = if right { Side::Right } else { Side::Left };
                    if let Some(sel) = pane.term.lock().selection.as_mut() {
                        sel.update(pt, side);
                    }
                }
            } else if resp.double_clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let (pt, _) = m.point_at(rect, pos, pane.size, display_offset);
                    pane.term.lock().selection = Some(Selection::new(SelectionType::Semantic, pt, Side::Left));
                }
            } else if resp.clicked() {
                pane.term.lock().selection = None;
            }
            if resp.secondary_clicked() {
                // Windows Terminal style: right-click copies a selection, otherwise pastes.
                let text = {
                    let mut term = pane.term.lock();
                    let t = term.selection_to_string();
                    term.selection = None;
                    t
                };
                match text {
                    Some(t) if !t.is_empty() => {
                        if let Some(cb) = self.clipboard.as_mut() {
                            let _ = cb.set_text(t);
                        }
                    }
                    _ => {
                        if let Some(t) = self.clipboard.as_mut().and_then(|cb| cb.get_text().ok()) {
                            pane.paste(&t);
                        }
                    }
                }
            }
            if scroll != 0.0 && pointer.is_some_and(|p| rect.contains(p)) {
                let lines = (scroll / m.ch).round() as i32;
                if lines != 0 {
                    let mut term = pane.term.lock();
                    let mode = *term.mode();
                    if mode.contains(TermMode::ALT_SCREEN) && mode.contains(TermMode::ALTERNATE_SCROLL) {
                        drop(term);
                        let seq: &[u8] = if lines > 0 { b"\x1b[A" } else { b"\x1b[B" };
                        pane.write(seq.repeat(lines.unsigned_abs() as usize));
                    } else {
                        term.scroll_display(Scroll::Delta(lines));
                    }
                }
            }

            draw_pane(&painter, rect, pane, &m, id == focused);
            if multi {
                let color = if id == focused { ACCENT } else { Color32::from_gray(0x40) };
                painter.rect_stroke(rect, 0.0, Stroke::new(1.0, color), StrokeKind::Outside);
            }
        }
        if let (Some(id), Some(tab)) = (new_focus, self.tabs.active_mut()) {
            tab.focused = id;
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        // Keep keyboard input away from egui so Tab, arrows, etc. reach the shell.
        raw.events.retain(|e| {
            let ours = matches!(e, Event::Key { .. } | Event::Text(_) | Event::Copy | Event::Cut | Event::Paste(_));
            if ours {
                self.pending.push(e.clone());
            }
            !ours
        });
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        c32(BACKGROUND).to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.handle_term_events();
        self.handle_keyboard();
        self.handle_term_events();

        egui::Panel::top("tabs").show(ui, |ui| self.tab_bar(ui));
        if let Some(err) = self.error.clone() {
            egui::Panel::bottom("error").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(Color32::LIGHT_RED, err);
                    if ui.small_button("dismiss").clicked() {
                        self.error = None;
                    }
                });
            });
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| self.panes_ui(ui));

        let title = self.tabs.active().map(|t| self.tab_title(t)).unwrap_or_default();
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(format!("{title} — rterm")));
    }
}

fn install_font(ctx: &egui::Context, cfg: &Config) {
    let Some(path) = cfg.font_file() else { return };
    let Ok(bytes) = std::fs::read(&path) else { return };
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("term".to_owned(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
    if let Some(family) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
        family.insert(0, "term".to_owned());
    }
    ctx.set_fonts(fonts);
}
