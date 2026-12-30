//! Command palette: actions, tabs, projects, launchers, themes, workspaces.

use std::path::PathBuf;

use crossterm::event::KeyCode;

use super::{App, Notice, Overlay, SettingItem, SettingKey, ToastLevel, ToastTarget, View};
use crate::keys::Action;
use crate::term::TabId;
use crate::util;

/// Palette commands remembered for the empty query (`UiStateData::palette_recent`).
const RECENT_LIMIT: usize = 10;
/// How every Settings row of the palette starts; a query is matched against the name after it.
const SETTING_PREFIX: &str = "Setting: ";

#[derive(Clone, Debug, PartialEq)]
pub enum PaletteCmd {
    Action(Action),
    /// Tabs, launchers and workspaces are named, not numbered: their places can change while the palette is open.
    GoTab(TabId),
    OpenProject(PathBuf),
    /// The launcher that runs `command`, in a new tab in `path`.
    Launch {
        command: String,
        path: PathBuf,
    },
    /// A launcher (by its command) in a new split of the focused pane.
    LaunchSplit(String),
    /// Continues the project's last Claude conversation (`claude --continue`).
    ContinueClaude(PathBuf),
    /// A quick task of a project (`Project::tasks`) in a new tab in its folder.
    RunTask {
        path: PathBuf,
        command: String,
    },
    Theme(&'static str),
    Workspace(String),
    DeleteWorkspace(String),
    OpenDir(PathBuf),
    /// A past notification (`notifications`): Enter follows its target, as a click on the toast does, or copies
    /// its full text when it has none; Ctrl+Y always copies the text. `level` colors its group cell.
    Notice {
        text: String,
        target: Option<ToastTarget>,
        level: ToastLevel,
    },
    /// A Settings row: running it does what ⏎ does on that row (`App::enter_setting`).
    Setting(SettingItem),
}

#[derive(Clone, Debug)]
pub struct PaletteItem {
    pub title: String,
    pub group: &'static str,
    pub hint: String,
    pub cmd: PaletteCmd,
}

/// The group cell of a notification row: its level in capitals (`WARN`). The palette colors it by the level.
fn level_name(level: ToastLevel) -> &'static str {
    match level {
        ToastLevel::Info => "INFO",
        ToastLevel::Ok => "OK",
        ToastLevel::Warn => "WARN",
        ToastLevel::Error => "ERROR",
    }
}

pub struct PaletteState {
    /// The box's title, set by what opened it: the command palette or one of its lists.
    pub title: &'static str,
    /// What the empty query line says.
    pub placeholder: &'static str,
    pub query: String,
    pub selected: usize,
    pub scroll: super::ListScroll,
    pub all: Vec<PaletteItem>,
    pub matches: Vec<usize>,
    /// For each match: the char positions of its title that the query matched (drawn in bold accent).
    pub positions: Vec<Vec<usize>>,
    /// Indices into `all` of the recently run commands, most recent first (listed first on an empty query).
    pub recent: Vec<usize>,
}

impl PaletteState {
    pub fn refilter(&mut self) {
        let q = self.query.trim();
        if q.is_empty() {
            // Recent commands first, then the rest in the usual order; no item twice.
            let mut seen = vec![false; self.all.len()];
            let order = self.recent.iter().copied().chain(0..self.all.len());
            let mut matches = Vec::with_capacity(self.all.len());
            for i in order {
                if i < seen.len() && !seen[i] {
                    seen[i] = true;
                    matches.push(i);
                }
            }
            self.positions = vec![Vec::new(); matches.len()];
            self.matches = matches;
        } else {
            let mut scored: Vec<(Quality, u8, i32, usize, Vec<usize>)> = self
                .all
                .iter()
                .enumerate()
                .filter_map(|(i, it)| {
                    let (quality, score, marks) = match_item(q, it)?;
                    Some((quality, standing(&it.cmd), score, i, marks))
                })
                .collect();
            scored.sort_by_key(|(quality, standing, score, i, _)| (*quality, *standing, std::cmp::Reverse(*score), *i));
            self.matches = scored.iter().map(|m| m.3).collect();
            self.positions = scored.into_iter().map(|m| m.4).collect();
        }
        self.selected = self.selected.min(self.matches.len().saturating_sub(1));
    }

    pub fn current(&self) -> Option<&PaletteItem> {
        self.all.get(*self.matches.get(self.selected)?)
    }
}

/// Where a list's selection goes for a navigation key (arrows, Tab, Ctrl+P/N/K/J, the page and end keys); `None` for
/// any other key. Shared by the palette and the project picker.
pub(super) fn list_key(code: KeyCode, ctrl: bool, selected: usize, len: usize) -> Option<usize> {
    let last = len.saturating_sub(1);
    Some(match code {
        KeyCode::Up => selected.saturating_sub(1),
        KeyCode::Char('p' | 'k') if ctrl => selected.saturating_sub(1),
        KeyCode::Down | KeyCode::Tab => (selected + 1).min(last),
        KeyCode::Char('n' | 'j') if ctrl => (selected + 1).min(last),
        KeyCode::PageUp => selected.saturating_sub(8),
        KeyCode::PageDown => (selected + 8).min(last),
        KeyCode::Home => 0,
        KeyCode::End => last,
        _ => return None,
    })
}

/// How well a query matches a row: the first thing the palette sorts by (lower is better).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Quality {
    /// The query stands at the start of a word (or each of its words does, in order), or starts a hidden word.
    Word,
    /// The query stands somewhere inside a word.
    Inside,
    /// The query starts the row's group tag (`theme`, `set`).
    Tag,
    /// The query's letters are scattered through the title.
    Scattered,
}

/// How `query` matches a row, if it does: the quality, `fuzzy_match`'s score (the order within a quality) and the
/// title chars to mark.
fn match_item(query: &str, it: &PaletteItem) -> Option<(Quality, i32, Vec<usize>)> {
    // A setting is matched by its name only: not the prefix they all share, nor its value ("on" is no name).
    let setting = it.title.strip_prefix(SETTING_PREFIX).filter(|_| matches!(it.cmd, PaletteCmd::Setting(_)));
    let (text, before, name) = match setting {
        Some(rest) => {
            let text = rest.find(" (").map_or(rest, |at| &rest[..at]);
            (text, SETTING_PREFIX.chars().count(), setting_name(query))
        }
        None => (it.title.as_str(), 0, query),
    };
    let fuzzy = util::fuzzy_match(name, text);
    let score = fuzzy.as_ref().map_or(0, |m| m.0);
    let shifted = |marks: Vec<usize>| marks.into_iter().map(|i| i + before).collect::<Vec<_>>();
    let together = contiguous_match(name, text);
    if let Some((Quality::Word, marks)) = together {
        return Some((Quality::Word, score, shifted(marks)));
    }
    let typed = query.to_lowercase();
    if let PaletteCmd::Action(a) = it.cmd
        && let Some(word) = hidden_words(a).into_iter().find(|w| w.starts_with(&typed))
    {
        // Scored as a later word of the title would be; no title letters to mark.
        let score = util::fuzzy_score(query, &format!(" {word}")).unwrap_or(0) - it.title.chars().count() as i32 / 8;
        return Some((Quality::Word, score, Vec::new()));
    }
    if let Some((quality, marks)) = together {
        return Some((quality, score, shifted(marks)));
    }
    let tag = it.group.to_lowercase().starts_with(&typed)
        || matches!(it.cmd, PaletteCmd::Setting(_)) && "settings".starts_with(&typed);
    if tag {
        return Some((Quality::Tag, score, Vec::new()));
    }
    fuzzy.map(|(score, marks)| (Quality::Scattered, score, shifted(marks)))
}

/// `Word` or `Inside` when the query stands unbroken in `text` (or each of its words starts a later word of it), with
/// the char positions it covers.
pub(super) fn contiguous_match(query: &str, text: &str) -> Option<(Quality, Vec<usize>)> {
    // One lowercase char per char, as `util::fuzzy_match` does, so positions index `text` as it is written.
    let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
    let orig: Vec<char> = text.chars().collect();
    let hay: Vec<char> = orig.iter().map(|c| lower(*c)).collect();
    let words: Vec<Vec<char>> = query.split_whitespace().map(|w| w.chars().map(lower).collect()).collect();
    let phrase: Vec<char> = words.join(&' ');
    if phrase.is_empty() {
        return None;
    }
    let starts_word =
        |i: usize| i == 0 || !orig[i - 1].is_alphanumeric() || (orig[i].is_uppercase() && orig[i - 1].is_lowercase());
    let word_at =
        |needle: &[char], from: usize| (from..hay.len()).find(|&i| starts_word(i) && hay[i..].starts_with(needle));
    let covered = |at: usize| (at..at + phrase.len()).filter(|&i| hay[i] != ' ').collect::<Vec<_>>();
    if let Some(at) = word_at(&phrase, 0) {
        return Some((Quality::Word, covered(at)));
    }
    // "split right" names "Split Pane Right".
    let mut from = 0;
    let mut marks = Vec::new();
    let in_order = words.len() > 1
        && words.iter().all(|w| {
            let at = word_at(w, from);
            if let Some(at) = at {
                marks.extend(at..at + w.len());
                from = at + w.len();
            }
            at.is_some()
        });
    if in_order {
        return Some((Quality::Word, marks));
    }
    let at = hay.windows(phrase.len()).position(|w| w == phrase)?;
    Some((Quality::Inside, covered(at)))
}

/// The name in "setting <name>" (or "set", "settings"); the query itself otherwise.
fn setting_name(query: &str) -> &str {
    match query.split_once(char::is_whitespace) {
        Some((word, name)) if word.len() >= 3 && "settings".starts_with(&word.to_lowercase()) => name.trim_start(),
        _ => query,
    }
}

/// Words that find an action besides its title: its id in config.toml and what else people call it.
fn hidden_words(a: Action) -> Vec<String> {
    let more: &[&str] = match a {
        Action::Help => &["shortcuts", "keys"],
        Action::Quit => &["exit"],
        Action::Search => &["find"],
        _ => &[],
    };
    std::iter::once(a.id()).chain(more.iter().map(|w| w.to_string())).collect()
}

/// The order of rows that match equally well: actions, launchers, tabs and the rest come before settings; saving a
/// workspace comes after restoring one, and deleting one last.
fn standing(cmd: &PaletteCmd) -> u8 {
    match cmd {
        PaletteCmd::Action(Action::SaveWorkspace) => 1,
        PaletteCmd::Setting(_) | PaletteCmd::DeleteWorkspace(_) => 2,
        _ => 0,
    }
}

/// A setting's name in the palette: a row under "Show AI usage" says so ("AI usage · Codex" switches what Home
/// shows, not Codex).
fn setting_name_of(key: SettingKey) -> String {
    match key.parent() {
        Some(SettingKey::AiEnabled) => format!("AI usage · {}", key.label()),
        _ => key.label().to_string(),
    }
}

/// The single key Home handles itself for an action that has no keymap binding (`input.rs` `bridge_key`).
fn home_key(a: Action) -> Option<&'static str> {
    match a {
        Action::RescanProjects => Some("r"),
        Action::RefreshAi => Some("R"),
        Action::AddProjectFolder => Some("a"),
        _ => None,
    }
}

/// The quick tasks of a project as palette commands: "Run: npm run dev" in the TASK group.
fn task_items(p: &crate::projects::Project) -> Vec<PaletteItem> {
    p.tasks
        .iter()
        .map(|command| PaletteItem {
            title: format!("Run: {command}"),
            group: "TASK",
            hint: String::new(),
            cmd: PaletteCmd::RunTask { path: p.path.clone(), command: command.clone() },
        })
        .collect()
}

impl App {
    pub fn palette_items(&self) -> Vec<PaletteItem> {
        let mut items = Vec::new();
        let in_term = matches!(self.view, View::Term(_));
        for a in Action::ALL {
            let relevant = match a {
                Action::GoTab(n) => (n as usize) <= self.tabs.len(),
                Action::CloseTab
                | Action::SplitRight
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
                | Action::RenameTab
                | Action::ScrollUp
                | Action::ScrollDown
                | Action::SendPrefix
                | Action::MoveTabLeft
                | Action::MoveTabRight
                | Action::PaneMenu
                | Action::OpenLink
                | Action::Search
                | Action::FocusMode
                | Action::PrevCommand
                | Action::NextCommand
                | Action::CopyLastOutput
                | Action::SendLastOutput
                | Action::Passthrough => in_term,
                Action::IntroduceAgents => in_term && self.cfg.terminal.pane_messages,
                Action::Update | Action::DismissUpdate => self.update_notice().is_some(),
                Action::ReopenTab => !self.closed_tabs.is_empty(),
                Action::StartDuel => self.duel_project().is_some_and(|p| p.repo),
                Action::CompareDuel | Action::EndDuel => self.target_duel().is_some(),
                Action::EnableHooks | Action::DismissHooksOffer => self.hooks_offer_notice(),
                Action::Palette => false,
                _ => true,
            };
            if !relevant {
                continue;
            }
            // Tabs are listed below by name.
            if matches!(a, Action::GoTab(_)) {
                continue;
            }
            // In a terminal the hint is a key that reaches NOBLE there (not a shell key, none while the pane's
            // keys are locked); on Home the single keys that Home handles itself are the fallback.
            let hint = if in_term {
                self.keymap.term_hint(a, self.focused_locked())
            } else {
                let home = if self.view == View::Bridge { home_key(a) } else { None };
                self.keymap.hint(a).or_else(|| home.map(String::from))
            };
            items.push(PaletteItem {
                title: a.title(),
                group: a.group(),
                hint: hint.unwrap_or_default(),
                cmd: PaletteCmd::Action(a),
            });
        }
        for i in 0..self.tabs.len() {
            items.push(PaletteItem {
                title: format!("Tab {}: {}", i + 1, self.tab_title(i)),
                group: "TAB",
                // The key actually bound to the tab (rebinds count), none for tabs past the ninth.
                hint: u8::try_from(i + 1)
                    .ok()
                    .filter(|n| *n <= 9)
                    .and_then(|n| self.keymap.hint(Action::GoTab(n)))
                    .unwrap_or_default(),
                cmd: PaletteCmd::GoTab(self.tabs[i].id),
            });
        }
        if let Some(cwd) = self.focused_cwd().filter(|_| in_term) {
            // In a terminal the launchers act on the focused pane's directory, not on Home's selected project.
            for (_, l) in self.quick_launchers() {
                items.push(PaletteItem {
                    title: format!("Launch {} here", l.name),
                    group: "RUN",
                    hint: String::new(),
                    cmd: PaletteCmd::Launch { command: l.command.clone(), path: cwd.clone() },
                });
                items.push(PaletteItem {
                    title: format!("Launch {} in split", l.name),
                    group: "RUN",
                    hint: String::new(),
                    cmd: PaletteCmd::LaunchSplit(l.command.clone()),
                });
            }
        } else if let Some(p) = self.selected_project().filter(|_| !in_term) {
            if p.claude.is_some() && self.claude_launcher().is_some() {
                items.push(PaletteItem {
                    title: format!("Continue claude in {}", p.name),
                    group: "RUN",
                    hint: String::new(),
                    cmd: PaletteCmd::ContinueClaude(p.path.clone()),
                });
            }
            for (_, l) in self.quick_launchers() {
                items.push(PaletteItem {
                    title: format!("Launch {} in {}", l.name, p.name),
                    group: "RUN",
                    hint: l.key.clone(),
                    cmd: PaletteCmd::Launch { command: l.command.clone(), path: p.path.clone() },
                });
            }
            items.extend(task_items(p));
        }
        for p in self.projects.iter().take(120) {
            items.push(PaletteItem {
                title: format!("Open {}", p.name),
                group: "PROJ",
                hint: p.branch.clone().unwrap_or_default(),
                cmd: PaletteCmd::OpenProject(p.path.clone()),
            });
        }
        for w in &self.workspaces.list {
            items.push(PaletteItem {
                title: format!("Restore Workspace: {}", w.name),
                group: "WORK",
                hint: if w.tabs.len() == 1 { "1 tab".into() } else { format!("{} tabs", w.tabs.len()) },
                cmd: PaletteCmd::Workspace(w.name.clone()),
            });
            items.push(PaletteItem {
                title: format!("Delete Workspace: {}", w.name),
                group: "WORK",
                hint: String::new(),
                cmd: PaletteCmd::DeleteWorkspace(w.name.clone()),
            });
        }
        for e in self.recent.top(12) {
            let path = PathBuf::from(&e.path);
            if self.projects.iter().any(|p| util::same_path(&p.path, &path)) {
                continue;
            }
            items.push(PaletteItem {
                title: format!("Shell in {}", util::tilde(&path)),
                group: "DIR",
                hint: String::new(),
                cmd: PaletteCmd::OpenDir(path),
            });
        }
        // Every Settings row, with its value; running one does what ⏎ does on that row.
        for item in self.all_settings_items() {
            if let SettingItem::Setting(key) = item {
                items.push(PaletteItem {
                    title: format!("{SETTING_PREFIX}{} ({})", setting_name_of(key), self.setting_value(key)),
                    group: "SET",
                    hint: String::new(),
                    cmd: PaletteCmd::Setting(item),
                });
            }
        }
        for t in crate::theme::THEMES.iter() {
            items.push(PaletteItem {
                title: format!("Theme: {}", t.label),
                group: "THEME",
                hint: if t.name == self.theme.name { "active".into() } else { String::new() },
                cmd: PaletteCmd::Theme(t.name),
            });
        }
        items
    }

    /// The notification history, newest first (the `notifications` action); title = time + text, group = level.
    /// Notices in a row with the same text and target make one row, its hint "×N" and its time the newest one's.
    pub fn open_notifications(&mut self) {
        if self.notices.is_empty() {
            self.toast(ToastLevel::Info, "no notifications yet");
            return;
        }
        // The list holds every message, so the ones still on screen go: the only keyboard way to clear a
        // sticky error toast.
        self.toasts.clear();
        self.dirty = true;
        // Newest first, so the first notice of a run is the newest one; each later one of the run counts.
        let mut rows: Vec<(&Notice, usize)> = Vec::new();
        for n in self.notices.iter().rev() {
            match rows.last_mut() {
                Some((newest, count)) if newest.text == n.text && newest.target == n.target => *count += 1,
                _ => rows.push((n, 1)),
            }
        }
        let items = rows
            .into_iter()
            .map(|(n, count)| PaletteItem {
                title: format!("{}  {}", n.at.strftime("%H:%M:%S"), n.text),
                group: level_name(n.level),
                hint: if count > 1 { format!("×{count}") } else { String::new() },
                cmd: PaletteCmd::Notice { text: n.text.clone(), target: n.target.clone(), level: n.level },
            })
            .collect();
        self.open_palette_on("NOTIFICATIONS", "filter notifications", items);
    }

    pub fn open_palette(&mut self) {
        let all = self.palette_items();
        self.open_palette_on("COMMAND", "type a command, project, tab or theme", all);
    }

    /// The palette listing only the selected project's tasks: Home's `T`. Nothing opens without tasks.
    pub fn open_task_list(&mut self) {
        let Some(p) = self.selected_project() else { return };
        let tasks = task_items(p);
        if !tasks.is_empty() {
            self.open_palette_on("TASKS", "filter tasks", tasks);
        }
    }

    /// The palette listing only the tabs: the tab bar's "+N" chip, for the tabs the bar has no room for.
    pub fn open_tab_list(&mut self) {
        let tabs = self.palette_items().into_iter().filter(|i| matches!(i.cmd, PaletteCmd::GoTab(_))).collect();
        self.open_palette_on("TABS", "filter tabs", tabs);
    }

    fn open_palette_on(&mut self, title: &'static str, placeholder: &'static str, all: Vec<PaletteItem>) {
        // The recent commands that are in this list, as indices into it (most recent first).
        let keys: Vec<Option<String>> = all.iter().map(|i| self.palette_key(&i.cmd)).collect();
        let recent = self
            .ui_state
            .data
            .palette_recent
            .iter()
            .filter_map(|k| keys.iter().position(|key| key.as_deref() == Some(k.as_str())))
            .collect();
        let mut st = PaletteState {
            title,
            placeholder,
            query: String::new(),
            selected: 0,
            scroll: crate::app::ListScroll::default(),
            all,
            matches: Vec::new(),
            positions: Vec::new(),
            recent,
        };
        st.refilter();
        self.overlay = Some(Overlay::Palette(st));
    }

    /// A stable key for a command, as remembered in `UiStateData::palette_recent`: the Action id, or
    /// the kind and the value ("theme:amber", "project:/path"). `None` for commands that cannot be
    /// repeated later: tabs (listed by position) and notices (listed by their text).
    pub fn palette_key(&self, cmd: &PaletteCmd) -> Option<String> {
        Some(match cmd {
            PaletteCmd::Action(a) => a.id(),
            PaletteCmd::GoTab(_) | PaletteCmd::Notice { .. } => return None,
            PaletteCmd::OpenProject(p) => format!("project:{}", p.display()),
            PaletteCmd::Launch { command, path } => {
                let (l, _) = &self.launchers[self.launcher_running(command)?];
                format!("launch:{}:{}", l.name, path.display())
            }
            PaletteCmd::LaunchSplit(command) => {
                let (l, _) = &self.launchers[self.launcher_running(command)?];
                format!("launch_split:{}", l.name)
            }
            PaletteCmd::ContinueClaude(p) => format!("continue_claude:{}", p.display()),
            PaletteCmd::RunTask { path, command } => format!("task:{}:{command}", path.display()),
            PaletteCmd::Theme(name) => format!("theme:{name}"),
            PaletteCmd::Workspace(name) => format!("workspace:{name}"),
            PaletteCmd::DeleteWorkspace(name) => format!("delete_workspace:{name}"),
            PaletteCmd::OpenDir(p) => format!("dir:{}", p.display()),
            PaletteCmd::Setting(SettingItem::Setting(key)) => format!("setting:{key:?}"),
            PaletteCmd::Setting(_) => return None,
        })
    }

    /// The index of the launcher that runs `command`; `None` once the config no longer has it.
    fn launcher_running(&self, command: &str) -> Option<usize> {
        self.launchers.iter().position(|(l, _)| l.command == command)
    }

    /// Puts a command first in the recent list (kept to `RECENT_LIMIT`, written to `state.json`).
    fn remember_palette_cmd(&mut self, cmd: &PaletteCmd) {
        let Some(key) = self.palette_key(cmd) else { return };
        self.edit_ui_state(|d| {
            d.palette_recent.retain(|k| *k != key);
            d.palette_recent.insert(0, key);
            d.palette_recent.truncate(RECENT_LIMIT);
        });
    }

    pub fn run_palette(&mut self, cmd: PaletteCmd) {
        self.remember_palette_cmd(&cmd);
        match cmd {
            PaletteCmd::Setting(item) => match item {
                SettingItem::Setting(key) if key.is_toggle() => {
                    self.enter_setting(item);
                    // A switch flips without its row in view: say what it is now.
                    let value = self.setting_value(key).to_lowercase();
                    self.toast(ToastLevel::Info, format!("{}: {value}", setting_name_of(key)));
                }
                SettingItem::Setting(key) if key.enters_popup() => self.enter_setting(item),
                // A cycling value with no popup (Prefix key, Shell, Refresh every…) opens Settings on that row
                // instead of stepping it silently.
                SettingItem::Setting(_) => self.open_settings_at(item),
                other => self.enter_setting(other),
            },
            PaletteCmd::Action(a) => self.run(a),
            PaletteCmd::GoTab(id) => {
                if let Some(i) = self.tab_index(id) {
                    self.go_tab(i + 1);
                }
            }
            PaletteCmd::OpenProject(p) => self.open_project_shell(p),
            PaletteCmd::Launch { command, path } => {
                if let Some(i) = self.launcher_running(&command) {
                    self.launch(i, Some(path));
                }
            }
            PaletteCmd::LaunchSplit(command) => {
                if let Some(i) = self.launcher_running(&command) {
                    self.launch_in_split(i);
                }
            }
            PaletteCmd::ContinueClaude(p) => self.continue_claude_in(Some(p)),
            PaletteCmd::RunTask { path, command } => self.run_task(path, &command),
            PaletteCmd::Theme(name) => self.set_theme(name),
            PaletteCmd::Workspace(name) => {
                if let Some(i) = self.workspaces.list.iter().position(|w| w.name == name) {
                    self.restore_workspace(i);
                }
            }
            PaletteCmd::DeleteWorkspace(name) => self.request_delete_workspace(name),
            PaletteCmd::Notice { text, target, .. } => match target {
                Some(target) if self.toast_target_open(&target) => self.follow_toast(target),
                // No target, or its pane has closed: Enter copies.
                _ => self.copy_notice(&text),
            },
            PaletteCmd::OpenDir(p) => {
                let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.new_tab(p, None, Some(name));
            }
        }
    }

    /// Copies a notification's text to the clipboard and says so.
    pub(super) fn copy_notice(&mut self, text: &str) {
        if self.clipboard.set(text).is_some() {
            self.toast(ToastLevel::Ok, "copied");
        } else {
            self.toast(ToastLevel::Warn, "clipboard unavailable");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(group: &'static str, title: &str) -> PaletteItem {
        PaletteItem { title: title.into(), group, hint: String::new(), cmd: PaletteCmd::GoTab(1) }
    }

    fn state(query: &str, all: Vec<PaletteItem>, recent: Vec<usize>) -> PaletteState {
        let mut st = PaletteState {
            title: "COMMAND",
            placeholder: "",
            query: query.into(),
            selected: 0,
            scroll: crate::app::ListScroll::default(),
            all,
            matches: Vec::new(),
            positions: Vec::new(),
            recent,
        };
        st.refilter();
        st
    }

    #[test]
    fn empty_query_lists_recent_first_without_duplicates() {
        let all = vec![item("A", "one"), item("A", "two"), item("A", "three"), item("A", "four")];
        // Index 2 and 0 were run last (newest first); 9 does not exist and is skipped.
        let st = state("", all, vec![2, 0, 9]);
        assert_eq!(st.matches, vec![2, 0, 1, 3]);
        assert_eq!(st.positions.len(), 4);
    }

    #[test]
    fn matches_carry_title_positions() {
        let all = vec![item("TAB", "Split Pane Right"), item("TAB", "New Tab")];
        let st = state("spr", all, Vec::new());
        assert_eq!(st.matches, vec![0]);
        assert_eq!(st.positions[0], vec![0, 1, 11]);
        // A match only in the group name marks no title letters.
        let st = state("tab", vec![item("TAB", "Open Folder")], Vec::new());
        assert_eq!(st.matches, vec![0]);
        assert!(st.positions[0].is_empty());
    }

    #[test]
    fn whole_words_come_before_pieces_and_scattered_letters() {
        let all = vec![
            item("A", "Copy text on select"),
            item("A", "Retab the file"),
            item("TAB", "Open Folder"),
            item("A", "Close Tab"),
        ];
        // A word start, then inside a word, then the group tag; "Copy text on select" has no t-a-b at all.
        let st = state("tab", all.clone(), Vec::new());
        assert_eq!(st.matches, vec![3, 1, 2]);
        assert_eq!(st.positions[0], vec![6, 7, 8]);
        assert_eq!(st.positions[1], vec![2, 3, 4]);
        // Each word of the query starting a word of the title counts as a word match.
        let st = state("co sel", all, Vec::new());
        assert_eq!(st.matches, vec![0]);
        assert_eq!(st.positions[0], vec![0, 1, 13, 14, 15]);
    }
}
