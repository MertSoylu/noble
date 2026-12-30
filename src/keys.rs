//! Key chords, actions and the key map (prefix + direct shortcuts).

use std::collections::{HashMap, HashSet};
use std::fmt;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::config::KeysCfg;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub code: KeyCode,
    pub mods: KeyModifiers,
}

/// The key a legacy terminal sends for the same press, for NOBLE's own screens and bindings. With the kitty flags NOBLE
/// pushes (`main::enter_terminal`), Ctrl+i, Ctrl+m and Ctrl+[ arrive as `Char` with CONTROL, where legacy input sent
/// Tab, Enter and Esc (the same bytes), so they get those keys back and match as they always did. Ctrl+h needs no
/// change: legacy crossterm reads 0x08 as `Char('h')` with CONTROL too. A pane keeps the event as it came (the kitty
/// form is told apart by `term::input::encode_key`), so this is applied to NOBLE's input only.
pub fn legacy_key(mut ev: KeyEvent) -> KeyEvent {
    // Shift is dropped as legacy input drops it. Alt keeps its meaning, and AltGr (Ctrl+Alt) is never folded.
    let ctrl_only = ev.modifiers.contains(KeyModifiers::CONTROL)
        && !ev.modifiers.intersects(KeyModifiers::ALT | KeyModifiers::SUPER | KeyModifiers::HYPER | KeyModifiers::META);
    if !ctrl_only {
        return ev;
    }
    let code = match ev.code {
        KeyCode::Char('i' | 'I') => KeyCode::Tab,
        KeyCode::Char('m' | 'M') => KeyCode::Enter,
        KeyCode::Char('[') => KeyCode::Esc,
        _ => return ev,
    };
    ev.code = code;
    ev.modifiers = KeyModifiers::NONE;
    ev
}

impl Chord {
    pub fn new(code: KeyCode, mods: KeyModifiers) -> Self {
        Self { code, mods }.normalized()
    }

    pub fn from_event(ev: &KeyEvent) -> Self {
        Self::new(ev.code, ev.modifiers)
    }

    /// For character keys the SHIFT info is carried by the character itself
    /// ("A", "|"), so it is dropped when matching.
    ///
    /// The same key has two shapes. Legacy input sends Ctrl+C as `Char('C')`, Ctrl+Shift+C as `Char('C')` with
    /// CONTROL|SHIFT, and Alt+Shift+x as `ESC X`. The kitty protocol sends `Char('c')` with CONTROL|SHIFT
    /// (`CSI 99 ; 6 u`) and `Char('x')` with ALT|SHIFT (`CSI 120 ; 4 u`). Both shapes give one chord: with Ctrl the
    /// letter is lower case (Ctrl+Shift is Ctrl), and with Shift (also with Alt) it is upper case, as legacy input
    /// has it: so `shift+a` in the config is the key that types `A`, not the plain `a`.
    fn normalized(mut self) -> Self {
        self.mods &= KeyModifiers::SHIFT | KeyModifiers::CONTROL | KeyModifiers::ALT;
        if let KeyCode::Char(c) = self.code {
            let shift = self.mods.contains(KeyModifiers::SHIFT);
            self.mods.remove(KeyModifiers::SHIFT);
            // A symbol produced with AltGr (Ctrl+Alt, Windows only: see `is_altgr_char`) counts as a plain character.
            if crate::term::input::is_altgr_char(self.mods, c) {
                self.mods = KeyModifiers::NONE;
            }
            let ctrl = self.mods.contains(KeyModifiers::CONTROL);
            if ctrl && c.is_ascii_uppercase() {
                self.code = KeyCode::Char(c.to_ascii_lowercase());
            } else if !ctrl && shift && c.is_ascii_lowercase() {
                self.code = KeyCode::Char(c.to_ascii_uppercase());
            }
        }
        if self.code == KeyCode::Tab && self.mods.contains(KeyModifiers::SHIFT) {
            self.code = KeyCode::BackTab;
        }
        if self.code == KeyCode::BackTab {
            self.mods.remove(KeyModifiers::SHIFT);
        }
        self
    }

    /// Parses texts like "ctrl+a", "alt+1", "shift+up", "|", "space", "f5".
    pub fn parse(text: &str) -> Option<Chord> {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        // "+" alone can be a key; also support spellings like "ctrl++".
        let (mod_part, key_part) = if text == "+" {
            ("", "+")
        } else if let Some(stripped) = text.strip_suffix("++") {
            (stripped, "+")
        } else {
            match text.rfind('+') {
                Some(i) => (&text[..i], &text[i + 1..]),
                None => ("", text),
            }
        };
        let mut mods = KeyModifiers::NONE;
        for m in mod_part.split('+').filter(|m| !m.is_empty()) {
            match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "c" => mods |= KeyModifiers::CONTROL,
                "alt" | "meta" | "m" | "opt" => mods |= KeyModifiers::ALT,
                "shift" | "s" => mods |= KeyModifiers::SHIFT,
                _ => return None,
            }
        }
        let lower = key_part.to_ascii_lowercase();
        let code = match lower.as_str() {
            "space" => KeyCode::Char(' '),
            "enter" | "return" => KeyCode::Enter,
            "esc" | "escape" => KeyCode::Esc,
            "tab" => KeyCode::Tab,
            "backtab" => KeyCode::BackTab,
            "backspace" | "bs" => KeyCode::Backspace,
            "delete" | "del" => KeyCode::Delete,
            "insert" | "ins" => KeyCode::Insert,
            "up" => KeyCode::Up,
            "down" => KeyCode::Down,
            "left" => KeyCode::Left,
            "right" => KeyCode::Right,
            "home" => KeyCode::Home,
            "end" => KeyCode::End,
            "pageup" | "pgup" => KeyCode::PageUp,
            "pagedown" | "pgdn" => KeyCode::PageDown,
            f if f.len() >= 2 && f.starts_with('f') && f[1..].parse::<u8>().is_ok() => KeyCode::F(f[1..].parse().ok()?),
            _ => {
                let mut chars = key_part.chars();
                let c = chars.next()?;
                if chars.next().is_some() {
                    return None;
                }
                KeyCode::Char(c)
            }
        };
        // ctrl+alt with a non-letter is how Windows reports AltGr, so such a chord is matched as the plain
        // character (`normalized`): `ctrl+alt+1` would quietly become `1` and take that key from every
        // shell. It is refused instead, on every platform alike (configs are shared). A letter is refused only
        // where the layout types it with AltGr (`is_altgr_char`, Windows).
        if let KeyCode::Char(c) = code
            && mods.contains(KeyModifiers::CONTROL | KeyModifiers::ALT)
            && (!c.is_ascii_alphabetic() || crate::term::input::is_altgr_char(mods, c))
        {
            return None;
        }
        Some(Chord::new(code, mods))
    }
}

impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts: Vec<String> = Vec::new();
        if self.mods.contains(KeyModifiers::CONTROL) {
            parts.push("ctrl".into());
        }
        if self.mods.contains(KeyModifiers::ALT) {
            parts.push("alt".into());
        }
        if self.mods.contains(KeyModifiers::SHIFT) {
            parts.push("shift".into());
        }
        let key = match self.code {
            KeyCode::Char(' ') => "space".into(),
            KeyCode::Char(c) => c.to_string(),
            KeyCode::Enter => "enter".into(),
            KeyCode::Esc => "esc".into(),
            KeyCode::Tab => "tab".into(),
            KeyCode::BackTab => "shift+tab".into(),
            KeyCode::Backspace => "bksp".into(),
            KeyCode::Delete => "del".into(),
            KeyCode::Insert => "ins".into(),
            KeyCode::Up => "↑".into(),
            KeyCode::Down => "↓".into(),
            KeyCode::Left => "←".into(),
            KeyCode::Right => "→".into(),
            KeyCode::Home => "home".into(),
            KeyCode::End => "end".into(),
            KeyCode::PageUp => "pgup".into(),
            KeyCode::PageDown => "pgdn".into(),
            KeyCode::F(n) => format!("f{n}"),
            _ => "?".into(),
        };
        parts.push(key);
        write!(f, "{}", parts.join("+"))
    }
}

impl Chord {
    /// The spelling `Chord::parse` reads back, as written to `config.toml` (the display uses arrows
    /// and "bksp", which the parser does not know).
    pub fn config_name(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if self.mods.contains(KeyModifiers::CONTROL) {
            parts.push("ctrl");
        }
        if self.mods.contains(KeyModifiers::ALT) {
            parts.push("alt");
        }
        if self.mods.contains(KeyModifiers::SHIFT) || self.code == KeyCode::BackTab {
            parts.push("shift");
        }
        let key = match self.code {
            KeyCode::Char(' ') => "space".to_string(),
            KeyCode::Char(c) => c.to_string(),
            KeyCode::Enter => "enter".into(),
            KeyCode::Esc => "esc".into(),
            KeyCode::Tab | KeyCode::BackTab => "tab".into(),
            KeyCode::Backspace => "backspace".into(),
            KeyCode::Delete => "delete".into(),
            KeyCode::Insert => "insert".into(),
            KeyCode::Up => "up".into(),
            KeyCode::Down => "down".into(),
            KeyCode::Left => "left".into(),
            KeyCode::Right => "right".into(),
            KeyCode::Home => "home".into(),
            KeyCode::End => "end".into(),
            KeyCode::PageUp => "pageup".into(),
            KeyCode::PageDown => "pagedown".into(),
            KeyCode::F(n) => format!("f{n}"),
            _ => "?".into(),
        };
        parts.push(&key);
        parts.join("+")
    }
}

/// The chords bound to `action` in `map`, the shortest spelling first.
pub fn chords_of(map: &HashMap<Chord, Action>, action: Action) -> Vec<Chord> {
    let mut v: Vec<Chord> = map.iter().filter(|(_, a)| **a == action).map(|(k, _)| *k).collect();
    v.sort_by_key(|k| {
        let s = k.to_string();
        (s.chars().count(), s)
    });
    v
}

/// All actions of the app. Known in the config by their snake_case names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Bridge,
    System,
    Settings,
    NewTab,
    CloseTab,
    ReopenTab,
    NextTab,
    PrevTab,
    LastTab,
    GoTab(u8),
    SplitRight,
    SplitDown,
    ClosePane,
    Zoom,
    EqualizePanes,
    SwapPane,
    SwapPanePrev,
    SwapLeft,
    SwapRight,
    SwapUp,
    SwapDown,
    MoveEdgeLeft,
    MoveEdgeRight,
    MoveEdgeUp,
    MoveEdgeDown,
    RotatePanes,
    RotatePanesBack,
    FlipSplit,
    MovePaneToTab,
    FocusLeft,
    FocusRight,
    FocusUp,
    FocusDown,
    FocusNext,
    ResizeLeft,
    ResizeRight,
    ResizeUp,
    ResizeDown,
    Palette,
    Help,
    Quit,
    ReloadConfig,
    OpenConfig,
    CycleTheme,
    RefreshAi,
    RescanProjects,
    RenameTab,
    SaveWorkspace,
    ScrollUp,
    ScrollDown,
    Search,
    AddProjectFolder,
    AddProject,
    RemoveProject,
    SendPrefix,
    MoveTabLeft,
    MoveTabRight,
    PaneMenu,
    Update,
    DismissUpdate,
    Passthrough,
    JumpToAgent,
    AgentInbox,
    OpenLink,
    EnableHooks,
    DismissHooksOffer,
    Notifications,
    FocusMode,
    PrevCommand,
    NextCommand,
    CopyLastOutput,
    SendLastOutput,
    IntroduceAgents,
    StartDuel,
    CompareDuel,
    EndDuel,
}

impl Action {
    pub const ALL: [Action; 84] = [
        Action::Bridge,
        Action::System,
        Action::Settings,
        Action::NewTab,
        Action::CloseTab,
        Action::ReopenTab,
        Action::NextTab,
        Action::PrevTab,
        Action::LastTab,
        Action::GoTab(1),
        Action::GoTab(2),
        Action::GoTab(3),
        Action::GoTab(4),
        Action::GoTab(5),
        Action::GoTab(6),
        Action::GoTab(7),
        Action::GoTab(8),
        Action::GoTab(9),
        Action::SplitRight,
        Action::SplitDown,
        Action::ClosePane,
        Action::Zoom,
        Action::EqualizePanes,
        Action::SwapPane,
        Action::SwapPanePrev,
        Action::SwapLeft,
        Action::SwapRight,
        Action::SwapUp,
        Action::SwapDown,
        Action::MoveEdgeLeft,
        Action::MoveEdgeRight,
        Action::MoveEdgeUp,
        Action::MoveEdgeDown,
        Action::RotatePanes,
        Action::RotatePanesBack,
        Action::FlipSplit,
        Action::MovePaneToTab,
        Action::FocusLeft,
        Action::FocusRight,
        Action::FocusUp,
        Action::FocusDown,
        Action::FocusNext,
        Action::ResizeLeft,
        Action::ResizeRight,
        Action::ResizeUp,
        Action::ResizeDown,
        Action::Palette,
        Action::Help,
        Action::Quit,
        Action::ReloadConfig,
        Action::OpenConfig,
        Action::CycleTheme,
        Action::RefreshAi,
        Action::RescanProjects,
        Action::RenameTab,
        Action::SaveWorkspace,
        Action::ScrollUp,
        Action::ScrollDown,
        Action::Search,
        Action::AddProjectFolder,
        Action::AddProject,
        Action::RemoveProject,
        Action::SendPrefix,
        Action::MoveTabLeft,
        Action::MoveTabRight,
        Action::PaneMenu,
        Action::Update,
        Action::DismissUpdate,
        Action::Passthrough,
        Action::JumpToAgent,
        Action::AgentInbox,
        Action::OpenLink,
        Action::EnableHooks,
        Action::DismissHooksOffer,
        Action::Notifications,
        Action::FocusMode,
        Action::PrevCommand,
        Action::NextCommand,
        Action::CopyLastOutput,
        Action::SendLastOutput,
        Action::IntroduceAgents,
        Action::StartDuel,
        Action::CompareDuel,
        Action::EndDuel,
    ];

    pub fn id(&self) -> String {
        match self {
            Action::GoTab(n) => format!("tab_{n}"),
            other => {
                let s = match other {
                    Action::Bridge => "bridge",
                    Action::System => "system",
                    Action::Settings => "settings",
                    Action::NewTab => "new_tab",
                    Action::CloseTab => "close_tab",
                    Action::ReopenTab => "reopen_tab",
                    Action::NextTab => "next_tab",
                    Action::PrevTab => "prev_tab",
                    Action::LastTab => "last_tab",
                    Action::SplitRight => "split_right",
                    Action::SplitDown => "split_down",
                    Action::ClosePane => "close_pane",
                    Action::Zoom => "zoom",
                    Action::EqualizePanes => "equalize_panes",
                    Action::SwapPane => "swap_pane",
                    Action::SwapPanePrev => "swap_pane_prev",
                    Action::SwapLeft => "swap_pane_left",
                    Action::SwapRight => "swap_pane_right",
                    Action::SwapUp => "swap_pane_up",
                    Action::SwapDown => "swap_pane_down",
                    Action::MoveEdgeLeft => "move_pane_left_edge",
                    Action::MoveEdgeRight => "move_pane_right_edge",
                    Action::MoveEdgeUp => "move_pane_top_edge",
                    Action::MoveEdgeDown => "move_pane_bottom_edge",
                    Action::RotatePanes => "rotate_panes",
                    Action::RotatePanesBack => "rotate_panes_back",
                    Action::FlipSplit => "flip_split",
                    Action::MovePaneToTab => "move_pane_to_tab",
                    Action::FocusLeft => "focus_left",
                    Action::FocusRight => "focus_right",
                    Action::FocusUp => "focus_up",
                    Action::FocusDown => "focus_down",
                    Action::FocusNext => "focus_next",
                    Action::ResizeLeft => "resize_left",
                    Action::ResizeRight => "resize_right",
                    Action::ResizeUp => "resize_up",
                    Action::ResizeDown => "resize_down",
                    Action::Palette => "palette",
                    Action::Help => "help",
                    Action::Quit => "quit",
                    Action::ReloadConfig => "reload_config",
                    Action::OpenConfig => "open_config",
                    Action::CycleTheme => "cycle_theme",
                    Action::RefreshAi => "refresh_ai",
                    Action::RescanProjects => "rescan_projects",
                    Action::RenameTab => "rename_tab",
                    Action::SaveWorkspace => "save_workspace",
                    Action::ScrollUp => "scroll_up",
                    Action::ScrollDown => "scroll_down",
                    Action::Search => "search",
                    Action::AddProjectFolder => "add_project_folder",
                    Action::AddProject => "add_project",
                    Action::RemoveProject => "remove_project",
                    Action::SendPrefix => "send_prefix",
                    Action::MoveTabLeft => "move_tab_left",
                    Action::MoveTabRight => "move_tab_right",
                    Action::PaneMenu => "pane_menu",
                    Action::Update => "update",
                    Action::DismissUpdate => "dismiss_update",
                    Action::Passthrough => "passthrough",
                    Action::JumpToAgent => "jump_to_agent",
                    Action::AgentInbox => "agent_inbox",
                    Action::OpenLink => "open_link",
                    Action::EnableHooks => "enable_hooks",
                    Action::DismissHooksOffer => "dismiss_hooks_offer",
                    Action::Notifications => "notifications",
                    Action::FocusMode => "focus_mode",
                    Action::PrevCommand => "prev_command",
                    Action::NextCommand => "next_command",
                    Action::CopyLastOutput => "copy_last_output",
                    Action::SendLastOutput => "send_last_output",
                    Action::IntroduceAgents => "introduce_agents",
                    Action::StartDuel => "start_duel",
                    Action::CompareDuel => "compare_duel",
                    Action::EndDuel => "end_duel",
                    Action::GoTab(_) => unreachable!(),
                };
                s.to_string()
            }
        }
    }

    pub fn from_id(id: &str) -> Option<Action> {
        let id = id.trim().to_ascii_lowercase().replace('-', "_");
        Action::ALL.iter().copied().find(|a| a.id() == id)
    }

    /// The title shown in the palette and the help screen.
    pub fn title(&self) -> String {
        match self {
            Action::Bridge => "Go Home".into(),
            Action::System => "Open System Monitor".into(),
            Action::Settings => "Open Settings".into(),
            Action::NewTab => "New Terminal Tab".into(),
            Action::CloseTab => "Close Tab".into(),
            Action::ReopenTab => "Reopen Closed Tab".into(),
            Action::NextTab => "Next Tab".into(),
            Action::PrevTab => "Previous Tab".into(),
            Action::LastTab => "Last Tab".into(),
            Action::GoTab(n) => format!("Go to Tab {n}"),
            Action::SplitRight => "Split Pane Right".into(),
            Action::SplitDown => "Split Pane Down".into(),
            Action::ClosePane => "Close Pane".into(),
            Action::Zoom => "Zoom / Restore Pane".into(),
            Action::EqualizePanes => "Equalize Splits".into(),
            Action::SwapPane => "Swap With Next Pane".into(),
            Action::SwapPanePrev => "Swap With Previous Pane".into(),
            Action::SwapLeft => "Swap Pane Left".into(),
            Action::SwapRight => "Swap Pane Right".into(),
            Action::SwapUp => "Swap Pane Up".into(),
            Action::SwapDown => "Swap Pane Down".into(),
            Action::MoveEdgeLeft => "Move Pane to Left Edge".into(),
            Action::MoveEdgeRight => "Move Pane to Right Edge".into(),
            Action::MoveEdgeUp => "Move Pane to Top Edge".into(),
            Action::MoveEdgeDown => "Move Pane to Bottom Edge".into(),
            Action::RotatePanes => "Rotate Panes Forward".into(),
            Action::RotatePanesBack => "Rotate Panes Backward".into(),
            Action::FlipSplit => "Flip Split (side by side ↔ stacked)".into(),
            Action::MovePaneToTab => "Move Pane to New Tab".into(),
            Action::FocusLeft => "Focus Pane Left".into(),
            Action::FocusRight => "Focus Pane Right".into(),
            Action::FocusUp => "Focus Pane Up".into(),
            Action::FocusDown => "Focus Pane Down".into(),
            Action::FocusNext => "Focus Next Pane".into(),
            Action::ResizeLeft => "Move Divider Left".into(),
            Action::ResizeRight => "Move Divider Right".into(),
            Action::ResizeUp => "Move Divider Up".into(),
            Action::ResizeDown => "Move Divider Down".into(),
            Action::Palette => "Command Palette".into(),
            Action::Help => "Keyboard Reference".into(),
            Action::Quit => "Quit NOBLE".into(),
            Action::ReloadConfig => "Reload Config".into(),
            Action::OpenConfig => "Edit Config File".into(),
            Action::CycleTheme => "Cycle Theme".into(),
            Action::RefreshAi => "Refresh AI Quotas".into(),
            Action::RescanProjects => "Rescan Projects".into(),
            Action::RenameTab => "Rename Tab".into(),
            Action::SaveWorkspace => "Save Workspace Snapshot".into(),
            Action::ScrollUp => "Scroll Up (page)".into(),
            Action::ScrollDown => "Scroll Down (page)".into(),
            Action::Search => "Search Scrollback".into(),
            Action::AddProjectFolder => "Add Project or Folder…".into(),
            Action::AddProject => "Add One Project…".into(),
            Action::RemoveProject => "Remove Selected Project from List".into(),
            Action::SendPrefix => "Send Prefix Key to Shell".into(),
            Action::MoveTabLeft => "Move Tab Left".into(),
            Action::MoveTabRight => "Move Tab Right".into(),
            Action::PaneMenu => "Pane Menu (copy path, open folder…)".into(),
            Action::Update => "Update NOBLE".into(),
            Action::DismissUpdate => "Dismiss Update Notice".into(),
            Action::Passthrough => "Pass Keys to the App".into(),
            Action::JumpToAgent => "Jump to Waiting Agent".into(),
            Action::AgentInbox => "Agent Inbox".into(),
            Action::OpenLink => "Open Link on Screen".into(),
            Action::EnableHooks => "Enable Agent Status Hooks".into(),
            Action::DismissHooksOffer => "Dismiss Agent Status Offer".into(),
            Action::Notifications => "Show Notifications".into(),
            Action::FocusMode => "Toggle Focus Mode".into(),
            Action::PrevCommand => "Jump to Previous Command".into(),
            Action::NextCommand => "Jump to Next Command".into(),
            Action::CopyLastOutput => "Copy Last Output".into(),
            Action::SendLastOutput => "Send Last Output to Agent".into(),
            Action::IntroduceAgents => "Introduce Agents to Each Other".into(),
            Action::StartDuel => "Start Agent Duel…".into(),
            Action::CompareDuel => "Compare Agent Duel".into(),
            Action::EndDuel => "End Agent Duel…".into(),
        }
    }

    /// Group label in the palette.
    pub fn group(&self) -> &'static str {
        match self {
            Action::Bridge
            | Action::System
            | Action::Settings
            | Action::Palette
            | Action::Help
            | Action::JumpToAgent
            | Action::AgentInbox => "NAV",
            Action::NewTab
            | Action::CloseTab
            | Action::ReopenTab
            | Action::NextTab
            | Action::PrevTab
            | Action::LastTab
            | Action::GoTab(_)
            | Action::RenameTab
            | Action::MoveTabLeft
            | Action::MoveTabRight => "TAB",
            Action::SplitRight
            | Action::SplitDown
            | Action::ClosePane
            | Action::Zoom
            | Action::EqualizePanes
            | Action::SwapPane
            | Action::SwapPanePrev
            | Action::SwapLeft
            | Action::SwapRight
            | Action::SwapUp
            | Action::SwapDown
            | Action::MoveEdgeLeft
            | Action::MoveEdgeRight
            | Action::MoveEdgeUp
            | Action::MoveEdgeDown
            | Action::RotatePanes
            | Action::RotatePanesBack
            | Action::FlipSplit
            | Action::MovePaneToTab
            | Action::FocusLeft
            | Action::FocusRight
            | Action::FocusUp
            | Action::FocusDown
            | Action::FocusNext
            | Action::ResizeLeft
            | Action::ResizeRight
            | Action::ResizeUp
            | Action::ResizeDown
            | Action::ScrollUp
            | Action::ScrollDown
            | Action::Search
            | Action::FocusMode
            | Action::SendPrefix
            | Action::PaneMenu
            | Action::Passthrough
            | Action::PrevCommand
            | Action::NextCommand
            | Action::CopyLastOutput
            | Action::SendLastOutput
            | Action::IntroduceAgents
            | Action::OpenLink => "PANE",
            _ => "SYS",
        }
    }
}

/// Default direct shortcuts that bash, zsh and fish (and readline in general) use at the prompt:
/// alt+. last argument, alt+t transpose words, alt+s sudo (fish) / spelling (zsh), alt+p pager (fish) /
/// history search (bash). With `keys.shell_first` they reach the app in a pane; elsewhere they still work.
pub const SHELL_KEYS: [&str; 5] = ["alt+.", "alt+,", "alt+t", "alt+s", "alt+p"];

pub struct Keymap {
    pub prefix: Chord,
    pub prefix_map: HashMap<Chord, Action>,
    pub direct_map: HashMap<Chord, Action>,
    /// Direct shortcuts left to the app in a terminal pane (`SHELL_KEYS` not rebound by the user).
    pub shell_first: HashSet<Chord>,
    /// Invalid entries in the config (shown to the user).
    pub warnings: Vec<String>,
}

fn c(s: &str) -> Chord {
    Chord::parse(s).expect("valid default chord")
}

pub fn default_prefix_bindings() -> Vec<(Chord, Action)> {
    let mut v = vec![
        (c("t"), Action::NewTab),
        (c("c"), Action::NewTab),
        (c("X"), Action::CloseTab),
        (c("T"), Action::ReopenTab),
        (c("n"), Action::NextTab),
        (c("p"), Action::PrevTab),
        (c("l"), Action::LastTab),
        (c("0"), Action::Bridge),
        (c("b"), Action::Bridge),
        (c("m"), Action::System),
        (c("S"), Action::Settings),
        (c("v"), Action::SplitRight),
        (c("|"), Action::SplitRight),
        (c("s"), Action::SplitDown),
        (c("-"), Action::SplitDown),
        (c("x"), Action::ClosePane),
        (c("z"), Action::Zoom),
        (c("="), Action::EqualizePanes),
        (c("}"), Action::SwapPane),
        (c("{"), Action::SwapPanePrev),
        (c("alt+left"), Action::SwapLeft),
        (c("alt+right"), Action::SwapRight),
        (c("alt+up"), Action::SwapUp),
        (c("alt+down"), Action::SwapDown),
        (c("ctrl+left"), Action::MoveEdgeLeft),
        (c("ctrl+right"), Action::MoveEdgeRight),
        (c("ctrl+up"), Action::MoveEdgeUp),
        (c("ctrl+down"), Action::MoveEdgeDown),
        (c("ctrl+o"), Action::RotatePanes),
        (c("alt+o"), Action::RotatePanesBack),
        (c("F"), Action::FlipSplit),
        (c("!"), Action::MovePaneToTab),
        (c("left"), Action::FocusLeft),
        (c("right"), Action::FocusRight),
        (c("up"), Action::FocusUp),
        (c("down"), Action::FocusDown),
        (c("o"), Action::FocusNext),
        (c("shift+left"), Action::ResizeLeft),
        (c("shift+right"), Action::ResizeRight),
        (c("shift+up"), Action::ResizeUp),
        (c("shift+down"), Action::ResizeDown),
        (c("H"), Action::ResizeLeft),
        (c("L"), Action::ResizeRight),
        (c("K"), Action::ResizeUp),
        (c("J"), Action::ResizeDown),
        (c(":"), Action::Palette),
        (c("space"), Action::Palette),
        (c("?"), Action::Help),
        (c("q"), Action::Quit),
        (c("r"), Action::ReloadConfig),
        (c(","), Action::RenameTab),
        (c("<"), Action::MoveTabLeft),
        (c(">"), Action::MoveTabRight),
        (c("."), Action::PaneMenu),
        (c("w"), Action::SaveWorkspace),
        (c("pgup"), Action::ScrollUp),
        (c("["), Action::ScrollUp),
        (c("pgdn"), Action::ScrollDown),
        (c("]"), Action::ScrollDown),
        (c("/"), Action::Search),
        (c("f"), Action::FocusMode),
        (c("i"), Action::Passthrough),
        (c("a"), Action::JumpToAgent),
        (c("I"), Action::AgentInbox),
        (c("u"), Action::OpenLink),
        (c("y"), Action::SendLastOutput),
    ];
    for n in 1..=9u8 {
        v.push((Chord::new(KeyCode::Char((b'0' + n) as char), KeyModifiers::NONE), Action::GoTab(n)));
    }
    v
}

pub fn default_direct_bindings() -> Vec<(Chord, Action)> {
    let mut v = vec![
        (c("alt+0"), Action::Bridge),
        (c("alt+t"), Action::NewTab),
        (c("alt+p"), Action::Palette),
        (c("alt+m"), Action::System),
        (c("alt+s"), Action::Settings),
        (c("alt+z"), Action::Zoom),
        (c("alt+o"), Action::FocusNext),
        (c("alt+."), Action::NextTab),
        (c("alt+,"), Action::PrevTab),
        (c("shift+pgup"), Action::ScrollUp),
        (c("shift+pgdn"), Action::ScrollDown),
    ];
    for n in 1..=9u8 {
        v.push((Chord::new(KeyCode::Char((b'0' + n) as char), KeyModifiers::ALT), Action::GoTab(n)));
    }
    v
}

/// A key spelled with both ctrl and alt (see `Chord::parse`, which refuses those on a non-letter).
fn is_altgr_spelling(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    let mods: Vec<&str> = lower.rsplit_once('+').map(|(m, _)| m.split('+').collect()).unwrap_or_default();
    let has = |names: &[&str]| mods.iter().any(|m| names.contains(m));
    has(&["ctrl", "control", "c"]) && has(&["alt", "meta", "m", "opt"])
}

impl Keymap {
    pub fn from_config(cfg: &KeysCfg) -> Keymap {
        let mut warnings = Vec::new();
        let prefix = Chord::parse(&cfg.prefix).unwrap_or_else(|| {
            warnings.push(format!("invalid prefix '{}', using ctrl+a", cfg.prefix));
            c("ctrl+a")
        });
        let mut prefix_map: HashMap<Chord, Action> = default_prefix_bindings().into_iter().collect();
        let mut direct_map: HashMap<Chord, Action> = default_direct_bindings().into_iter().collect();
        for (map, user, label) in
            [(&mut prefix_map, &cfg.prefix_bindings, "prefix"), (&mut direct_map, &cfg.direct_bindings, "direct")]
        {
            for (key, action) in user {
                match (Chord::parse(key), action.trim()) {
                    (Some(chord), "none" | "") => {
                        map.remove(&chord);
                    }
                    (Some(chord), id) => match Action::from_id(id) {
                        Some(a) => {
                            map.insert(chord, a);
                        }
                        None => warnings.push(format!("{label} binding '{key}': unknown action '{id}'")),
                    },
                    (None, _) if is_altgr_spelling(key) => warnings.push(format!(
                        "{label} binding '{key}': ctrl+alt with a non-letter is AltGr on Windows; use another key"
                    )),
                    (None, _) => warnings.push(format!("{label} binding: cannot parse key '{key}'")),
                }
            }
        }
        // The prefix chord cannot be in the direct map, or the prefix could never be set.
        direct_map.remove(&prefix);
        // A shell key the user bound on purpose stays NOBLE's in terminals too.
        let user: HashSet<Chord> = cfg.direct_bindings.keys().filter_map(|k| Chord::parse(k)).collect();
        let shell_first = if cfg.shell_first {
            SHELL_KEYS.iter().map(|k| c(k)).filter(|k| !user.contains(k)).collect()
        } else {
            HashSet::new()
        };
        Keymap { prefix, prefix_map, direct_map, shell_first, warnings }
    }

    /// The shortest shortcut of an action (for the palette hint).
    pub fn hint(&self, action: Action) -> Option<String> {
        self.hint_where(action, |_| true)
    }

    /// The shortest shortcut that works in a terminal pane: no shell key, and with the pane's keys
    /// `locked` no direct shortcut at all.
    pub fn term_hint(&self, action: Action, locked: bool) -> Option<String> {
        self.hint_where(action, |k| !locked && !self.shell_first.contains(k))
    }

    /// The key that follows the prefix for an action (the shortest, punctuation that reads as such last; a tie goes
    /// to the default binding order, so "t" wins over "c" for a new tab). `None` when the action has no prefix
    /// binding.
    pub fn prefix_key(&self, action: Action) -> Option<String> {
        let order: Vec<Chord> = default_prefix_bindings().into_iter().map(|(k, _)| k).collect();
        self.prefix_map
            .iter()
            .filter(|(_, a)| **a == action)
            .map(|(k, _)| (k.to_string(), order.iter().position(|d| d == k).unwrap_or(usize::MAX)))
            .min_by_key(|(s, pos)| (reads_as_punctuation(s), s.chars().count(), *pos, s.clone()))
            .map(|(s, _)| s)
    }

    /// The keys bound to `GoTab(1..=9)` in the prefix or the direct map (the shortest per tab), in tab order.
    pub fn tab_keys(&self, prefix: bool) -> Vec<(u8, String)> {
        let map = if prefix { &self.prefix_map } else { &self.direct_map };
        (1..=9)
            .filter_map(|n| {
                map.iter()
                    .filter(|(_, a)| **a == Action::GoTab(n))
                    .map(|(k, _)| k.to_string())
                    .min_by_key(|s| (s.len(), s.clone()))
                    .map(|k| (n, k))
            })
            .collect()
    }

    /// "alt+1 … 9" when the nine tab keys share one stem (`<stem>1` … `<stem>9`), as the defaults do;
    /// `None` for rebound, partial or extra tab keys, which are then listed one by one.
    pub fn tab_range(&self, prefix: bool) -> Option<String> {
        let map = if prefix { &self.prefix_map } else { &self.direct_map };
        let bound = map.values().filter(|a| matches!(a, Action::GoTab(_))).count();
        let keys = self.tab_keys(prefix);
        let stem = keys.first()?.1.strip_suffix('1')?.to_string();
        let uniform = bound == 9 && keys.len() == 9 && keys.iter().all(|(n, k)| *k == format!("{stem}{n}"));
        uniform.then(|| format!("{stem}1 … 9"))
    }

    fn hint_where(&self, action: Action, direct_ok: impl Fn(&Chord) -> bool) -> Option<String> {
        // The shortest key, and of equally short ones the same every time (the maps have no order of their own).
        let by_length = |s: &String| (s.len(), s.clone());
        let direct = self
            .direct_map
            .iter()
            .filter(|(k, a)| **a == action && direct_ok(k))
            .map(|(k, _)| k.to_string())
            .min_by_key(by_length);
        if let Some(d) = direct {
            return Some(d);
        }
        self.prefix_map
            .iter()
            .filter(|(_, a)| **a == action)
            .map(|(k, _)| k.to_string())
            .min_by_key(|s| (reads_as_punctuation(s), s.len(), s.clone()))
            .map(|k| format!("{} {k}", self.prefix))
    }
}

/// Whether a key shown after the prefix looks like punctuation of the sentence ("ctrl+a :" does not read as a key
/// to press), so another key of the same action is shown instead.
fn reads_as_punctuation(key: &str) -> bool {
    matches!(key, ":" | "," | ".")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_names_parse_back() {
        for (chord, _) in default_prefix_bindings().into_iter().chain(default_direct_bindings()) {
            assert_eq!(Chord::parse(&chord.config_name()), Some(chord), "{}", chord.config_name());
        }
        for text in ["ctrl+space", "alt+enter", "shift+tab", "backspace", "shift+up", "ctrl++", "alt+f12", "pgdn", "|"]
        {
            let chord = Chord::parse(text).unwrap();
            assert_eq!(Chord::parse(&chord.config_name()), Some(chord), "{text}");
        }
        assert_eq!(Chord::new(KeyCode::BackTab, KeyModifiers::NONE).config_name(), "shift+tab");
        assert_eq!(c("alt+x").config_name(), "alt+x");
    }

    #[test]
    fn a_hint_with_two_equal_keys_is_always_the_same() {
        let mut cfg = crate::config::KeysCfg::default();
        cfg.direct_bindings.insert("alt+t".into(), "new_tab".into());
        cfg.direct_bindings.insert("alt+n".into(), "new_tab".into());
        // Every map gets its own hashing order.
        for _ in 0..50 {
            assert_eq!(Keymap::from_config(&cfg).hint(Action::NewTab).as_deref(), Some("alt+n"));
        }
    }

    #[test]
    fn parse_chords() {
        assert_eq!(Chord::parse("ctrl+a"), Some(Chord::new(KeyCode::Char('a'), KeyModifiers::CONTROL)));
        assert_eq!(Chord::parse("Ctrl+A"), Some(Chord::new(KeyCode::Char('a'), KeyModifiers::CONTROL)));
        assert_eq!(Chord::parse("alt+1"), Some(Chord::new(KeyCode::Char('1'), KeyModifiers::ALT)));
        assert_eq!(Chord::parse("shift+up"), Some(Chord::new(KeyCode::Up, KeyModifiers::SHIFT)));
        assert_eq!(Chord::parse("|"), Some(Chord::new(KeyCode::Char('|'), KeyModifiers::NONE)));
        assert_eq!(Chord::parse("+"), Some(Chord::new(KeyCode::Char('+'), KeyModifiers::NONE)));
        // ctrl+alt+<non-letter> is AltGr on Windows: refused rather than turned into the bare key.
        assert_eq!(Chord::parse("ctrl+alt+1"), None);
        assert_eq!(Chord::parse("ctrl+alt+-"), None);
        assert!(Chord::parse("ctrl+alt+k").is_some());
        assert!(is_altgr_spelling("ctrl+alt+1") && !is_altgr_spelling("alt+1"));
        assert_eq!(Chord::parse("ctrl++"), Some(Chord::new(KeyCode::Char('+'), KeyModifiers::CONTROL)));
        assert_eq!(Chord::parse("f5"), Some(Chord::new(KeyCode::F(5), KeyModifiers::NONE)));
        assert_eq!(Chord::parse("hyper+x"), None);
        assert_eq!(Chord::parse("abc"), None);
    }

    /// The keys arrive in two shapes: legacy input (`Char('C')`, `ESC x`, a bare CR) and the kitty protocol the outer
    /// terminal sends once NOBLE pushes `CSI > 1 u` (`CSI 99 ; 6 u` = `Char('c')` with CONTROL|SHIFT, `CSI 27 u`,
    /// `CSI 120 ; 4 u`, `CSI 13 ; 2 u`). Each pair must be one chord, and Shift+Enter must stay its own chord.
    #[test]
    fn from_event_reads_legacy_and_kitty_shapes_alike() {
        let (ctrl, alt, shift) = (KeyModifiers::CONTROL, KeyModifiers::ALT, KeyModifiers::SHIFT);
        let key = |code, mods| Chord::from_event(&KeyEvent::new(code, mods));
        // Ctrl+C, and Ctrl+Shift+C, which the default keymap treats as the same chord as Ctrl+C.
        for legacy_or_kitty in [
            key(KeyCode::Char('c'), ctrl),
            key(KeyCode::Char('C'), ctrl),
            key(KeyCode::Char('c'), ctrl | shift),
            key(KeyCode::Char('C'), ctrl | shift),
        ] {
            assert_eq!(legacy_or_kitty, c("ctrl+c"));
        }
        // The prefix (ctrl+a) comes both ways too: `CSI 97 ; 5 u` and `CSI 97 ; 6 u` included.
        let prefix = c("ctrl+a");
        assert_eq!(key(KeyCode::Char('a'), ctrl), prefix);
        assert_eq!(key(KeyCode::Char('a'), ctrl | shift), prefix);
        assert_eq!(key(KeyCode::Char('A'), ctrl | shift), prefix);
        // Esc is the same event from `0x1b` and from `CSI 27 u`.
        assert_eq!(key(KeyCode::Esc, KeyModifiers::NONE), c("esc"));
        // Alt+x: `ESC x` (legacy) and `CSI 120 ; 3 u` (kitty) are the same chord.
        assert_eq!(key(KeyCode::Char('x'), alt), c("alt+x"));
        assert_eq!(c("alt+x").config_name(), "alt+x");
        // Alt+Shift+x: `ESC X` (legacy) and `CSI 120 ; 4 u` (kitty, lower case with SHIFT) are one chord, the one
        // "alt+X" spells, and it is not alt+x.
        for alt_shift_x in
            [key(KeyCode::Char('X'), alt), key(KeyCode::Char('x'), alt | shift), key(KeyCode::Char('X'), alt | shift)]
        {
            assert_eq!(alt_shift_x, c("alt+X"));
            assert_eq!(alt_shift_x.config_name(), "alt+X");
        }
        assert_ne!(c("alt+x"), c("alt+X"));
        // Shift+t: `T` (legacy, and kitty with alternate keys) and `t` with SHIFT are the chord "shift+t" spells,
        // which is "T", never the plain t.
        for shift_t in [key(KeyCode::Char('T'), KeyModifiers::NONE), key(KeyCode::Char('t'), shift), c("shift+t")] {
            assert_eq!(shift_t, c("T"));
            assert_eq!(shift_t.config_name(), "T");
        }
        assert_ne!(c("shift+t"), c("t"));
        // With Ctrl too, the letter is lower case as Ctrl+letter always is.
        let ctrl_alt = ctrl | alt;
        assert_eq!(key(KeyCode::Char('X'), ctrl_alt | shift), c("ctrl+alt+x"));
        assert_eq!(key(KeyCode::Char('x'), ctrl_alt | shift), c("ctrl+alt+x"));
        // Shift+Enter is only reported by the kitty shape (`CSI 13 ; 2 u`); legacy input sends the plain Enter.
        assert_eq!(key(KeyCode::Enter, shift), c("shift+enter"));
        assert_ne!(key(KeyCode::Enter, shift), key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(key(KeyCode::Enter, KeyModifiers::NONE), c("enter"));
    }

    /// Ctrl+i, Ctrl+m and Ctrl+[ come from the kitty form as `Char` with CONTROL; `legacy_key` gives back the keys
    /// legacy input sent (Tab, Enter, Esc), so the chords match as before. Other keys, Alt and AltGr are untouched.
    #[test]
    fn legacy_key_gives_back_tab_enter_and_esc_for_ctrl_i_m_and_bracket() {
        let ev = |code, mods| KeyEvent::new(code, mods);
        let ctrl = KeyModifiers::CONTROL;
        assert_eq!(legacy_key(ev(KeyCode::Char('i'), ctrl)).code, KeyCode::Tab);
        assert_eq!(legacy_key(ev(KeyCode::Char('I'), ctrl | KeyModifiers::SHIFT)).code, KeyCode::Tab);
        assert_eq!(legacy_key(ev(KeyCode::Char('m'), ctrl)).code, KeyCode::Enter);
        assert_eq!(legacy_key(ev(KeyCode::Char('['), ctrl)).code, KeyCode::Esc);
        assert_eq!(legacy_key(ev(KeyCode::Char('i'), ctrl)).modifiers, KeyModifiers::NONE);
        // Ctrl+h stays Ctrl+h (legacy crossterm reads 0x08 as Char('h') with CONTROL).
        assert_eq!(legacy_key(ev(KeyCode::Char('h'), ctrl)), ev(KeyCode::Char('h'), ctrl));
        // Plain keys, Alt+i and the AltGr pair (Ctrl+Alt) are not changed.
        assert_eq!(legacy_key(ev(KeyCode::Char('i'), KeyModifiers::NONE)), ev(KeyCode::Char('i'), KeyModifiers::NONE));
        assert_eq!(legacy_key(ev(KeyCode::Char('i'), KeyModifiers::ALT)), ev(KeyCode::Char('i'), KeyModifiers::ALT));
        assert_eq!(legacy_key(ev(KeyCode::Char('i'), ctrl | KeyModifiers::ALT)).code, KeyCode::Char('i'));
        // The folded key is the chord the legacy key gives.
        assert_eq!(Chord::from_event(&legacy_key(ev(KeyCode::Char('m'), ctrl))), c("enter"));
    }

    /// Alt+! (`CSI 49 : 33 ; 4 u` with the alternate-keys flag) is `Char('!')` with ALT, the chord "alt+!" that legacy
    /// input gives as `ESC !`.
    #[test]
    fn alt_symbol_chord_is_the_same_in_both_shapes() {
        assert_eq!(Chord::from_event(&KeyEvent::new(KeyCode::Char('!'), KeyModifiers::ALT)), c("alt+!"));
    }

    #[test]
    fn parse_edge_cases() {
        for bad in ["", " ", "ctrl+", "ctrl+alt+", "+ctrl", "ff5", "f999", "f256", "f-1", "ctrl+hyper", "é+x", "日本"]
        {
            assert_eq!(Chord::parse(bad), None, "{bad:?}");
        }
        assert_eq!(Chord::parse("f"), Some(Chord::new(KeyCode::Char('f'), KeyModifiers::NONE)));
        assert_eq!(Chord::parse("+"), Some(Chord::new(KeyCode::Char('+'), KeyModifiers::NONE)));
        assert_eq!(Chord::parse("f255"), Some(Chord::new(KeyCode::F(255), KeyModifiers::NONE)));
        assert_eq!(Chord::parse("alt+é"), Some(Chord::new(KeyCode::Char('é'), KeyModifiers::ALT)));
        assert_eq!(Chord::parse("ctrl+日"), Some(Chord::new(KeyCode::Char('日'), KeyModifiers::CONTROL)));
        assert_eq!(Chord::parse("İ"), Some(Chord::new(KeyCode::Char('İ'), KeyModifiers::NONE)));
        assert_eq!(Chord::parse("🙂"), Some(Chord::new(KeyCode::Char('🙂'), KeyModifiers::NONE)));
    }

    /// Deterministic xorshift generator, so a failing input can be reproduced.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
            items[(self.next() % items.len() as u64) as usize]
        }
    }

    /// Random key texts (modifiers, separators, multi-byte characters) never panic, and a
    /// parsed chord shown as text reads back as the same chord when the display is parseable.
    #[test]
    fn parse_fuzz_never_panics() {
        const PIECES: [&str; 24] = [
            "ctrl", "alt", "shift", "c", "m", "s", "+", "++", "f", "1", "12", "999", "é", "日", "🙂", "İ", " ", "",
            "space", "enter", "\u{301}", "\u{0}", "tab", "-",
        ];
        let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
        for _ in 0..20_000 {
            let n = rng.next() % 6;
            let text: String = (0..n).map(|_| rng.pick(&PIECES)).collect();
            if let Some(chord) = Chord::parse(&text) {
                let shown = chord.to_string();
                if let Some(back) = Chord::parse(&shown) {
                    assert_eq!(back, chord, "{text:?} → {shown:?}");
                }
            }
        }
        // Raw random characters too, from every Unicode plane.
        for _ in 0..20_000 {
            let n = rng.next() % 5;
            let text: String = (0..n).filter_map(|_| char::from_u32((rng.next() % 0x11_0000) as u32)).collect();
            let _ = Chord::parse(&text);
        }
    }

    /// Any key table from the config builds a keymap: bad entries become warnings.
    #[test]
    fn keymap_from_random_config_never_panics() {
        const KEYS: [&str; 10] = ["ctrl+", "f", "f999", "+", "", "alt+é", "🙂", "ctrl++", "shift+tab", "ctrl+alt+"];
        const ACTIONS: [&str; 6] = ["none", "", "zoom", "bogus", "split_right", "日本"];
        let mut rng = Rng(42);
        for _ in 0..500 {
            let mut cfg = KeysCfg { prefix: rng.pick(&KEYS).into(), ..KeysCfg::default() };
            for _ in 0..rng.next() % 6 {
                cfg.prefix_bindings.insert(rng.pick(&KEYS).into(), rng.pick(&ACTIONS).into());
                cfg.direct_bindings.insert(rng.pick(&KEYS).into(), rng.pick(&ACTIONS).into());
            }
            let km = Keymap::from_config(&cfg);
            for a in Action::ALL {
                let _ = km.hint(a);
                let _ = km.term_hint(a, true);
            }
        }
    }

    #[test]
    fn shift_is_folded_into_chars() {
        let from_terminal = Chord::new(KeyCode::Char('X'), KeyModifiers::SHIFT);
        assert_eq!(Some(from_terminal), Chord::parse("X"));
        let pipe = Chord::new(KeyCode::Char('|'), KeyModifiers::SHIFT);
        assert_eq!(Some(pipe), Chord::parse("|"));
        // Windows: a symbol with Ctrl+Alt is AltGr, the plain character. Elsewhere Ctrl+Alt+| is a chord of its own.
        let altgr_pipe = Chord::new(KeyCode::Char('|'), KeyModifiers::CONTROL | KeyModifiers::ALT);
        if cfg!(windows) {
            assert_eq!(Some(altgr_pipe), Chord::parse("|"));
        } else {
            assert_eq!(altgr_pipe.mods, KeyModifiers::CONTROL | KeyModifiers::ALT);
        }
        // Configs are shared, so the spelling is refused on every platform.
        assert_eq!(Chord::parse("ctrl+alt+|"), None);
    }

    #[test]
    fn action_ids_roundtrip() {
        for a in Action::ALL {
            assert_eq!(Action::from_id(&a.id()), Some(a), "{a:?}");
        }
        assert_eq!(Action::from_id("split-right"), Some(Action::SplitRight));
    }

    #[test]
    fn user_overrides() {
        let mut cfg = KeysCfg { prefix: "ctrl+b".into(), ..KeysCfg::default() };
        cfg.prefix_bindings.insert("%".into(), "split_right".into());
        cfg.prefix_bindings.insert("v".into(), "none".into());
        cfg.prefix_bindings.insert("y".into(), "bogus".into());
        let km = Keymap::from_config(&cfg);
        assert_eq!(km.prefix, c("ctrl+b"));
        assert_eq!(km.prefix_map.get(&c("%")), Some(&Action::SplitRight));
        assert!(!km.prefix_map.contains_key(&c("v")));
        assert_eq!(km.warnings.len(), 1);
        assert_eq!(km.hint(Action::Palette).as_deref(), Some("alt+p"));
        assert_eq!(km.direct_map.get(&c("alt+.")), Some(&Action::NextTab));
        assert_eq!(km.direct_map.get(&c("alt+,")), Some(&Action::PrevTab));
    }

    /// The help and the tips show the tab keys as one range only while they follow one pattern.
    #[test]
    fn tab_range_follows_the_bindings() {
        let km = Keymap::from_config(&KeysCfg::default());
        assert_eq!(km.tab_range(false).as_deref(), Some("alt+1 … 9"));
        assert_eq!(km.tab_range(true).as_deref(), Some("1 … 9"));

        let mut cfg = KeysCfg::default();
        cfg.direct_bindings.insert("alt+3".into(), "none".into());
        cfg.direct_bindings.insert("f3".into(), "tab_3".into());
        let km = Keymap::from_config(&cfg);
        assert_eq!(km.tab_range(false), None);
        assert!(km.tab_keys(false).contains(&(3, "f3".into())));

        // An extra key next to the defaults is listed too instead of hiding behind the range.
        let mut cfg = KeysCfg::default();
        cfg.direct_bindings.insert("ctrl+shift+3".into(), "tab_3".into());
        assert_eq!(Keymap::from_config(&cfg).tab_range(false), None);

        let mut cfg = KeysCfg::default();
        for n in 1..=9 {
            cfg.direct_bindings.insert(format!("alt+{n}"), "none".into());
            cfg.direct_bindings.insert(format!("ctrl+{n}"), format!("tab_{n}"));
        }
        assert_eq!(Keymap::from_config(&cfg).tab_range(false).as_deref(), Some("ctrl+1 … 9"));
    }
}
