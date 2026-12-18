//! Editable hotkeys: actions, key chords, and their text form ("Ctrl+Shift+T").

use std::collections::BTreeMap;

use egui::{Key, Modifiers};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Action {
    NewTab,
    ClosePane,
    NextTab,
    PrevTab,
    RenameTab,
    GotoTab(u8),
    SplitRight,
    SplitDown,
    FocusLeft,
    FocusRight,
    FocusUp,
    FocusDown,
    ResizeLeft,
    ResizeRight,
    ResizeUp,
    ResizeDown,
    Copy,
    Paste,
    ScrollPageUp,
    ScrollPageDown,
    FontBigger,
    FontSmaller,
    FontReset,
    OpenSettings,
    OpenKeybindings,
}

impl Action {
    pub fn all() -> Vec<Action> {
        use Action::*;
        let mut v = vec![NewTab, ClosePane, NextTab, PrevTab, RenameTab];
        v.extend((1..=9).map(GotoTab));
        v.extend([
            SplitRight, SplitDown, FocusLeft, FocusRight, FocusUp, FocusDown, ResizeLeft, ResizeRight, ResizeUp,
            ResizeDown, Copy, Paste, ScrollPageUp, ScrollPageDown, FontBigger, FontSmaller, FontReset,
            OpenSettings, OpenKeybindings,
        ]);
        v
    }

    /// Stable identifier used in config.toml.
    pub fn id(self) -> String {
        use Action::*;
        match self {
            GotoTab(n) => format!("goto_tab_{n}"),
            NewTab => "new_tab".into(),
            ClosePane => "close_pane".into(),
            NextTab => "next_tab".into(),
            PrevTab => "prev_tab".into(),
            RenameTab => "rename_tab".into(),
            SplitRight => "split_right".into(),
            SplitDown => "split_down".into(),
            FocusLeft => "focus_left".into(),
            FocusRight => "focus_right".into(),
            FocusUp => "focus_up".into(),
            FocusDown => "focus_down".into(),
            ResizeLeft => "resize_left".into(),
            ResizeRight => "resize_right".into(),
            ResizeUp => "resize_up".into(),
            ResizeDown => "resize_down".into(),
            Copy => "copy".into(),
            Paste => "paste".into(),
            ScrollPageUp => "scroll_page_up".into(),
            ScrollPageDown => "scroll_page_down".into(),
            FontBigger => "font_bigger".into(),
            FontSmaller => "font_smaller".into(),
            FontReset => "font_reset".into(),
            OpenSettings => "open_settings".into(),
            OpenKeybindings => "open_keybindings".into(),
        }
    }

    pub fn label(self) -> String {
        use Action::*;
        match self {
            GotoTab(n) => format!("Go to tab {n}"),
            NewTab => "New tab".into(),
            ClosePane => "Close pane".into(),
            NextTab => "Next tab".into(),
            PrevTab => "Previous tab".into(),
            RenameTab => "Rename tab".into(),
            SplitRight => "Split side by side".into(),
            SplitDown => "Split top / bottom".into(),
            FocusLeft => "Focus pane left".into(),
            FocusRight => "Focus pane right".into(),
            FocusUp => "Focus pane above".into(),
            FocusDown => "Focus pane below".into(),
            ResizeLeft => "Resize pane left".into(),
            ResizeRight => "Resize pane right".into(),
            ResizeUp => "Resize pane up".into(),
            ResizeDown => "Resize pane down".into(),
            Copy => "Copy selection".into(),
            Paste => "Paste".into(),
            ScrollPageUp => "Scroll up one page".into(),
            ScrollPageDown => "Scroll down one page".into(),
            FontBigger => "Bigger font".into(),
            FontSmaller => "Smaller font".into(),
            FontReset => "Reset font size".into(),
            OpenSettings => "Open settings".into(),
            OpenKeybindings => "Open keybindings".into(),
        }
    }

    pub fn group(self) -> &'static str {
        use Action::*;
        match self {
            NewTab | ClosePane | NextTab | PrevTab | RenameTab | GotoTab(_) => "Tabs",
            SplitRight | SplitDown | FocusLeft | FocusRight | FocusUp | FocusDown | ResizeLeft | ResizeRight
            | ResizeUp | ResizeDown => "Panes",
            Copy | Paste | ScrollPageUp | ScrollPageDown => "Terminal",
            FontBigger | FontSmaller | FontReset | OpenSettings | OpenKeybindings => "Window",
        }
    }
}

/// A key plus the exact modifiers that must be held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chord {
    pub key: Key,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl Chord {
    pub const fn new(key: Key, ctrl: bool, shift: bool, alt: bool) -> Self {
        Self { key, ctrl, shift, alt }
    }

    pub fn from_event(key: Key, m: Modifiers) -> Self {
        Self { key, ctrl: m.ctrl, shift: m.shift, alt: m.alt }
    }

    pub fn matches(&self, key: Key, m: Modifiers) -> bool {
        self.key == key && self.ctrl == m.ctrl && self.shift == m.shift && self.alt == m.alt
    }

    pub fn parse(s: &str) -> Option<Self> {
        let mut c = Chord { key: Key::A, ctrl: false, shift: false, alt: false };
        let mut key = None;
        for part in s.split('+').map(str::trim) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => c.ctrl = true,
                "shift" => c.shift = true,
                "alt" => c.alt = true,
                // "Ctrl++" splits into an empty part: that's the Plus key.
                "" => key = Some(Key::Plus),
                _ => key = Some(Key::from_name(part)?),
            }
        }
        c.key = key?;
        Some(c)
    }

    /// True for keys that are only modifiers (can't be bound alone).
    pub fn is_modifier_key(key: Key) -> bool {
        matches!(
            key,
            Key::ShiftLeft
                | Key::ShiftRight
                | Key::ControlLeft
                | Key::ControlRight
                | Key::AltLeft
                | Key::AltRight
                | Key::SuperLeft
                | Key::SuperRight
        )
    }
}

impl std::fmt::Display for Chord {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.ctrl {
            f.write_str("Ctrl+")?;
        }
        if self.alt {
            f.write_str("Alt+")?;
        }
        if self.shift {
            f.write_str("Shift+")?;
        }
        // Punctuation reads better as its symbol ("Alt+Shift+=" not "Alt+Shift+Equals").
        let sym = if self.key == Key::Minus { "-" } else { self.key.symbol_or_name() };
        let punct = sym.len() == 1 && sym.as_bytes()[0].is_ascii_punctuation();
        f.write_str(if punct { sym } else { self.key.name() })
    }
}

/// Action → chord (an action may be unbound).
#[derive(Clone, Debug, PartialEq)]
pub struct Keybinds(pub BTreeMap<Action, Option<Chord>>);

impl Default for Keybinds {
    fn default() -> Self {
        use Action::*;
        let mut m = BTreeMap::new();
        let mut set = |a, k, ctrl, shift, alt| {
            m.insert(a, Some(Chord::new(k, ctrl, shift, alt)));
        };
        set(NewTab, Key::T, true, true, false);
        set(ClosePane, Key::W, true, true, false);
        set(NextTab, Key::Tab, true, false, false);
        set(PrevTab, Key::Tab, true, true, false);
        set(RenameTab, Key::R, true, true, false);
        let digits = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
        for (i, k) in digits.into_iter().enumerate() {
            set(GotoTab(i as u8 + 1), k, true, false, true);
        }
        set(SplitRight, Key::Equals, false, true, true);
        set(SplitDown, Key::Minus, false, true, true);
        set(FocusLeft, Key::ArrowLeft, false, false, true);
        set(FocusRight, Key::ArrowRight, false, false, true);
        set(FocusUp, Key::ArrowUp, false, false, true);
        set(FocusDown, Key::ArrowDown, false, false, true);
        set(ResizeLeft, Key::ArrowLeft, false, true, true);
        set(ResizeRight, Key::ArrowRight, false, true, true);
        set(ResizeUp, Key::ArrowUp, false, true, true);
        set(ResizeDown, Key::ArrowDown, false, true, true);
        set(Copy, Key::C, true, true, false);
        set(Paste, Key::V, true, true, false);
        set(ScrollPageUp, Key::PageUp, false, true, false);
        set(ScrollPageDown, Key::PageDown, false, true, false);
        set(FontBigger, Key::Equals, true, false, false);
        set(FontSmaller, Key::Minus, true, false, false);
        set(FontReset, Key::Num0, true, false, false);
        set(OpenSettings, Key::Comma, true, false, false);
        set(OpenKeybindings, Key::K, true, true, false);
        Keybinds(m)
    }
}

impl Keybinds {
    pub fn get(&self, a: Action) -> Option<Chord> {
        self.0.get(&a).copied().flatten()
    }

    pub fn set(&mut self, a: Action, c: Option<Chord>) {
        self.0.insert(a, c);
    }

    pub fn find(&self, key: Key, m: Modifiers) -> Option<Action> {
        self.0.iter().find(|(_, c)| c.is_some_and(|c| c.matches(key, m))).map(|(a, _)| *a)
    }

    /// Other actions already using this chord.
    pub fn conflicts(&self, a: Action, c: Chord) -> Vec<Action> {
        self.0.iter().filter(|(b, bc)| **b != a && **bc == Some(c)).map(|(b, _)| *b).collect()
    }

    /// Defaults, overridden by entries from config ("" = unbound).
    pub fn from_config(map: &BTreeMap<String, String>) -> Self {
        let mut kb = Self::default();
        for a in Action::all() {
            if let Some(s) = map.get(&a.id()) {
                if s.trim().is_empty() {
                    kb.set(a, None);
                } else if let Some(c) = Chord::parse(s) {
                    kb.set(a, Some(c));
                }
            }
        }
        kb
    }

    /// Only the bindings that differ from the defaults.
    pub fn to_config(&self) -> BTreeMap<String, String> {
        let defaults = Self::default();
        Action::all()
            .into_iter()
            .filter(|a| self.get(*a) != defaults.get(*a))
            .map(|a| (a.id(), self.get(a).map(|c| c.to_string()).unwrap_or_default()))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chord_text_round_trip() {
        for (_, c) in Keybinds::default().0 {
            let c = c.unwrap();
            assert_eq!(Chord::parse(&c.to_string()), Some(c), "{c}");
        }
        assert_eq!(Chord::parse("ctrl+shift+t"), Some(Chord::new(Key::T, true, true, false)));
        assert_eq!(Chord::parse("Ctrl+Bogus"), None);
    }

    #[test]
    fn config_round_trip_and_conflicts() {
        let mut kb = Keybinds::default();
        assert!(kb.to_config().is_empty());
        kb.set(Action::NewTab, Some(Chord::new(Key::N, true, false, false)));
        kb.set(Action::Paste, None);
        let cfg = kb.to_config();
        assert_eq!(cfg.len(), 2);
        assert_eq!(Keybinds::from_config(&cfg), kb);
        let w = Chord::new(Key::W, true, true, false);
        assert_eq!(kb.conflicts(Action::NewTab, w), vec![Action::ClosePane]);
        assert_eq!(kb.find(Key::N, Modifiers::CTRL), Some(Action::NewTab));
    }
}
