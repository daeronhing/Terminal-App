//! The window: tab bar, split panes, hotkeys, and event plumbing.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, Sender, channel};

use alacritty_terminal::event::Event as TermEvent;
use alacritty_terminal::grid::Scroll;
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::index::Side;
use alacritty_terminal::term::TermMode;
use egui::{Color32, Event, Key, Modifiers, Rect, Sense, Stroke, StrokeKind};

use crate::colors::arr32;
use crate::config::Config;
use crate::fonts::{self, FontInfo};
use crate::input::key_bytes;
use crate::keybinds::{Action, Chord, Keybinds};
use crate::layout::{Axis, Dir, PaneId, neighbor};
use crate::pane::{Pane, SpawnArgs};
use crate::render::{Metrics, draw_pane};
use crate::tabs::{Tab, Tabs};

const GAP: f32 = 4.0;
const ACCENT: Color32 = Color32::from_rgb(0x4a, 0x9e, 0xff);
const RESIZE_STEP: f32 = 0.05;
const SSH_GREEN: Color32 = Color32::from_rgb(0x3f, 0xb9, 0x50);
const SSH_AMBER: Color32 = Color32::from_rgb(0xd2, 0x99, 0x22);
const SSH_RED: Color32 = Color32::from_rgb(0xf8, 0x51, 0x49);

fn ssh_color(state: &crate::ssh_status::State) -> Color32 {
    use crate::ssh_status::State::*;
    match state {
        Connected { stalled: None, .. } => SSH_GREEN,
        Connected { .. } | Connecting | Reconnecting { .. } => SSH_AMBER,
        Lost { .. } | Failed { .. } => SSH_RED,
    }
}

fn hms(d: std::time::Duration) -> String {
    let s = d.as_secs();
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

/// Draws a pane's SSH status badge in its top-right corner. Returns true if
/// "Stop reconnecting" was clicked.
fn ssh_badge(
    ui: &mut egui::Ui,
    painter: &egui::Painter,
    pane: Rect,
    session: &crate::ssh_status::Session,
    pal: &crate::colors::Palette,
) -> bool {
    use crate::ssh_status::State::*;
    let color = ssh_color(&session.state);
    let now = std::time::Instant::now();
    let detail = match &session.state {
        Connecting => "Connecting…".to_owned(),
        Connected { stalled: Some(at), .. } => format!("Not responding · {}s", (now - *at).as_secs() + 1),
        Connected { since, latency, .. } => {
            let speed = match latency {
                Some(0) => " · <1 ms".to_owned(),
                Some(ms) => format!(" · {ms} ms"),
                None => String::new(),
            };
            format!("Connected · {}{speed}", hms(now - *since))
        }
        Reconnecting { attempt } => format!("Reconnecting… (attempt {attempt})"),
        Lost { attempt, retry_at } => format!(
            "Connection lost · reconnecting in {}s (attempt {attempt})",
            retry_at.saturating_duration_since(now).as_secs() + 1
        ),
        Failed { .. } => "Couldn't connect".to_owned(),
    };
    let reconnecting = matches!(session.state, Lost { .. } | Reconnecting { .. });
    let font = egui::FontId::proportional(13.0);
    let text = format!("SSH  {}  ·  {detail}", session.dest);
    let galley = painter.layout_no_wrap(text, font, arr32(pal.foreground));
    let button_w = if reconnecting { 122.0 } else { 0.0 };
    let size = egui::vec2(galley.size().x + 34.0 + button_w, 24.0);
    let badge = Rect::from_min_size(egui::pos2(pane.right() - size.x - 8.0, pane.top() + 6.0), size);
    if badge.left() < pane.left() + 8.0 {
        return false; // pane too narrow; the tab's dot still shows the state
    }
    let bg = arr32(pal.background);
    painter.rect_filled(badge, 6.0, bg.gamma_multiply(0.92));
    painter.rect_filled(badge, 6.0, color.gamma_multiply(0.16));
    painter.rect_stroke(badge, 6.0, Stroke::new(1.0, color.gamma_multiply(0.8)), StrokeKind::Inside);
    painter.circle_filled(egui::pos2(badge.left() + 13.0, badge.center().y), 4.0, color);
    painter.galley(egui::pos2(badge.left() + 24.0, badge.center().y - galley.size().y / 2.0), galley, Color32::WHITE);
    if reconnecting {
        let button = Rect::from_min_size(egui::pos2(badge.right() - button_w - 3.0, badge.top() + 3.0), egui::vec2(button_w, size.y - 6.0));
        return ui.put(button, egui::Button::new("Stop reconnecting").small()).clicked();
    }
    false
}

pub struct App {
    /// Settings as saved to config.toml (edited live by the Settings window).
    pub(crate) cfg: Config,
    shell: (String, Vec<String>),
    /// Folder new panes start in (from `--dir`), else the home folder.
    start_dir: Option<std::path::PathBuf>,
    tabs: Tabs,
    panes: HashMap<PaneId, Pane>,
    next_id: PaneId,
    tx: Sender<(PaneId, TermEvent)>,
    rx: Receiver<(PaneId, TermEvent)>,
    pub(crate) ctx: egui::Context,
    /// Current font size (Ctrl+=/- change it temporarily; Settings changes cfg.font_size too).
    pub(crate) font_size: f32,
    /// Keyboard events taken from egui before it can use them (Tab focus etc).
    pending: Vec<Event>,
    swallow_text: bool,
    last_mods: Modifiers,
    clipboard: Option<arboard::Clipboard>,
    rects: Vec<(PaneId, Rect)>,
    error: Option<String>,

    pub(crate) keybinds: Keybinds,
    /// The action waiting for a new key chord in the Keybindings window.
    pub(crate) capturing: Option<Action>,
    pub(crate) show_settings: bool,
    pub(crate) show_keybindings: bool,
    pub(crate) show_about: bool,
    pub(crate) fonts: Option<Vec<FontInfo>>,
    pub(crate) fonts_rx: Option<Receiver<Vec<FontInfo>>>,
    pub(crate) mono_only: bool,
    /// Config changed and should be written to disk.
    pub(crate) dirty: bool,
    pub(crate) status: Option<String>,
    /// Tab being renamed and the text typed so far.
    renaming: Option<(usize, String)>,
    /// Title-bar colours last sent to Windows.
    titlebar: Option<([u8; 3], [u8; 3])>,
    /// Console sessions Windows hands to rterm (default terminal).
    handoffs: Receiver<crate::handoff::Session>,
    /// Started by COM just to receive a hand-off: give up if none arrives.
    waiting_for_handoff: Option<std::time::Instant>,
    pub(crate) default_terminal: bool,
    /// SSH status channel name (RTERM_IPC) and its updates.
    ssh_ipc: String,
    ssh_rx: Receiver<crate::ssh_status::Update>,
    /// `cfg.ssh_sounds`, shared with the status thread that plays them.
    pub(crate) ssh_sounds: Arc<AtomicBool>,
    /// SSH sessions running in panes, as reported by the ssh helper.
    ssh: HashMap<PaneId, crate::ssh_status::Session>,
    /// Folder with the ssh helper as ssh.exe, put first on each tab's PATH.
    shim: Option<std::path::PathBuf>,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        cfg: Config,
        start_dir: Option<std::path::PathBuf>,
        embedding: bool,
        handoffs: Receiver<crate::handoff::Session>,
    ) -> Self {
        let ctx = cc.egui_ctx.clone();
        let _ = crate::handoff::UI.set(ctx.clone());
        let mut error = None;
        if let Err(e) = fonts::install(&ctx, cfg.font_file().as_deref()) {
            error = Some(format!("Font: {e}"));
        }
        ctx.set_theme(egui::Theme::Dark);
        let (tx, rx) = channel();
        let ssh_sounds = Arc::new(AtomicBool::new(cfg.ssh_sounds));
        let (ssh_ipc, ssh_rx) = crate::ssh_status::serve(ctx.clone(), ssh_sounds.clone());
        let shell = cfg.shell_command();
        let keybinds = Keybinds::from_config(&cfg.keybindings);
        let mut app = Self {
            font_size: cfg.font_size,
            cfg,
            shell,
            start_dir,
            tabs: Tabs::new(),
            panes: HashMap::new(),
            next_id: 1,
            tx,
            rx,

            ctx,
            pending: Vec::new(),
            swallow_text: false,
            last_mods: Modifiers::NONE,
            clipboard: arboard::Clipboard::new().ok(),
            rects: Vec::new(),
            error,
            keybinds,
            capturing: None,
            show_settings: false,
            show_keybindings: false,
            show_about: false,
            fonts: None,
            fonts_rx: None,
            mono_only: true,
            dirty: false,
            status: None,
            renaming: None,
            titlebar: None,
            handoffs,
            waiting_for_handoff: embedding.then(std::time::Instant::now),
            default_terminal: crate::handoff::is_default(),
            ssh_ipc,
            ssh_rx,
            ssh_sounds,
            ssh: HashMap::new(),
            shim: crate::ssh_status::shim_dir(),
        };
        if !embedding {
            app.new_tab();
        }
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
            cwd: self.start_dir.clone(),
            env: crate::ssh_status::env(&self.ssh_ipc, id, self.shim.as_deref()),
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

    /// Applies status reports from the ssh helper.
    fn take_ssh_updates(&mut self) {
        use crate::ssh_status::{Change, Session, State};
        while let Ok(u) = self.ssh_rx.try_recv() {
            if !self.panes.contains_key(&u.pane) {
                continue;
            }
            match u.change {
                Change::State(state) => {
                    // A full-screen remote program (vim, htop) died with the link: leave its screen.
                    if matches!(state, State::Lost { .. }) {
                        if let Some(pane) = self.panes.get(&u.pane) {
                            let mut term = pane.term.lock();
                            if term.mode().contains(TermMode::ALT_SCREEN) {
                                let mut parser: alacritty_terminal::vte::ansi::Processor = Default::default();
                                parser.advance(&mut *term, b"\x1b[?1049l");
                            }
                        }
                    }
                    self.ssh.insert(u.pane, Session { dest: u.dest, state });
                }
                Change::Ended => {
                    self.ssh.remove(&u.pane);
                }
                link => {
                    if let Some(session) = self.ssh.get_mut(&u.pane) {
                        session.link_update(&link);
                    }
                }
            }
        }
        // A failed attempt stays on screen for a few seconds.
        self.ssh.retain(|_, s| !matches!(s.state, State::Failed { at } if at.elapsed().as_secs() >= 8));
        if !self.ssh.is_empty() {
            // Keep the timers and countdowns ticking.
            self.ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    /// Status colour for a tab's SSH session (its focused pane first).
    fn tab_ssh_color(&self, tab: &Tab) -> Option<Color32> {
        let s = self.ssh.get(&tab.focused).or_else(|| tab.root.leaves().iter().find_map(|p| self.ssh.get(p)))?;
        Some(ssh_color(&s.state))
    }

    /// Opens each console session Windows handed over as a new tab.
    fn take_handoffs(&mut self) {
        while let Ok(session) = self.handoffs.try_recv() {
            let id = self.next_id;
            self.next_id += 1;
            let pane = Pane::from_handoff(id, session, self.cfg.scrollback, self.ctx.clone(), self.tx.clone());
            self.panes.insert(id, pane);
            self.tabs.push(Tab::new(id));
            self.waiting_for_handoff = None;
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            self.ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if let Some(t) = self.waiting_for_handoff {
            if t.elapsed() > std::time::Duration::from_secs(10) && self.tabs.list.is_empty() {
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                self.ctx.request_repaint_after(std::time::Duration::from_millis(250));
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
        self.ssh.remove(&id);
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
        match self.keybinds.find(key, m) {
            Some(action) => {
                self.run(action);
                true
            }
            None => false,
        }
    }

    pub(crate) fn run(&mut self, action: Action) {
        use Action::*;
        match action {
            NewTab => self.new_tab(),
            ClosePane => {
                if let Some(id) = self.focused() {
                    self.close_pane(id);
                }
            }
            NextTab => self.tabs.next(),
            RenameTab => self.start_rename(self.tabs.active),
            PrevTab => self.tabs.prev(),
            GotoTab(n) => self.tabs.goto(n as usize - 1),
            SplitRight => self.split(Axis::Horizontal),
            SplitDown => self.split(Axis::Vertical),
            FocusLeft => self.move_focus(Dir::Left),
            FocusRight => self.move_focus(Dir::Right),
            FocusUp => self.move_focus(Dir::Up),
            FocusDown => self.move_focus(Dir::Down),
            ResizeLeft => self.resize_focused(Dir::Left),
            ResizeRight => self.resize_focused(Dir::Right),
            ResizeUp => self.resize_focused(Dir::Up),
            ResizeDown => self.resize_focused(Dir::Down),
            Copy => self.copy_selection(),
            Paste => self.paste_clipboard(),
            ScrollPageUp | ScrollPageDown => {
                if let Some(p) = self.focused_pane() {
                    let rows = p.size.rows as i32;
                    let delta = if action == ScrollPageUp { rows } else { -rows };
                    p.term.lock().scroll_display(Scroll::Delta(delta));
                }
            }
            FontBigger => self.set_font_size(self.font_size + 1.0),
            FontSmaller => self.set_font_size(self.font_size - 1.0),
            FontReset => self.set_font_size(self.cfg.font_size),
            OpenSettings => {
                self.status = None;
                self.show_settings = true;
            }
            OpenKeybindings => {
                self.status = None;
                self.show_keybindings = true;
            }
        }
    }

    fn start_rename(&mut self, i: usize) {
        if let Some(tab) = self.tabs.list.get(i) {
            let current = tab.name.clone().unwrap_or_else(|| self.auto_title(tab));
            self.renaming = Some((i, current));
        }
    }

    fn move_focus(&mut self, dir: Dir) {
        let rects = self.rects.clone();
        if let Some(tab) = self.tabs.active_mut() {
            if let Some(n) = neighbor(&rects, tab.focused, dir) {
                tab.focused = n;
            }
        }
    }

    fn resize_focused(&mut self, dir: Dir) {
        if let Some(tab) = self.tabs.active_mut() {
            tab.root.resize(tab.focused, dir, RESIZE_STEP);
        }
    }

    /// Shortcut text for menus.
    pub(crate) fn shortcut(&self, a: Action) -> String {
        self.keybinds.get(a).map(|c| c.to_string()).unwrap_or_default()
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
                    if let Some(action) = self.capturing {
                        if Chord::is_modifier_key(key) {
                            continue;
                        }
                        self.swallow_text = true;
                        self.capturing = None;
                        if key == Key::Escape && !modifiers.any() {
                            continue;
                        }
                        let chord = Chord::from_event(physical_key.unwrap_or(key), modifiers);
                        self.bind(action, Some(chord));
                        continue;
                    }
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
                Event::Copy | Event::Cut | Event::Paste(_) if self.capturing.is_some() => {
                    // Ctrl+C / Ctrl+X / Ctrl+V while choosing a shortcut.
                    let key = match event {
                        Event::Copy => Key::C,
                        Event::Cut => Key::X,
                        _ => Key::V,
                    };
                    let action = self.capturing.take().unwrap();
                    self.bind(action, Some(Chord::new(key, true, false, false)));
                }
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
                        let rgb = self.cfg.palette.slot(p.term.lock().colors(), i);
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

    /// The shell's own title for a tab (last path component of its focused pane's title).
    fn auto_title(&self, tab: &Tab) -> String {
        let t = self.panes.get(&tab.focused).map(|p| p.title.as_str()).unwrap_or("shell");
        t.rsplit(['\\', '/']).next().unwrap_or(t).to_owned()
    }

    fn tab_title(&self, tab: &Tab) -> String {
        let t = tab.name.clone().unwrap_or_else(|| self.auto_title(tab));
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
        let mut rename = None;
        let mut reset_name = None;
        let mut commit = None;
        let mut cancel = false;
        ui.horizontal(|ui| {
            for (i, tab) in self.tabs.list.iter().enumerate() {
                if let Some((ri, text)) = self.renaming.as_mut().filter(|(ri, _)| *ri == i) {
                    let id = ui.make_persistent_id(("rename", *ri));
                    let edit = ui.add(egui::TextEdit::singleline(text).id(id).desired_width(160.0));
                    if !edit.has_focus() && !edit.lost_focus() {
                        edit.request_focus();
                    }
                    if ui.input(|inp| inp.key_pressed(Key::Escape)) {
                        cancel = true;
                    } else if edit.lost_focus() {
                        commit = Some((i, text.trim().to_owned()));
                    }
                } else {
                    let title = self.tab_title(tab);
                    let text: egui::WidgetText = match self.tab_ssh_color(tab) {
                        Some(color) => {
                            let font = egui::TextStyle::Button.resolve(ui.style());
                            let mut job = egui::text::LayoutJob::default();
                            job.append("● ", 0.0, egui::TextFormat::simple(font.clone(), color));
                            job.append(&format!("{title} "), 0.0, egui::TextFormat::simple(font, ui.visuals().text_color()));
                            job.into()
                        }
                        None => format!(" {title} ").into(),
                    };
                    let label = ui
                        .selectable_label(i == self.tabs.active, text)
                        .on_hover_text("Double-click to rename");
                    if label.double_clicked() {
                        rename = Some(i);
                    } else if label.clicked() {
                        switch = Some(i);
                    }
                    label.context_menu(|ui| {
                        if ui.button("Rename tab…").clicked() {
                            rename = Some(i);
                        }
                        if tab.name.is_some() && ui.button("Use automatic name").clicked() {
                            reset_name = Some(i);
                        }
                        ui.separator();
                        if ui.button("Close tab").clicked() {
                            close = Some(i);
                        }
                    });
                }
                if ui.small_button("×").on_hover_text("Close tab (Ctrl+Shift+W closes pane)").clicked() {
                    close = Some(i);
                }
                ui.separator();
            }
            if ui.button("+").on_hover_text("New tab (Ctrl+Shift+T)").clicked() {
                add = true;
            }
        });
        if let Some(i) = switch {
            self.tabs.goto(i);
        }
        if cancel {
            self.renaming = None;
        } else if let Some((i, name)) = commit {
            self.renaming = None;
            if let Some(tab) = self.tabs.list.get_mut(i) {
                // An empty name goes back to the shell's own title.
                tab.name = (!name.is_empty()).then_some(name);
            }
        }
        if let Some(i) = reset_name {
            if let Some(tab) = self.tabs.list.get_mut(i) {
                tab.name = None;
            }
        }
        if let Some(i) = rename {
            self.tabs.goto(i);
            self.start_rename(i);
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
        // Cheap; recomputed every frame so font family/size changes apply at once.
        let m = Metrics::new(&ctx, self.font_size);
        let area = ui.available_rect_before_wrap();
        let painter = ui.painter().clone();
        painter.rect_filled(area, 0.0, divider_color(self.cfg.palette.background));

        let Some(tab) = self.tabs.active() else { return };
        let focused = tab.focused;
        self.rects = tab.root.rects(area, GAP);
        let ppp = ctx.pixels_per_point();
        let multi = self.rects.len() > 1;
        let mut new_focus = None;
        let mut menu_action = None;
        let (scroll, pointer) = ui.input(|i| (i.smooth_scroll_delta.y, i.pointer.hover_pos()));

        for (id, full) in self.rects.clone() {
            let Some(pane) = self.panes.get_mut(&id) else { continue };
            // An SSH session gets a status badge in the pane's corner. It floats over the
            // text rather than taking a row: resizing the console repaints and duplicates output.
            let ssh = self.ssh.get(&id).cloned();
            let rect = full;
            pane.resize(m.grid_size(rect), m.cell_px(ppp));

            // Mouse: focus, selection, copy/paste, scrolling.
            let resp = ui.interact(rect, ui.make_persistent_id(("pane", id)), Sense::click_and_drag());
            let display_offset = pane.term.lock().grid().display_offset();
            if resp.clicked() || resp.drag_started() || resp.secondary_clicked() {
                new_focus = Some(id);
            }
            if resp.drag_started() {
                // egui reports a drag only once the mouse has moved a few pixels, so start
                // from where the button went down, then extend to where the mouse is now.
                let now = resp.interact_pointer_pos();
                if let (Some(from), Some(to)) = (ui.input(|i| i.pointer.press_origin()).or(now), now) {
                    let at = |pos| {
                        let (pt, right) = m.point_at(rect, pos, pane.size, display_offset);
                        (pt, if right { Side::Right } else { Side::Left })
                    };
                    let ((start, start_side), (end, end_side)) = (at(from), at(to));
                    let mut sel = Selection::new(SelectionType::Simple, start, start_side);
                    sel.update(end, end_side);
                    pane.term.lock().selection = Some(sel);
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
            // Right-click opens a menu; it never pastes on its own.
            let has_selection = pane.term.lock().selection.as_ref().is_some_and(|s| !s.is_empty());
            resp.context_menu(|ui| {
                let mut item = |ui: &mut egui::Ui, label: &str, action: Action, enabled: bool| {
                    let shortcut = self.keybinds.get(action).map(|c| c.to_string()).unwrap_or_default();
                    if ui.add_enabled(enabled, egui::Button::new(label).shortcut_text(shortcut)).clicked() {
                        menu_action = Some(action);
                    }
                };
                item(ui, "Copy", Action::Copy, has_selection);
                item(ui, "Paste", Action::Paste, true);
                ui.separator();
                item(ui, "Split side by side", Action::SplitRight, true);
                item(ui, "Split top / bottom", Action::SplitDown, true);
                ui.separator();
                item(ui, "Rename tab…", Action::RenameTab, true);
                item(ui, "Close pane", Action::ClosePane, true);
            });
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

            draw_pane(&painter, rect, pane, &m, &self.cfg.palette, id == focused);
            if let Some(session) = &ssh {
                if ssh_badge(ui, &painter, rect, session, &self.cfg.palette) {
                    // Same as pressing Ctrl+C: the helper stops reconnecting.
                    pane.write_input(b"\x03".to_vec());
                    new_focus = Some(id);
                }
            }
            if multi {
                let color = if id == focused { ACCENT } else { Color32::from_gray(0x40) };
                painter.rect_stroke(full, 0.0, Stroke::new(1.0, color), StrokeKind::Outside);
            }
        }
        if let (Some(id), Some(tab)) = (new_focus, self.tabs.active_mut()) {
            tab.focused = id;
        }
        if let Some(action) = menu_action {
            self.run(action);
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // Keep keyboard input away from egui so Tab, arrows, etc. reach the shell,
        // unless an egui text field (e.g. a colour's hex box) is being typed in.
        if self.capturing.is_none() && ctx.text_edit_focused() {
            return;
        }
        raw.events.retain(|e| {
            let ours = matches!(e, Event::Key { .. } | Event::Text(_) | Event::Copy | Event::Cut | Event::Paste(_));
            if ours {
                self.pending.push(e.clone());
            }
            !ours
        });
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        arr32(self.cfg.palette.background).to_normalized_gamma_f32()
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let colors = (self.cfg.palette.background, self.cfg.palette.foreground);
        if self.titlebar != Some(colors) {
            crate::titlebar::apply(frame, colors.0, colors.1);
            self.titlebar = Some(colors);
        }

        self.take_handoffs();
        self.take_ssh_updates();
        self.handle_term_events();
        self.handle_keyboard();
        self.handle_term_events();

        egui::Panel::top("menu").show(ui, |ui| self.menu_bar(ui));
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

        let ctx = ui.ctx().clone();
        self.settings_window(&ctx);
        self.keybindings_window(&ctx);
        self.about_window(&ctx);
        self.autosave(&ctx);
    }
}

/// Colour of the gaps between panes: a little lighter (or darker) than the background.
fn divider_color(bg: [u8; 3]) -> Color32 {
    let lum = (bg[0] as u32 * 3 + bg[1] as u32 * 6 + bg[2] as u32) / 10;
    let shift = |v: u8| if lum < 128 { v.saturating_add(0x22) } else { v.saturating_sub(0x22) };
    Color32::from_rgb(shift(bg[0]), shift(bg[1]), shift(bg[2]))
}
