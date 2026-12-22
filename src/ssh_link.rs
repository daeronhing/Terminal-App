//! Watches the ssh client's debug log to measure the link (used by the ssh helper).
//!
//! ssh sends a keep-alive when the server has been quiet for a moment, and the server
//! answers it. With debug logging on, both show up on ssh's stderr, so the time between
//! them is the real round trip, through any jump hosts, with no extra connection.
//! The debug lines are removed; everything else ssh prints is passed on.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// A keep-alive unanswered for this long means the link has stalled.
pub const STALL_AFTER: Duration = Duration::from_millis(1500);

#[derive(Debug, PartialEq)]
pub enum Event {
    Latency(Duration),
    Stalled,
}

/// Matches keep-alives (SSH_MSG_GLOBAL_REQUEST) with their replies.
#[derive(Default)]
pub struct Link {
    pending: VecDeque<Instant>,
    /// The next global request is one the server doesn't answer.
    skip_next: bool,
    stalled: bool,
}

impl Link {
    /// Feed one debug line.
    pub fn line(&mut self, line: &str, now: Instant) -> Option<Event> {
        if line.contains("Requesting no-more-sessions@openssh.com") {
            self.skip_next = true;
        } else if line.contains("send packet: type 80") {
            if !std::mem::take(&mut self.skip_next) {
                self.pending.push_back(now);
            }
        } else if line.contains("receive packet: type 81") || line.contains("receive packet: type 82") {
            let sent = self.pending.pop_front()?;
            self.stalled = false;
            return Some(Event::Latency(now.saturating_duration_since(sent)));
        }
        None
    }

    /// Call regularly: reports a stall once, when a keep-alive has gone unanswered.
    pub fn tick(&mut self, now: Instant) -> Option<Event> {
        let waited = now.saturating_duration_since(*self.pending.front()?);
        if self.stalled || waited < STALL_AFTER {
            return None;
        }
        self.stalled = true;
        Some(Event::Stalled)
    }
}

/// Splits ssh's stderr into debug lines (for `Link`) and output the user should see.
pub struct Filter {
    /// How many `-v` the user asked for: those debug levels stay visible.
    verbose: u8,
    line: Vec<u8>,
    /// The start of the current line was already passed on.
    passing: bool,
    /// Inside ssh's multi-line list of open channels, logged when a session ends.
    in_list: bool,
}

/// How each entry of that list starts. A blank line ends it.
const LIST_ENTRY: &str = "  #";

/// Lines ssh prints without a "debugN:" prefix, but only because logging is turned up.
const CHATTER: [&str; 4] = ["OpenSSH_", "Authenticated to ", "Transferred: sent ", "Bytes per second: sent "];

impl Filter {
    pub fn new(verbose: u8) -> Self {
        Self { verbose, line: Vec::new(), passing: false, in_list: false }
    }

    /// Takes raw stderr bytes; returns what to show and calls `debug` for each debug line.
    pub fn feed(&mut self, bytes: &[u8], mut debug: impl FnMut(&str)) -> Vec<u8> {
        let mut show = Vec::new();
        for &b in bytes {
            if self.passing {
                show.push(b);
                self.passing = b != b'\n';
                continue;
            }
            self.line.push(b);
            if b == b'\n' {
                let text = String::from_utf8_lossy(&self.line).into_owned();
                let level = text.strip_prefix("debug").and_then(|r| r.bytes().next()).map(|d| d.wrapping_sub(b'0'));
                if level.is_some() {
                    debug(text.trim_end());
                }
                if level.is_some() {
                    self.in_list = text.contains("The following connections are open:");
                }
                // The list belongs to a debug3 message.
                let hidden_as = level.unwrap_or(if self.in_list { 3 } else { 1 });
                if level.is_none() && text.trim_end().is_empty() {
                    self.in_list = false;
                }
                if self.verbose >= hidden_as {
                    show.extend_from_slice(&self.line);
                }
                self.line.clear();
            } else if !self.maybe_hidden() {
                // Not a debug line: pass it on now, so prompts without a newline appear.
                show.append(&mut self.line);
                self.passing = true;
                self.in_list = false;
            }
        }
        show
    }

    /// Whatever is left when ssh exits.
    pub fn finish(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.line)
    }

    /// Could the partial line still turn out to be a debug line or chatter?
    fn maybe_hidden(&self) -> bool {
        let l = &self.line;
        let starts = |p: &str| {
            let n = l.len().min(p.len());
            l[..n] == p.as_bytes()[..n]
        };
        let debug = starts("debug")
            && l.get(5).is_none_or(|c| (b'1'..=b'3').contains(c))
            && l.get(6).is_none_or(|c| *c == b':');
        let list = self.in_list && (starts(LIST_ENTRY) || starts("\r\n"));
        debug || list || CHATTER.iter().any(|p| starts(p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEND: &str = "debug3: send packet: type 80";
    const REPLY: &str = "debug3: receive packet: type 82";

    #[test]
    fn measures_round_trip() {
        let (mut l, t) = (Link::default(), Instant::now());
        let ms = Duration::from_millis;
        // The server never answers this first request, so it must not shift the timing.
        l.line("debug1: Requesting no-more-sessions@openssh.com", t);
        l.line(SEND, t);
        l.line(SEND, t + ms(2000));
        assert_eq!(l.line(REPLY, t + ms(2042)), Some(Event::Latency(ms(42))));
        assert_eq!(l.line(REPLY, t + ms(2050)), None);
    }

    #[test]
    fn reports_a_stall_once_until_a_reply() {
        let (mut l, t) = (Link::default(), Instant::now());
        let ms = Duration::from_millis;
        l.line(SEND, t);
        assert_eq!(l.tick(t + ms(1000)), None);
        assert_eq!(l.tick(t + ms(1600)), Some(Event::Stalled));
        assert_eq!(l.tick(t + ms(1900)), None);
        assert_eq!(l.line(REPLY, t + ms(3000)), Some(Event::Latency(ms(3000))));
        l.line(SEND, t + ms(5000));
        assert_eq!(l.tick(t + ms(7000)), Some(Event::Stalled));
    }

    #[test]
    fn hides_only_debug_output() {
        let mut f = Filter::new(0);
        let mut seen = Vec::new();
        let out = f.feed(b"OpenSSH_for_Windows_9.5p2\r\ndebug3: send pack", |l| seen.push(l.to_owned()));
        assert!(out.is_empty());
        let out = f.feed(b"et: type 80\r\nConnection closed.\r\ndebugger ready\n", |l| seen.push(l.to_owned()));
        assert_eq!(out, b"Connection closed.\r\ndebugger ready\n");
        assert_eq!(seen, [SEND]);
        // A prompt with no newline shows at once.
        assert_eq!(f.feed(b"Continue? ", |_| ()), b"Continue? ");
    }

    #[test]
    fn hides_the_open_channel_list() {
        let mut f = Filter::new(0);
        let log = b"debug3: channel 0: status: The following connections are open:\r\n  #0 client-session (t4)\r\n\r\nConnection to pi closed.\r\n\r\n  #1 mine\r\n";
        assert_eq!(f.feed(log, |_| ()), b"Connection to pi closed.\r\n\r\n  #1 mine\r\n");
    }

    #[test]
    fn keeps_the_debug_levels_the_user_asked_for() {
        let mut f = Filter::new(1);
        assert_eq!(f.feed(b"debug1: a\ndebug3: b\n", |_| ()), b"debug1: a\n");
    }
}
