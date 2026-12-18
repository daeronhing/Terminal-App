//! A pane: one shell running in a ConPTY, with its terminal state.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::Sender;

use alacritty_terminal::event::{Event, EventListener, Notify, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, Msg, Notifier};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config as TermConfig, Term, TermMode};
use alacritty_terminal::tty;

use crate::layout::PaneId;

/// Forwards terminal events (from the PTY thread) to the UI thread and wakes it up.
#[derive(Clone)]
pub struct EventProxy {
    id: PaneId,
    tx: Sender<(PaneId, Event)>,
    ctx: egui::Context,
}

impl EventListener for EventProxy {
    fn send_event(&self, event: Event) {
        let _ = self.tx.send((self.id, event));
        self.ctx.request_repaint();
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct GridSize {
    pub cols: usize,
    pub rows: usize,
}

impl Dimensions for GridSize {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

pub struct Pane {
    pub term: Arc<FairMutex<Term<EventProxy>>>,
    notifier: Notifier,
    pub size: GridSize,
    pub cell: (u16, u16),
    pub title: String,
}

pub struct SpawnArgs<'a> {
    pub id: PaneId,
    pub program: &'a str,
    pub args: &'a [String],
    pub scrollback: usize,
    pub ctx: egui::Context,
    pub tx: Sender<(PaneId, Event)>,
}

impl Pane {
    pub fn spawn(a: SpawnArgs<'_>) -> std::io::Result<Pane> {
        let size = GridSize { cols: 80, rows: 24 };
        let cell = (8, 16);
        let mut env = HashMap::new();
        env.insert("TERM".to_owned(), "xterm-256color".to_owned());
        env.insert("COLORTERM".to_owned(), "truecolor".to_owned());
        let options = tty::Options {
            shell: Some(tty::Shell::new(a.program.to_owned(), a.args.to_vec())),
            working_directory: std::env::var_os("USERPROFILE").map(Into::into),
            drain_on_exit: false,
            env,
            escape_args: true,
        };
        let pty = tty::new(&options, window_size(size, cell), a.id)?;

        let title = std::path::Path::new(a.program)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| a.program.to_owned());
        let proxy = EventProxy { id: a.id, tx: a.tx, ctx: a.ctx };
        let config = TermConfig { scrolling_history: a.scrollback, ..TermConfig::default() };
        let term = Arc::new(FairMutex::new(Term::new(config, &size, proxy.clone())));
        let event_loop = EventLoop::new(term.clone(), proxy, pty, false, false)?;
        let notifier = Notifier(event_loop.channel());
        event_loop.spawn();
        Ok(Pane { term, notifier, size, cell, title })
    }

    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let bytes = bytes.into();
        if bytes.is_empty() {
            return;
        }
        self.notifier.notify(bytes);
    }

    /// Typing jumps back to the live screen and clears any selection.
    pub fn write_input(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        {
            let mut term = self.term.lock();
            term.scroll_display(Scroll::Bottom);
            term.selection = None;
        }
        self.write(bytes);
    }

    pub fn paste(&self, text: &str) {
        let text = text.replace("\r\n", "\r").replace('\n', "\r");
        let bracketed = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        if bracketed {
            let clean = text.replace('\x1b', "");
            self.write_input(format!("\x1b[200~{clean}\x1b[201~").into_bytes());
        } else {
            self.write_input(text.into_bytes());
        }
    }

    pub fn resize(&mut self, size: GridSize, cell: (u16, u16)) {
        if size == self.size && cell == self.cell {
            return;
        }
        self.size = size;
        self.cell = cell;
        self.term.lock().resize(size);
        let _ = self.notifier.0.send(Msg::Resize(window_size(size, cell)));
    }

    pub fn window_size(&self) -> WindowSize {
        window_size(self.size, self.cell)
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        let _ = self.notifier.0.send(Msg::Shutdown);
    }
}

fn window_size(size: GridSize, cell: (u16, u16)) -> WindowSize {
    WindowSize { num_lines: size.rows as u16, num_cols: size.cols as u16, cell_width: cell.0, cell_height: cell.1 }
}
