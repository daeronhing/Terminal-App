//! `ssh` inside rterm tabs.
//!
//! rterm puts a copy of this program first on each tab's PATH, named `ssh.exe`.
//! When you type `ssh user@host`, it runs the real Windows OpenSSH client with
//! your arguments in the same tab, and adds:
//!
//! - **Status:** it tells rterm when the session is connecting, connected,
//!   lost or ended, plus the link's latency and stalls, and rterm shows that on the tab.
//! - **Auto-reconnect:** if a session that had connected drops (ssh exits with
//!   255), it reconnects with back-off until you end the session yourself
//!   (`exit` on the remote side, Ctrl+C while it waits, or closing the tab).
//! - **In-memory credentials:** ssh asks this program for passwords and key
//!   passphrases (SSH_ASKPASS). You type each one once; it is kept only in this
//!   process's memory so reconnects need no typing, is zeroed when the session
//!   ends, and disappears with the process when the tab or rterm closes.
//!   Nothing is written to disk. One-time codes are never kept.
//!
//! Outside rterm, or for `ssh host command`, it simply runs the real ssh.

#[path = "../pipe.rs"]
mod pipe;
#[path = "../ssh_link.rs"]
mod ssh_link;

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStderr, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, TRUE};
use windows::Win32::System::Console::{
    CONSOLE_MODE, CTRL_BREAK_EVENT, CTRL_C_EVENT, ENABLE_ECHO_INPUT, ENABLE_LINE_INPUT, ENABLE_PROCESSED_INPUT,
    GetConsoleMode, GetStdHandle, STD_INPUT_HANDLE, SetConsoleCtrlHandler, SetConsoleMode,
};
use windows_core::BOOL;
use zeroize::Zeroizing;

/// Set by rterm on every tab: its status pipe and the tab's pane id.
const ENV_IPC: &str = "RTERM_IPC";
const ENV_PANE: &str = "RTERM_PANE";
/// Set by this helper for its own ssh child: where askpass / LocalCommand reach it.
const ENV_HELPER: &str = "RTERM_SSH_PIPE";
const CONNECTED_ARG: &str = "--rterm-connected";
const CONNECTED_MSG: &str = "@CONNECTED";

/// Troubleshooting: set RTERM_SSH_LOG to a file path to record what the helper
/// decides (never any prompt answers).
fn log(msg: impl AsRef<str>) {
    if let Some(path) = std::env::var_os("RTERM_SSH_LOG") {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "[{}] {}", std::process::id(), msg.as_ref());
        }
    }
}

/// Ctrl+C / Ctrl+Break reached this helper: the user wants out, don't reconnect.
static STOP: AtomicBool = AtomicBool::new(false);

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Ok(pipe) = std::env::var(ENV_HELPER) {
        // Started by our own ssh child: as LocalCommand, or as SSH_ASKPASS.
        if args.first().map(String::as_str) == Some(CONNECTED_ARG) {
            return notify_helper(&pipe, CONNECTED_MSG).map_or(ExitCode::SUCCESS, |_| ExitCode::SUCCESS);
        }
        if args.len() == 1 {
            return askpass(&pipe, &args[0]);
        }
    }
    let Some(real) = real_ssh() else {
        eprintln!("rterm-ssh: can't find OpenSSH (ssh.exe). Install the Windows \"OpenSSH Client\" feature.");
        return ExitCode::from(255);
    };
    let parsed = parse(&args);
    let ipc = std::env::var(ENV_IPC).ok();
    let pane = std::env::var(ENV_PANE).ok();
    match (ipc, pane, parsed) {
        (Some(ipc), Some(pane), Some(dest)) => managed(&real, &args, &dest, Status { ipc, pane }),
        _ => passthrough(&real, &args),
    }
}

// ---------- finding the real ssh ----------

fn real_ssh() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("RTERM_REAL_SSH").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(p);
    }
    let system = std::env::var_os("SystemRoot")
        .map(|r| Path::new(&r).join(r"System32\OpenSSH\ssh.exe"))
        .filter(|p| p.is_file());
    if system.is_some() {
        return system;
    }
    // Any other ssh.exe on PATH that isn't this helper.
    let me = std::env::current_exe().ok().and_then(|p| p.canonicalize().ok());
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join("ssh.exe"))
        .filter(|p| p.is_file())
        .find(|p| p.canonicalize().ok() != me)
}

fn passthrough(real: &Path, args: &[String]) -> ExitCode {
    // Ignore Ctrl+C here; the real ssh decides what it means.
    install_ctrl_handler();
    match Command::new(real).args(args).status() {
        Ok(s) => ExitCode::from(s.code().unwrap_or(255) as u8),
        Err(e) => {
            eprintln!("rterm-ssh: {e}");
            ExitCode::from(255)
        }
    }
}

// ---------- argument parsing ----------

/// ssh options that take a value (from `man ssh`).
const WITH_VALUE: &str = "BbcDEeFIiJLlmOoPpQRSWw";
/// Modes we don't manage: queries, control commands, stdio forwarding, background.
const UNMANAGED: &str = "VGQOWf";

/// Returns the destination label when this is an interactive (or `-N`) session
/// we should manage, or `None` to just run ssh as-is.
fn parse(args: &[String]) -> Option<String> {
    let mut dest: Option<String> = None;
    let mut port: Option<String> = None;
    let mut user: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--" {
            i += 1;
            if dest.is_none() {
                dest = args.get(i).cloned();
                i += 1;
            }
            // Anything after the destination is a remote command.
            return if i < args.len() || dest.is_none() { None } else { label(dest, user, port) };
        }
        if let Some(flags) = a.strip_prefix('-').filter(|f| !f.is_empty()) {
            let chars: Vec<char> = flags.chars().collect();
            for (j, c) in chars.iter().enumerate() {
                if UNMANAGED.contains(*c) {
                    return None;
                }
                if WITH_VALUE.contains(*c) {
                    let rest: String = chars[j + 1..].iter().collect();
                    let value = if rest.is_empty() {
                        i += 1;
                        args.get(i).cloned().unwrap_or_default()
                    } else {
                        rest
                    };
                    match c {
                        'p' => port = Some(value),
                        'l' => user = Some(value),
                        _ => {}
                    }
                    break;
                }
            }
            i += 1;
            continue;
        }
        if dest.is_none() {
            dest = Some(a.clone());
            i += 1;
            continue;
        }
        // A word after the destination: a remote command, e.g. `ssh host uptime`.
        return None;
    }
    label(dest, user, port)
}

/// How many `-v` the user passed (0-3), or `None` with `-q`: then ssh's logging is left alone.
fn verbosity(args: &[String]) -> Option<u8> {
    let mut level = 0;
    let mut i = 0;
    while i < args.len() {
        if let Some(flags) = args[i].strip_prefix('-') {
            for (j, c) in flags.char_indices() {
                match c {
                    'q' => return None,
                    'v' => level = (level + 1).min(3),
                    c if WITH_VALUE.contains(c) => {
                        if j + 1 == flags.len() {
                            i += 1; // its value is the next argument
                        }
                        break;
                    }
                    _ => {}
                }
            }
        }
        i += 1;
    }
    Some(level)
}

fn label(dest: Option<String>, user: Option<String>, port: Option<String>) -> Option<String> {
    let mut d = dest?;
    if let Some(u) = user.filter(|_| !d.contains('@')) {
        d = format!("{u}@{d}");
    }
    if let Some(p) = port.filter(|p| p != "22") {
        d = format!("{d}:{p}");
    }
    Some(d)
}

// ---------- status to rterm ----------

#[derive(Clone)]
struct Status {
    ipc: String,
    pane: String,
}

impl Status {
    /// One line per message: pane, state, destination, attempt, and a value: seconds until
    /// retry for "lost", milliseconds for "latency".
    fn send(&self, state: &str, dest: &str, attempt: u32, delay: u64) {
        if let Ok(mut f) = pipe::connect(&self.ipc) {
            let dest = dest.replace(['\t', '\n'], " ");
            let _ = writeln!(f, "{}\t{state}\t{dest}\t{attempt}\t{delay}", self.pane);
        }
    }
}

// ---------- the managed session ----------

/// Secrets typed this session, keyed by ssh's prompt (which names the account
/// or key). Zeroed when dropped.
type Secrets = Arc<Mutex<HashMap<String, Zeroizing<String>>>>;

struct Run {
    status: Status,
    dest: String,
    connected: AtomicBool,
    /// Prompts answered from memory during the current attempt. If ssh asks
    /// the same one again, the remembered secret was wrong.
    replayed: Mutex<Vec<String>>,
}

fn managed(real: &Path, args: &[String], dest: &str, status: Status) -> ExitCode {
    install_ctrl_handler();
    let secrets: Secrets = Arc::new(Mutex::new(HashMap::new()));
    let pipe_name = pipe::unique_name("rterm-ssh");
    let me = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("ssh.exe"));
    let run = Arc::new(Run {
        status: status.clone(),
        dest: dest.to_string(),
        connected: AtomicBool::new(false),
        replayed: Mutex::new(Vec::new()),
    });
    serve_helper(&pipe_name, secrets.clone(), run.clone());

    let verbose = verbosity(args);
    let mut ever_connected = false;
    let mut attempt = 0u32;
    let code = loop {
        run.connected.store(false, Ordering::SeqCst);
        run.replayed.lock().unwrap().clear();
        status.send(if attempt == 0 { "connecting" } else { "reconnecting" }, dest, attempt, 0);

        let mut cmd = Command::new(real);
        // Ours first, so they win over ~/.ssh/config.
        cmd.arg("-o").arg("PermitLocalCommand=yes");
        cmd.arg("-o").arg(format!("LocalCommand=\"{}\" {CONNECTED_ARG}", me.display()));
        cmd.args(args);
        // Keep-alives measure the link and detect a dead one (after about 12 s without any
        // answer); after the destination, so options you type win.
        cmd.args(["-o", "ServerAliveInterval=2", "-o", "ServerAliveCountMax=5"]);
        if verbose.is_some() {
            cmd.args(["-o", "LogLevel=DEBUG3"]).stderr(Stdio::piped());
        }
        cmd.env("SSH_ASKPASS", &me).env("SSH_ASKPASS_REQUIRE", "force").env(ENV_HELPER, &pipe_name);
        let started = Instant::now();
        let result = cmd.spawn().and_then(|mut child| {
            let watcher = child.stderr.take().map(|e| watch_link(e, verbose.unwrap_or(0), run.clone()));
            let status = child.wait();
            if let Some(done) = watcher {
                // Let ssh's last messages through, but don't hang on a leftover child process.
                let _ = done.recv_timeout(Duration::from_millis(500));
            }
            status
        });
        let code = match result {
            // Windows OpenSSH exits with -1 (0xFFFFFFFF) where Unix ssh uses 255.
            Ok(s) => s.code().map(|c| if c < 0 { 255 } else { c }).unwrap_or(255),
            Err(e) => {
                eprintln!("rterm-ssh: couldn't start ssh: {e}");
                255
            }
        };
        let connected = run.connected.load(Ordering::SeqCst);
        log(format!("ssh exited code={code} connected={connected} stop={}", STOP.load(Ordering::SeqCst)));
        if connected {
            ever_connected = true;
            if started.elapsed() > Duration::from_secs(60) {
                attempt = 0; // it was a good connection; start the back-off over
            }
        }
        // 255 = connection error. Anything else is the remote session's own exit status.
        if code != 255 || STOP.load(Ordering::SeqCst) || !ever_connected {
            break code;
        }
        attempt += 1;
        let delay = backoff(attempt);
        reset_screen();
        status.send("lost", dest, attempt, delay);
        if !wait(dest, attempt, delay) {
            break code;
        }
    };

    let state = if !ever_connected && code == 255 { "failed" } else { "ended" };
    status.send(state, dest, attempt, 0);
    // Forget every password and passphrase now that the session is over.
    secrets.lock().unwrap().clear();
    ExitCode::from(code as u8)
}

/// Reads ssh's stderr: passes on what the user should see, and reports latency and
/// stalls to rterm. The returned channel closes when ssh's stderr does.
fn watch_link(mut stderr: ChildStderr, verbose: u8, run: Arc<Run>) -> Receiver<()> {
    let link = Arc::new(Mutex::new(ssh_link::Link::default()));
    let (events, inbox) = channel::<ssh_link::Event>();
    let (done_tx, done) = channel::<()>();

    // Reporting has its own thread, so a slow pipe never holds up ssh's output.
    let ticking = link.clone();
    std::thread::spawn(move || {
        loop {
            let event = match inbox.recv_timeout(Duration::from_millis(250)) {
                Ok(e) => Some(e),
                Err(RecvTimeoutError::Timeout) => ticking.lock().unwrap().tick(Instant::now()),
                Err(RecvTimeoutError::Disconnected) => return,
            };
            match event {
                Some(ssh_link::Event::Latency(d)) => {
                    log(format!("latency {:.1} ms", d.as_secs_f64() * 1000.0));
                    run.status.send("latency", &run.dest, 0, d.as_millis() as u64);
                }
                Some(ssh_link::Event::Stalled) => {
                    log("link stalled");
                    run.status.send("stalled", &run.dest, 0, 0);
                }
                None => {}
            }
        }
    });

    std::thread::spawn(move || {
        let _done = done_tx;
        let mut filter = ssh_link::Filter::new(verbose);
        let mut buf = [0u8; 8192];
        let mut err = std::io::stderr();
        while let Ok(n @ 1..) = stderr.read(&mut buf) {
            let now = Instant::now();
            let show = filter.feed(&buf[..n], |line| {
                if let Some(e) = link.lock().unwrap().line(line, now) {
                    let _ = events.send(e);
                }
            });
            let _ = err.write_all(&show);
        }
        let _ = err.write_all(&filter.finish());
    });
    done
}

/// Seconds to wait before reconnect attempt `attempt` (1, 2, 4, 8, 15, then every 30).
fn backoff(attempt: u32) -> u64 {
    match attempt {
        0 | 1 => 1,
        2 => 2,
        3 => 4,
        4 => 8,
        5 => 15,
        _ => 30,
    }
}

/// Resets colours and shows the cursor so the countdown is readable. (rterm
/// itself leaves a full-screen program's alternate screen when told "lost".)
fn reset_screen() {
    let mut out = std::io::stdout();
    let _ = write!(out, "\x1b[0m\x1b[?25h\r\n");
    let _ = out.flush();
}

/// Counts down to the next attempt. Returns false if the user pressed Ctrl+C.
fn wait(dest: &str, attempt: u32, delay: u64) -> bool {
    let mut out = std::io::stdout();
    let end = Instant::now() + Duration::from_secs(delay);
    loop {
        if STOP.load(Ordering::SeqCst) {
            let _ = write!(out, "\r\x1b[2K[rterm] Stopped reconnecting to {dest}.\r\n");
            let _ = out.flush();
            return false;
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            let _ = write!(out, "\r\x1b[2K[rterm] Reconnecting to {dest}…\r\n");
            let _ = out.flush();
            return true;
        }
        let _ = write!(
            out,
            "\r\x1b[2K[rterm] Connection to {dest} lost. Reconnecting in {}s (attempt {attempt}). Ctrl+C to stop.",
            left.as_secs() + 1
        );
        let _ = out.flush();
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn install_ctrl_handler() {
    unsafe extern "system" fn handler(kind: u32) -> BOOL {
        log(format!("console control event {kind}"));
        if kind == CTRL_C_EVENT || kind == CTRL_BREAK_EVENT {
            STOP.store(true, Ordering::SeqCst);
            return TRUE; // don't kill the helper; it winds down by itself
        }
        false.into() // closing the tab: let Windows end the process
    }
    unsafe {
        let _ = SetConsoleCtrlHandler(Some(handler), true);
    }
}

// ---------- askpass and LocalCommand, helper side ----------

/// Answers our ssh child's askpass and "connected" calls.
fn serve_helper(name: &str, secrets: Secrets, run: Arc<Run>) {
    let mut server = pipe::Server::new(name);
    std::thread::spawn(move || {
        while let Ok(conn) = server.accept() {
            let (secrets, run) = (secrets.clone(), run.clone());
            // One at a time: ssh asks one question at a time, and prompts share the console.
            handle_client(conn, &secrets, &run);
        }
    });
}

fn handle_client(conn: std::fs::File, secrets: &Secrets, run: &Run) {
    let mut reader = BufReader::new(&conn);
    let mut prompt = String::new();
    if reader.read_line(&mut prompt).is_err() {
        return;
    }
    let prompt = prompt.trim_end_matches(['\r', '\n']).to_string();
    if prompt == CONNECTED_MSG {
        run.connected.store(true, Ordering::SeqCst);
        run.status.send("connected", &run.dest, 0, 0);
        return;
    }
    let answer = answer(&prompt, secrets, run);
    let mut w = &conn;
    match answer {
        Some(secret) => {
            let mut line = Zeroizing::new(String::with_capacity(secret.len() + 4));
            line.push_str("OK\t");
            line.push_str(&secret);
            line.push('\n');
            let _ = w.write_all(line.as_bytes());
        }
        None => {
            let _ = w.write_all(b"CANCEL\n");
        }
    }
}

/// A password or key passphrase we may keep for reconnects. One-time codes and
/// yes/no questions are asked every time.
fn is_reusable_secret(prompt: &str) -> bool {
    let p = prompt.to_ascii_lowercase();
    (p.contains("password") || p.contains("passphrase") || p.contains("pin for"))
        && !["code", "otp", "token", "verification", "one-time"].iter().any(|w| p.contains(w))
}

fn answer(prompt: &str, secrets: &Secrets, run: &Run) -> Option<Zeroizing<String>> {
    let secret = is_reusable_secret(prompt);
    if secret {
        let mut replayed = run.replayed.lock().unwrap();
        let mut map = secrets.lock().unwrap();
        if replayed.iter().any(|p| p == prompt) {
            map.remove(prompt); // asked again: the remembered one was rejected
        } else if let Some(s) = map.get(prompt) {
            replayed.push(prompt.to_string());
            return Some(s.clone());
        }
    }
    let typed = read_console(prompt, !secret)?;
    if secret {
        secrets.lock().unwrap().insert(prompt.to_string(), typed.clone());
        // Counts as used for this attempt: if ssh asks again, it was mistyped, so ask again.
        run.replayed.lock().unwrap().push(prompt.to_string());
    }
    Some(typed)
}

/// Asks on the tab's console. Secrets aren't echoed.
fn read_console(prompt: &str, echo: bool) -> Option<Zeroizing<String>> {
    let mut out = std::io::stdout();
    let _ = write!(out, "{prompt}");
    let _ = out.flush();
    let input: HANDLE = unsafe { GetStdHandle(STD_INPUT_HANDLE) }.ok()?;
    let mut old = CONSOLE_MODE(0);
    let have_mode = unsafe { GetConsoleMode(input, &mut old) }.is_ok();
    if have_mode {
        let mut mode = old | ENABLE_LINE_INPUT | ENABLE_PROCESSED_INPUT;
        if echo {
            mode |= ENABLE_ECHO_INPUT;
        } else {
            mode &= !ENABLE_ECHO_INPUT;
        }
        let _ = unsafe { SetConsoleMode(input, mode) };
    }
    let mut line = Zeroizing::new(String::new());
    let ok = std::io::stdin().lock().read_line(&mut line).map(|n| n > 0).unwrap_or(false);
    if have_mode {
        let _ = unsafe { SetConsoleMode(input, old) };
    }
    if !echo {
        let _ = write!(out, "\r\n");
        let _ = out.flush();
    }
    if !ok || STOP.load(Ordering::SeqCst) {
        return None;
    }
    let trimmed = Zeroizing::new(line.trim_end_matches(['\r', '\n']).to_string());
    Some(trimmed)
}

// ---------- askpass and LocalCommand, child side ----------

fn notify_helper(pipe_name: &str, message: &str) -> std::io::Result<()> {
    let mut f = pipe::connect(pipe_name)?;
    writeln!(f, "{message}")
}

/// Run by ssh as SSH_ASKPASS: forwards the prompt to the helper and prints the answer.
fn askpass(pipe_name: &str, prompt: &str) -> ExitCode {
    let Ok(mut f) = pipe::connect(pipe_name) else {
        return ExitCode::FAILURE;
    };
    if writeln!(f, "{}", prompt.replace(['\r', '\n'], " ")).is_err() {
        return ExitCode::FAILURE;
    }
    let mut reply = Zeroizing::new(String::new());
    if f.read_to_string(&mut reply).is_err() {
        return ExitCode::FAILURE;
    }
    match reply.strip_prefix("OK\t") {
        Some(secret) => {
            let mut out = std::io::stdout();
            let _ = out.write_all(secret.as_bytes());
            let _ = out.flush();
            ExitCode::SUCCESS
        }
        None => ExitCode::FAILURE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Option<String> {
        parse(&s.split_whitespace().map(String::from).collect::<Vec<_>>())
    }

    #[test]
    fn interactive_sessions_are_managed() {
        assert_eq!(p("pi@robot").as_deref(), Some("pi@robot"));
        assert_eq!(p("-p 2222 pi@robot").as_deref(), Some("pi@robot:2222"));
        assert_eq!(p("-p2222 -i key -l pi robot").as_deref(), Some("pi@robot:2222"));
        assert_eq!(p("-vt robot -o ServerAliveInterval=5").as_deref(), Some("robot"));
        assert_eq!(p("-N -L 8080:localhost:80 robot").as_deref(), Some("robot"));
    }

    #[test]
    fn commands_and_special_modes_pass_through() {
        assert_eq!(p("robot uptime"), None);
        assert_eq!(p("-V"), None);
        assert_eq!(p("-G robot"), None);
        assert_eq!(p("-W host:22 jump"), None);
        assert_eq!(p(""), None);
    }

    #[test]
    fn counts_verbose_flags() {
        let v = |s: &str| verbosity(&s.split_whitespace().map(String::from).collect::<Vec<_>>());
        assert_eq!(v("-p 22 robot"), Some(0));
        assert_eq!(v("-vt -v robot"), Some(2));
        assert_eq!(v("-i -v robot"), Some(0));
        assert_eq!(v("-l quin robot"), Some(0));
        assert_eq!(v("-q robot"), None);
    }

    #[test]
    fn only_passwords_are_remembered() {
        assert!(is_reusable_secret("pi@robot's password: "));
        assert!(is_reusable_secret("Enter passphrase for key 'C:\\k': "));
        assert!(!is_reusable_secret("Verification code: "));
        assert!(!is_reusable_secret("Are you sure you want to continue connecting (yes/no/[fingerprint])? "));
    }

    #[test]
    fn backoff_grows_and_caps() {
        let d: Vec<u64> = (1..=8).map(backoff).collect();
        assert_eq!(d, vec![1, 2, 4, 8, 15, 30, 30, 30]);
    }
}
