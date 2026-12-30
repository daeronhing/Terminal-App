//! SSH session status: the channel the `ssh` helper (src/bin/rterm-ssh.rs)
//! reports to, the per-tab environment that points shells at the helper, and
//! the status kept for each pane.

use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use crate::layout::PaneId;

/// What the helper last reported for a pane.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Connecting,
    Connected {
        since: Instant,
        /// Last measured round trip, in milliseconds.
        latency: Option<u64>,
        /// Set while the server has stopped answering, before ssh gives the link up.
        stalled: Option<Instant>,
    },
    /// Connection dropped; next attempt at `retry_at`.
    Lost { attempt: u32, retry_at: Instant },
    Reconnecting { attempt: u32 },
    /// Never got in (wrong password, host unreachable). Shown briefly.
    Failed { at: Instant },
}

#[derive(Clone, Debug)]
pub struct Session {
    pub dest: String,
    pub state: State,
}

/// One status line from the helper.
pub struct Update {
    pub pane: PaneId,
    pub dest: String,
    pub change: Change,
}

#[derive(Debug, PartialEq)]
pub enum Change {
    State(State),
    /// The server answered a keep-alive after this many milliseconds.
    Latency(u64),
    /// The server stopped answering.
    Stalled(Instant),
    /// The session ended and the status goes away.
    Ended,
}

impl Session {
    /// Applies a latency report or a stall. Only a connected session has either.
    pub fn link_update(&mut self, change: &Change) {
        if let State::Connected { latency, stalled, .. } = &mut self.state {
            match change {
                Change::Latency(ms) => (*latency, *stalled) = (Some(*ms), None),
                Change::Stalled(at) => *stalled = Some(*at),
                _ => {}
            }
        }
    }
}

/// Parses `pane \t state \t dest \t attempt \t value` (the value is a delay in seconds, or a latency in ms).
pub fn parse(line: &str, now: Instant) -> Option<Update> {
    let mut f = line.trim_end().split('\t');
    let pane = f.next()?.parse().ok()?;
    let state = f.next()?;
    let dest = f.next()?.to_string();
    let attempt = f.next().and_then(|a| a.parse().ok()).unwrap_or(0);
    let value = f.next().and_then(|d| d.parse().ok()).unwrap_or(0);
    let change = match state {
        "connecting" => Change::State(State::Connecting),
        "connected" => Change::State(State::Connected { since: now, latency: None, stalled: None }),
        "reconnecting" => Change::State(State::Reconnecting { attempt }),
        "lost" => Change::State(State::Lost { attempt, retry_at: now + Duration::from_secs(value) }),
        "failed" => Change::State(State::Failed { at: now }),
        "latency" => Change::Latency(value),
        "stalled" => Change::Stalled(now),
        "ended" => Change::Ended,
        _ => return None,
    };
    Some(Update { pane, dest, change })
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Chime {
    Connected,
    Disconnected,
}

impl Chime {
    /// Plays Windows' own device connect/disconnect sound, without waiting for it.
    /// These follow the user's sound scheme, so there is nothing to hear if it has none.
    fn play(self) {
        use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};
        let alias = match self {
            Chime::Connected => windows_sys::core::w!("DeviceConnect"),
            Chime::Disconnected => windows_sys::core::w!("DeviceDisconnect"),
        };
        unsafe { PlaySoundW(alias, std::ptr::null_mut(), SND_ALIAS | SND_ASYNC | SND_NODEFAULT) };
    }
}

/// The sound a status change calls for. `up` holds the panes that are connected, so a
/// drop sounds once however many retries follow, and an attempt that never got in is silent.
fn chime(up: &mut HashSet<PaneId>, u: &Update) -> Option<Chime> {
    match u.change {
        Change::State(State::Connected { .. }) => up.insert(u.pane).then_some(Chime::Connected),
        Change::State(_) | Change::Ended => up.remove(&u.pane).then_some(Chime::Disconnected),
        Change::Latency(_) | Change::Stalled(_) => None,
    }
}

/// Starts the status pipe. Returns its name (for RTERM_IPC) and the updates.
/// While `sounds` is set, connects and disconnects are heard; they play from this thread
/// so they aren't held up when the window is minimised and not being drawn.
pub fn serve(ctx: egui::Context, sounds: Arc<AtomicBool>) -> (String, Receiver<Update>) {
    let name = crate::pipe::unique_name("rterm-ipc");
    let (tx, rx) = channel();
    let mut server = crate::pipe::Server::new(name.clone());
    std::thread::Builder::new()
        .name("ssh-status".into())
        .spawn(move || {
            let mut up = HashSet::new();
            while let Ok(conn) = server.accept() {
                for line in BufReader::new(conn).lines().map_while(Result::ok) {
                    if let Some(u) = parse(&line, Instant::now()) {
                        let chime = chime(&mut up, &u);
                        if let Some(chime) = chime.filter(|_| sounds.load(Ordering::Relaxed)) {
                            chime.play();
                        }
                        if tx.send(u).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                }
            }
        })
        .ok();
    (name, rx)
}

/// The folder holding the helper as `ssh.exe`, put first on each tab's PATH.
///
/// The installer puts it in `<app>\shim`. A development build has
/// `rterm-ssh.exe` next to `rterm.exe`, so link (or copy) it into `shim\ssh.exe`.
pub fn shim_dir() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let dir = exe_dir.join("shim");
    let shim = dir.join("ssh.exe");
    let built = exe_dir.join("rterm-ssh.exe");
    if built.is_file() && !same_file(&built, &shim) {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::remove_file(&shim);
        if std::fs::hard_link(&built, &shim).is_err() {
            let _ = std::fs::copy(&built, &shim);
        }
    }
    shim.is_file().then_some(dir)
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::metadata(a), std::fs::metadata(b)) {
        (Ok(a), Ok(b)) => a.len() == b.len() && a.modified().ok() == b.modified().ok(),
        _ => false,
    }
}

/// Environment for a new tab's shell: the status pipe, the pane id, and the helper on PATH.
pub fn env(ipc: &str, pane: PaneId, shim: Option<&Path>) -> Vec<(String, String)> {
    let mut env = vec![("RTERM_IPC".to_owned(), ipc.to_owned()), ("RTERM_PANE".to_owned(), pane.to_string())];
    if let Some(shim) = shim {
        let path = std::env::var("PATH").unwrap_or_default();
        env.push(("PATH".to_owned(), format!("{};{path}", shim.display())));
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_status_lines() {
        let now = Instant::now();
        let u = parse("7\tlost\tpi@robot:2222\t3\t4", now).unwrap();
        assert_eq!(u.pane, 7);
        assert_eq!(u.dest, "pi@robot:2222");
        assert_eq!(u.change, Change::State(State::Lost { attempt: 3, retry_at: now + Duration::from_secs(4) }));
        assert_eq!(parse("7\tended\tpi@robot\t0\t0", now).unwrap().change, Change::Ended);
        assert!(parse("7\tbogus\tx\t0\t0", now).is_none());
        assert!(parse("not a pane\tconnected\tx", now).is_none());
    }

    #[test]
    fn chimes_once_per_connect_and_disconnect() {
        let mut up = HashSet::new();
        let mut hear = |line: &str| chime(&mut up, &parse(line, Instant::now()).unwrap());
        assert_eq!(hear("7\tconnecting\tpi@robot\t0\t0"), None);
        assert_eq!(hear("7\tconnected\tpi@robot\t0\t0"), Some(Chime::Connected));
        assert_eq!(hear("7\tlatency\tpi@robot\t0\t23"), None);
        assert_eq!(hear("7\tstalled\tpi@robot\t0\t0"), None);
        assert_eq!(hear("7\tlost\tpi@robot\t1\t1"), Some(Chime::Disconnected));
        assert_eq!(hear("7\treconnecting\tpi@robot\t1\t0"), None);
        assert_eq!(hear("7\tlost\tpi@robot\t2\t2"), None);
        assert_eq!(hear("7\tconnected\tpi@robot\t0\t0"), Some(Chime::Connected));
        // Another pane is tracked on its own, and one that never got in is silent.
        assert_eq!(hear("8\tconnecting\tpi@other\t0\t0"), None);
        assert_eq!(hear("8\tfailed\tpi@other\t0\t0"), None);
        assert_eq!(hear("7\tended\tpi@robot\t0\t0"), Some(Chime::Disconnected));
    }

    #[test]
    fn latency_and_stalls_update_a_connected_session() {
        let now = Instant::now();
        let mut s = Session { dest: "pi@robot".into(), state: State::Connected { since: now, latency: None, stalled: None } };
        s.link_update(&parse("7\tstalled\tpi@robot\t0\t0", now).unwrap().change);
        assert_eq!(s.state, State::Connected { since: now, latency: None, stalled: Some(now) });
        s.link_update(&parse("7\tlatency\tpi@robot\t0\t23", now).unwrap().change);
        assert_eq!(s.state, State::Connected { since: now, latency: Some(23), stalled: None });
        s.state = State::Reconnecting { attempt: 1 };
        s.link_update(&Change::Latency(5));
        assert_eq!(s.state, State::Reconnecting { attempt: 1 });
    }
}
