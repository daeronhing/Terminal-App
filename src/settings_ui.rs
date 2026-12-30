//! Menu bar, Settings window and Keybindings window.

use egui::{Button, Color32, ComboBox, Context, Grid, RichText, ScrollArea, Slider, Window};

use crate::app::App;
use crate::colors::{ANSI_NAMES, arr32, presets};
use crate::config::{BUILTIN_FONT, Config};
use crate::fonts;
use crate::keybinds::{Action, Chord, Keybinds};

impl App {
    pub(crate) fn menu_bar(&mut self, ui: &mut egui::Ui) {
        let mut chosen = None;
        egui::MenuBar::new().ui(ui, |ui| {
            let mut item = |ui: &mut egui::Ui, label: &str, action: Action| {
                if ui.add(Button::new(label).shortcut_text(self.shortcut(action))).clicked() {
                    chosen = Some(action);
                }
            };
            ui.menu_button("File", |ui| {
                item(ui, "New tab", Action::NewTab);
                item(ui, "Close pane", Action::ClosePane);
                ui.separator();
                item(ui, "Settings…", Action::OpenSettings);
                item(ui, "Keybindings…", Action::OpenKeybindings);
                ui.separator();
                if ui.button("Exit").clicked() {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            ui.menu_button("Edit", |ui| {
                item(ui, "Copy", Action::Copy);
                item(ui, "Paste", Action::Paste);
            });
            ui.menu_button("View", |ui| {
                item(ui, "Split side by side", Action::SplitRight);
                item(ui, "Split top / bottom", Action::SplitDown);
                ui.separator();
                item(ui, "Next tab", Action::NextTab);
                item(ui, "Previous tab", Action::PrevTab);
                ui.separator();
                item(ui, "Bigger font", Action::FontBigger);
                item(ui, "Smaller font", Action::FontSmaller);
                item(ui, "Reset font size", Action::FontReset);
            });
            ui.menu_button("Keys", |ui| {
                ui.label(RichText::new("Current hotkeys").strong());
                Grid::new("menu_keys").striped(true).show(ui, |ui| {
                    for a in Action::all().into_iter().filter(|a| !matches!(a, Action::GotoTab(2..))) {
                        let label = if a == Action::GotoTab(1) { "Go to tab 1…9".to_string() } else { a.label() };
                        ui.label(label);
                        let mut text = self.shortcut(a);
                        if a == Action::GotoTab(1) && !text.is_empty() {
                            text = text.replace(&egui::Key::Num1.name().to_string(), "1…9");
                        }
                        ui.monospace(if text.is_empty() { "—".to_string() } else { text });
                        ui.end_row();
                    }
                });
                ui.separator();
                if ui.button("Edit keybindings…").clicked() {
                    chosen = Some(Action::OpenKeybindings);
                }
            });
            ui.menu_button("Help", |ui| {
                if ui.button("About rterm").clicked() {
                    self.show_about = true;
                }
            });
        });
        if let Some(a) = chosen {
            self.run(a);
        }
    }

    /// Bind `chord` to `action`, unbinding any other action that used it.
    pub(crate) fn bind(&mut self, action: Action, chord: Option<Chord>) {
        if let Some(c) = chord {
            let taken = self.keybinds.conflicts(action, c);
            for other in &taken {
                self.keybinds.set(*other, None);
            }
            self.status = Some(if taken.is_empty() {
                format!("{} → {c}", action.label())
            } else {
                let names: Vec<_> = taken.iter().map(|a| a.label()).collect();
                format!("{} → {c} (removed it from: {})", action.label(), names.join(", "))
            });
        }
        self.keybinds.set(action, chord);
        self.dirty = true;
    }

    /// "Use rterm for console programs": the Windows default terminal switch.
    fn default_terminal_setting(&mut self, ui: &mut egui::Ui) {
        let available = crate::handoff::console_available();
        let mut on = self.default_terminal;
        let label = "Use rterm as the Windows default terminal";
        let resp = ui
            .add_enabled(available || on, egui::Checkbox::new(&mut on, label))
            .on_hover_text(
                "Console programs (cmd, PowerShell, .bat files, console apps) open as tabs in rterm.\n\
                 Turning it off hands the choice back to Windows.",
            );
        if resp.changed() {
            match crate::handoff::set_default(on) {
                Ok(()) => {
                    self.default_terminal = crate::handoff::is_default();
                    self.status = Some(if on { "rterm is the default terminal".into() } else { "Default terminal: Windows decides".into() });
                }
                Err(e) => self.status = Some(format!("Couldn't change it: {e}")),
            }
        }
        if !available {
            ui.weak("Needs Windows Terminal installed (rterm uses its console component).");
        } else {
            ui.weak("Programs run as administrator still open in the classic console.");
        }
    }

    pub(crate) fn about_window(&mut self, ctx: &Context) {
        let mut open = self.show_about;
        Window::new("About rterm").open(&mut open).resizable(false).collapsible(false).show(ctx, |ui| {
            ui.heading(format!("rterm {}", crate::VERSION));
            ui.label(env!("CARGO_PKG_DESCRIPTION"));
            ui.add_space(6.0);
            let shell = self.cfg.shell_command().0;
            Grid::new("about").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
                ui.weak("Shell");
                ui.label(shell);
                ui.end_row();
                ui.weak("Config");
                ui.label(crate::config::config_path().map(|p| p.display().to_string()).unwrap_or_default());
                ui.end_row();
            });
        });
        self.show_about = open;
    }

    pub(crate) fn keybindings_window(&mut self, ctx: &Context) {
        let mut open = self.show_keybindings;
        Window::new("Keybindings").open(&mut open).default_width(460.0).resizable(true).show(ctx, |ui| {
            ui.label("Click a shortcut, then press the new key combination. Esc cancels.");
            ui.add_space(4.0);
            ScrollArea::vertical().max_height(480.0).show(ui, |ui| {
                let defaults = Keybinds::default();
                let mut group = "";
                Grid::new("keybindings").num_columns(3).striped(true).spacing([12.0, 6.0]).show(ui, |ui| {
                    for a in Action::all() {
                        if a.group() != group {
                            group = a.group();
                            ui.label(RichText::new(group).strong().color(ui.visuals().strong_text_color()));
                            ui.end_row();
                        }
                        ui.label(format!("   {}", a.label()));
                        let text = if self.capturing == Some(a) {
                            RichText::new("Press keys…").color(Color32::from_rgb(0xff, 0xcc, 0x66))
                        } else {
                            match self.keybinds.get(a) {
                                Some(c) => RichText::new(c.to_string()).monospace(),
                                None => RichText::new("unbound").weak().italics(),
                            }
                        };
                        if ui.add(Button::new(text).min_size(egui::vec2(150.0, 0.0))).clicked() {
                            self.capturing = Some(a);
                        }
                        ui.horizontal(|ui| {
                            if ui.small_button("✕").on_hover_text("Unbind").clicked() {
                                self.bind(a, None);
                            }
                            let is_default = self.keybinds.get(a) == defaults.get(a);
                            if ui.add_enabled(!is_default, Button::new("↺").small()).on_hover_text("Restore default").clicked() {
                                self.bind(a, defaults.get(a));
                            }
                        });
                        ui.end_row();
                    }
                });
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Restore all defaults").clicked() {
                    self.keybinds = Keybinds::default();
                    self.dirty = true;
                    self.status = Some("Keybindings restored to defaults".into());
                }
                if let Some(s) = &self.status {
                    ui.weak(s);
                }
            });
        });
        if !open {
            self.capturing = None;
        }
        self.show_keybindings = open;
    }

    pub(crate) fn settings_window(&mut self, ctx: &Context) {
        if !self.show_settings {
            return;
        }
        self.poll_fonts();
        let mut open = true;
        let before = self.cfg.clone();
        Window::new("Settings").open(&mut open).default_width(420.0).resizable(false).show(ctx, |ui| {
            ui.heading("Font");
            Grid::new("font").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                ui.label("Family");
                ui.horizontal(|ui| {
                    self.font_combo(ui);
                    ui.checkbox(&mut self.mono_only, "Monospace only");
                });
                ui.end_row();
                ui.label("Size");
                let mut size = self.cfg.font_size;
                if ui.add(Slider::new(&mut size, 6.0..=48.0).step_by(0.5).suffix(" pt")).changed() {
                    self.cfg.font_size = size;
                    self.font_size = size;
                }
                ui.end_row();
            });

            ui.add_space(8.0);
            ui.heading("Colours");
            Grid::new("colours").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
                ui.label("Palette");
                let current = self.cfg.palette_name.clone();
                ComboBox::from_id_salt("palette").selected_text(&current).width(180.0).show_ui(ui, |ui| {
                    for (name, p) in presets() {
                        if ui.selectable_label(current == name, name).clicked() {
                            self.cfg.palette = p;
                            self.cfg.palette_name = name.into();
                        }
                    }
                });
                ui.end_row();

                let pal = &mut self.cfg.palette;
                let mut edited = false;
                ui.label("Background");
                edited |= ui.color_edit_button_srgb(&mut pal.background).changed();
                ui.end_row();
                ui.label("Text");
                edited |= ui.color_edit_button_srgb(&mut pal.foreground).changed();
                ui.end_row();
                ui.label("Cursor");
                edited |= ui.color_edit_button_srgb(&mut pal.cursor).changed();
                ui.end_row();
                ui.label("ANSI colours");
                ui.vertical(|ui| {
                    for row in 0..2 {
                        ui.horizontal(|ui| {
                            for i in row * 8..row * 8 + 8 {
                                edited |=
                                    ui.color_edit_button_srgb(&mut pal.ansi[i]).on_hover_text(ANSI_NAMES[i]).changed();
                            }
                        });
                    }
                });
                ui.end_row();
                if edited {
                    self.cfg.palette_name = "Custom".into();
                }
            });

            ui.add_space(8.0);
            self.preview(ui);

            ui.separator();
            ui.checkbox(&mut self.cfg.ssh_sounds, "Play a sound when SSH connects or disconnects")
                .on_hover_text("Uses the Device Connect and Device Disconnect sounds from your Windows sound scheme.");
            ui.separator();
            self.default_terminal_setting(ui);
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("Reset to defaults").clicked() {
                    let d = Config::default();
                    self.cfg.font_size = d.font_size;
                    self.font_size = d.font_size;
                    self.cfg.font_path = d.font_path;
                    self.cfg.palette = d.palette;
                    self.cfg.palette_name = d.palette_name;
                }
                if ui.button("Open config folder").clicked() {
                    if let Some(dir) = crate::config::config_path().and_then(|p| p.parent().map(|d| d.to_path_buf())) {
                        let _ = std::fs::create_dir_all(&dir);
                        let _ = std::process::Command::new("explorer.exe").arg(&dir).spawn();
                    }
                }
                if let Some(s) = &self.status {
                    ui.weak(s);
                }
            });
        });
        if self.cfg.font_path != before.font_path {
            match fonts::install(ctx, self.cfg.font_file().as_deref()) {
                Ok(()) => self.status = Some(format!("Font: {}", self.font_name())),
                Err(e) => {
                    self.status = Some(format!("Font failed: {e}"));
                    self.cfg.font_path = before.font_path.clone();
                }
            }
        }
        if self.cfg != before {
            self.ssh_sounds.store(self.cfg.ssh_sounds, std::sync::atomic::Ordering::Relaxed);
            self.dirty = true;
        }
        self.show_settings = open;
    }

    fn font_name(&self) -> String {
        fonts::display_name(self.cfg.font_file().as_deref(), self.fonts.as_deref().unwrap_or_default())
    }

    fn font_combo(&mut self, ui: &mut egui::Ui) {
        let selected = self.font_name();
        ComboBox::from_id_salt("font_family").selected_text(selected).width(200.0).height(400.0).show_ui(ui, |ui| {
            let builtin = self.cfg.font_path.as_deref() == Some(BUILTIN_FONT);
            if ui.selectable_label(builtin, "Built-in (Hack)").clicked() {
                self.cfg.font_path = Some(BUILTIN_FONT.into());
            }
            match &self.fonts {
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Finding installed fonts…");
                    });
                }
                Some(list) => {
                    let current = self.cfg.font_file();
                    let mut pick = None;
                    for f in list.iter().filter(|f| f.monospace || !self.mono_only) {
                        let sel = current.as_deref() == Some(f.path.as_path());
                        if ui.selectable_label(sel, &f.family).clicked() {
                            pick = Some(f.path.to_string_lossy().into_owned());
                        }
                    }
                    if pick.is_some() {
                        self.cfg.font_path = pick;
                    }
                }
            }
        });
    }

    /// Start (once) and collect the background font scan.
    fn poll_fonts(&mut self) {
        if self.fonts.is_some() {
            return;
        }
        match &self.fonts_rx {
            None => {
                let (tx, rx) = std::sync::mpsc::channel();
                let ctx = self.ctx.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(fonts::scan());
                    ctx.request_repaint();
                });
                self.fonts_rx = Some(rx);
            }
            Some(rx) => {
                if let Ok(list) = rx.try_recv() {
                    self.fonts = Some(list);
                    self.fonts_rx = None;
                }
            }
        }
    }

    fn preview(&self, ui: &mut egui::Ui) {
        let pal = &self.cfg.palette;
        let font = egui::FontId::monospace(self.font_size.min(20.0));
        egui::Frame::new().fill(arr32(pal.background)).inner_margin(8.0).corner_radius(4.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = egui::vec2(0.0, 2.0);
            let line = |ui: &mut egui::Ui, parts: &[(&str, [u8; 3])]| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for (t, c) in parts {
                        ui.label(RichText::new(*t).font(font.clone()).color(arr32(*c)));
                    }
                });
            };
            line(ui, &[("~> ", pal.ansi[2]), ("ls ", pal.foreground), ("| where size > 1kb", pal.ansi[6])]);
            line(ui, &[("error: ", pal.ansi[9]), ("file not found  ", pal.foreground), ("warn ", pal.ansi[11])]);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for c in pal.ansi {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 12.0), egui::Sense::hover());
                    ui.painter().rect_filled(r, 2.0, arr32(c));
                }
            });
        });
    }

    /// Write config.toml once a change settles (not mid-drag).
    pub(crate) fn autosave(&mut self, ctx: &Context) {
        if !self.dirty || ctx.input(|i| i.pointer.any_down()) {
            return;
        }
        self.dirty = false;
        self.cfg.keybindings = self.keybinds.to_config();
        match self.cfg.save() {
            Ok(path) => {
                if self.status.is_none() {
                    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    self.status = Some(format!("Saved to {name}"));
                }
            }
            Err(e) => self.status = Some(format!("Could not save settings: {e}")),
        }
    }
}
