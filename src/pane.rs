//! A pane: one shell running in a ConPTY (or a console session handed to rterm
//! by Windows), with its terminal state.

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
use alacritty_terminal::vte::ansi::Processor;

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

/// Where input goes and how resizes are sent.
enum Io {
    /// A shell we started: alacritty's PTY event loop.
    Pty(Notifier),
    /// A console program Windows handed to us (rterm as the default terminal).
    Handoff(crate::handoff::Conn),
}

pub struct Pane {
    pub term: Arc<FairMutex<Term<EventProxy>>>,
    io: Io,
    pub size: GridSize,
    pub cell: (u16, u16),
    pub title: String,
}

pub struct SpawnArgs<'a> {
    pub id: PaneId,
    pub program: &'a str,
    pub args: &'a [String],
    pub scrollback: usize,
    /// Starting folder; `None` = the user's home folder.
    pub cwd: Option<std::path::PathBuf>,
    /// Extra environment for the shell (rterm's SSH status channel and helper).
    pub env: Vec<(String, String)>,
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
        env.extend(a.env.iter().cloned());
        let options = tty::Options {
            shell: Some(tty::Shell::new(a.program.to_owned(), a.args.to_vec())),
            working_directory: a.cwd.or_else(|| std::env::var_os("USERPROFILE").map(Into::into)),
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
        Ok(Pane { term, io: Io::Pty(notifier), size, cell, title })
    }

    /// A pane for a console session that Windows handed to rterm.
    pub fn from_handoff(
        id: PaneId,
        session: crate::handoff::Session,
        scrollback: usize,
        ctx: egui::Context,
        tx: Sender<(PaneId, Event)>,
    ) -> Pane {
        let size = GridSize { cols: 80, rows: 24 };
        let cell = (8, 16);
        let title = std::path::Path::new(&session.title)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "console".to_owned());
        let proxy = EventProxy { id, tx, ctx };
        let config = TermConfig { scrolling_history: scrollback, ..TermConfig::default() };
        let term = Arc::new(FairMutex::new(Term::new(config, &size, proxy.clone())));
        let (conn, mut output) = session.connect(size.cols as u16, size.rows as u16);

        let reader_term = term.clone();
        std::thread::Builder::new()
            .name(format!("handoff-output-{id}"))
            .spawn(move || {
                use std::io::Read;
                let mut parser: Processor = Processor::new();
                let mut buf = vec![0u8; 64 * 1024];
                // Ends when the program exits and the console closes the pipe.
                while let Ok(n @ 1..) = output.read(&mut buf) {
                    parser.advance(&mut *reader_term.lock(), &buf[..n]);
                    proxy.send_event(Event::Wakeup);
                }
                proxy.send_event(Event::Exit);
            })
            .ok();
        Pane { term, io: Io::Handoff(conn), size, cell, title }
    }

    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let bytes = bytes.into();
        if bytes.is_empty() {
            return;
        }
        match &self.io {
            Io::Pty(n) => n.notify(bytes),
            Io::Handoff(c) => c.write(bytes),
        }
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
        match &self.io {
            Io::Pty(n) => {
                let _ = n.0.send(Msg::Resize(window_size(size, cell)));
            }
            Io::Handoff(c) => c.resize(size.cols as u16, size.rows as u16),
        }
    }

    pub fn window_size(&self) -> WindowSize {
        window_size(self.size, self.cell)
    }
}

impl Drop for Pane {
    fn drop(&mut self) {
        // A handed-off session closes when its Conn drops (the console sends CTRL_CLOSE).
        if let Io::Pty(n) = &self.io {
            let _ = n.0.send(Msg::Shutdown);
        }
    }
}

fn window_size(size: GridSize, cell: (u16, u16)) -> WindowSize {
    WindowSize { num_lines: size.rows as u16, num_cols: size.cols as u16, cell_width: cell.0, cell_height: cell.1 }
}
