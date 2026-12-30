//! Actions: tab/pane operations, launchers, session and workspaces.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{
    AddMode, App, Confirm, ConfirmAction, HelpState, Hit, Overlay, PickTarget, Prompt, PromptPurpose, ToastLevel, View,
};
use crate::keys::Action;
use crate::sensors::SensorRequest;
use crate::store::{SavedTab, Workspace};
use crate::term::Tab;
use crate::term::layout::{Dir, Direction, MIN_H, MIN_W, Node, PaneId, SavedNode, frame_rect, neighbor};
use crate::term::pane::{Pane, SpawnSpec};
use crate::theme;

/// How long restoring a session or workspace waits for the saved directories to answer; a
/// network share that stopped responding would otherwise hold up startup.
pub const DIR_PROBE_TIMEOUT: Duration = crate::store::LONG_PROBE_TIMEOUT;

/// How many closed tabs `reopen_tab` can bring back.
const CLOSED_TABS_KEPT: usize = 10;

#[derive(Clone, Copy)]
enum RestoredLeaf {
    Started(PaneId),
    Home(PaneId),
    Failed,
}

impl RestoredLeaf {
    fn pane(self) -> Option<PaneId> {
        match self {
            Self::Started(id) | Self::Home(id) => Some(id),
            Self::Failed => None,
        }
    }
}

/// The layout shown for a partially restored tab and the original layout to retry next time.
pub(super) struct PartialRestore {
    shown: Node,
    focus: PaneId,
    original: SavedTab,
    leaves: Vec<RestoredLeaf>,
}

impl PartialRestore {
    fn save(&self, app: &App, tab: &Tab) -> SavedTab {
        fn update_leaves(app: &App, node: &mut SavedNode, leaves: &mut impl Iterator<Item = RestoredLeaf>) {
            match node {
                SavedNode::Leaf { .. } => {
                    if let Some(RestoredLeaf::Started(id)) = leaves.next() {
                        *node = app.save_node(&Node::Leaf(id));
                    }
                }
                SavedNode::Split { a, b, .. } => {
                    update_leaves(app, a, leaves);
                    update_leaves(app, b, leaves);
                }
            }
        }
        let mut saved = self.original.clone();
        saved.name = tab.name.clone();
        if tab.focus != self.focus
            && let Some(index) = self.leaves.iter().position(|leaf| leaf.pane() == Some(tab.focus))
        {
            saved.focus = index;
        }
        update_leaves(app, &mut saved.layout, &mut self.leaves.iter().copied());
        saved
    }
}

pub(super) fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
}

/// The editor for terminal tabs: `$VISUAL`, `$EDITOR`, else the first of nano, vim
/// and vi found on PATH (none of them on a stock Windows).
fn terminal_editor() -> Option<String> {
    std::env::var("VISUAL")
        .or_else(|_| std::env::var("EDITOR"))
        .ok()
        .map(|e| e.trim().to_string())
        .filter(|e| !e.is_empty())
        .or_else(|| ["nano", "vim", "vi"].into_iter().find(|e| crate::util::which(e).is_some()).map(String::from))
}

pub(super) fn dir_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string())
}

impl App {
    pub fn run(&mut self, action: Action) {
        self.note_active_tab();
        self.run_action(action);
        self.note_active_tab();
        // An action may move the focus (a split, a tab switch): the programs are told at once.
        self.sync_focus_reports();
        self.sync_color_reports();
    }

    fn run_action(&mut self, action: Action) {
        match action {
            Action::Bridge => self.view = View::Bridge,
            Action::System => self.open_system(),
            Action::Settings => self.open_settings(),
            Action::NewTab => self.request_new_tab(),
            Action::CloseTab => match self.view {
                View::Term(i) => self.request_close_tab(i),
                _ => self.no_op("no tab here — open a terminal tab first"),
            },
            Action::ReopenTab => self.reopen_tab(),
            Action::NextTab => self.cycle_tab(1),
            Action::PrevTab => self.cycle_tab(-1),
            Action::LastTab => self.go_last_tab(true),
            Action::GoTab(n) => self.go_tab(n as usize),
            Action::SplitRight => self.split(Dir::Row),
            Action::SplitDown => self.split(Dir::Col),
            Action::ClosePane => match self.focused_pane() {
                Some(id) => self.request_close_pane(id),
                None => self.no_op("no pane here — open a terminal tab first"),
            },
            Action::Zoom => match (self.view, self.focused_pane()) {
                (View::Term(ti), Some(id)) => self.toggle_zoom(ti, id),
                _ => self.no_op("no pane here — open a terminal tab first"),
            },
            Action::EqualizePanes => self.equalize_panes(),
            Action::SwapPane => self.swap_step(1),
            Action::SwapPanePrev => self.swap_step(-1),
            Action::SwapLeft => self.swap_dir(Direction::Left),
            Action::SwapRight => self.swap_dir(Direction::Right),
            Action::SwapUp => self.swap_dir(Direction::Up),
            Action::SwapDown => self.swap_dir(Direction::Down),
            Action::MoveEdgeLeft => self.move_to_edge(Direction::Left),
            Action::MoveEdgeRight => self.move_to_edge(Direction::Right),
            Action::MoveEdgeUp => self.move_to_edge(Direction::Up),
            Action::MoveEdgeDown => self.move_to_edge(Direction::Down),
            Action::RotatePanes => self.rotate_panes(true),
            Action::RotatePanesBack => self.rotate_panes(false),
            Action::FlipSplit => self.flip_split(),
            Action::MovePaneToTab => match self.focused_pane() {
                Some(id) => self.move_pane_to_tab(id),
                None => self.no_op("no pane here — open a terminal tab first"),
            },
            Action::FocusLeft => self.focus_dir(Direction::Left),
            Action::FocusRight => self.focus_dir(Direction::Right),
            Action::FocusUp => self.focus_dir(Direction::Up),
            Action::FocusDown => self.focus_dir(Direction::Down),
            Action::FocusNext => {
                if let Some(t) = self.current_tab_mut() {
                    let panes = t.panes();
                    let i = panes.iter().position(|p| *p == t.focus).unwrap_or(0);
                    t.focus = panes[(i + 1) % panes.len()];
                }
            }
            Action::ResizeLeft => self.nudge(Dir::Row, -0.05),
            Action::ResizeRight => self.nudge(Dir::Row, 0.05),
            Action::ResizeUp => self.nudge(Dir::Col, -0.05),
            Action::ResizeDown => self.nudge(Dir::Col, 0.05),
            Action::Palette => self.open_palette(),
            Action::Help => {
                self.overlay = Some(Overlay::Help(HelpState::default()));
                if !self.ui_state.data.help_seen {
                    self.edit_ui_state(|d| d.help_seen = true);
                }
            }
            Action::Quit => self.request_quit(),
            Action::ReloadConfig => self.reload_config(true),
            Action::OpenConfig => self.open_config(),
            Action::CycleTheme => {
                let next = theme::next_theme(self.theme.name);
                self.set_theme(next);
            }
            Action::RefreshAi => self.refresh_ai(),
            Action::RescanProjects => self.rescan_projects(),
            Action::RenameTab => match self.view {
                View::Term(i) => self.rename_tab_prompt(i),
                _ => self.no_op("no tab here — open a terminal tab first"),
            },
            Action::SaveWorkspace => {
                if self.tabs.is_empty() {
                    self.toast(ToastLevel::Warn, "no terminal tabs to save");
                } else {
                    let names: Vec<&str> = self.tabs.iter().map(|t| t.origin.as_str()).collect();
                    self.overlay = Some(Overlay::Prompt(Prompt::new(
                        "SAVE WORKSPACE AS",
                        workspace_suggestion(&names),
                        PromptPurpose::SaveWorkspace,
                    )));
                }
            }
            Action::ScrollUp => self.scroll_page(1),
            Action::ScrollDown => self.scroll_page(-1),
            Action::Search => self.open_search(),
            Action::FocusMode => self.toggle_focus_mode(),
            Action::AddProjectFolder => self.open_add_prompt(AddMode::Auto),
            Action::AddProject => self.open_add_prompt(AddMode::Project),
            Action::RemoveProject => match self.selected_project().map(|p| p.path.clone()) {
                Some(path) if self.view == View::Bridge => self.request_remove_project(path),
                _ => self.toast(ToastLevel::Info, "select a project on Home first"),
            },
            Action::Passthrough => self.passthrough(),
            Action::JumpToAgent => self.jump_to_agent(),
            Action::AgentInbox => self.open_inbox(),
            Action::OpenLink => self.open_link_menu(),
            Action::PrevCommand => self.step_command(false),
            Action::NextCommand => self.step_command(true),
            Action::CopyLastOutput => self.copy_last_output(),
            Action::SendLastOutput => self.send_last_output(),
            Action::IntroduceAgents => self.introduce_agents(),
            Action::SendPrefix => {
                let prefix = crossterm::event::KeyEvent::new(self.keymap.prefix.code, self.keymap.prefix.mods);
                if let Some(id) = self.focused_pane()
                    && let Some(p) = self.panes.get(&id)
                {
                    // In the encoding the focused program asked for, like any key the user types there.
                    let bytes = crate::term::input::encode_key(&prefix, crate::term::pane::key_mode(&p.parser()));
                    if !p.write(&bytes) {
                        self.input_refused();
                    }
                }
            }
            Action::MoveTabLeft | Action::MoveTabRight => match self.view {
                View::Term(i) => {
                    let left = action == Action::MoveTabLeft;
                    let to = if left { i.checked_sub(1) } else { Some(i + 1).filter(|t| *t < self.tabs.len()) };
                    match to {
                        Some(to) => self.move_tab(i, to),
                        None => self.no_op(if left { "already the first tab" } else { "already the last tab" }),
                    }
                }
                _ => self.no_op("no tab here — open a terminal tab first"),
            },
            Action::PaneMenu => {
                if let Some(pane) = self.focused_pane() {
                    // The same menu as a right-click on the pane title, opened below the title.
                    let at =
                        self.hits.iter().find(|(_, h)| *h == Hit::PaneTitle(pane)).map(|(r, _)| (r.x + 1, r.y + 1));
                    let (x, y) = at.unwrap_or((0, 1));
                    self.open_pane_menu(pane, x, y);
                }
            }
            Action::Update => {
                if self.update_notice().is_some() {
                    self.start_update();
                }
            }
            Action::DismissUpdate => self.dismiss_update(),
            Action::EnableHooks => self.accept_hooks_offer(),
            Action::DismissHooksOffer => self.dismiss_hooks_offer(),
            Action::Notifications => self.open_notifications(),
            Action::StartDuel => self.open_duel_form(None),
            Action::CompareDuel => self.open_compare(),
            Action::EndDuel => self.request_end_duel(),
        }
    }

    // ─── Tabs ───────────────────────────────────────────────────────────────

    /// `keys.passthrough = "once"` (otherwise "lock").
    pub fn pass_once(&self) -> bool {
        self.cfg.keys.passthrough.trim().eq_ignore_ascii_case("once")
    }

    /// Is the focused pane's key lock on (direct shortcuts go to the app)?
    pub fn focused_locked(&self) -> bool {
        self.focused_pane().and_then(|id| self.panes.get(&id)).is_some_and(|p| p.passthrough)
    }

    /// Sends NOBLE's shortcuts to the app in the focused pane: toggles the pane's key lock ("lock"),
    /// or passes just the next key ("once").
    fn passthrough(&mut self) {
        let Some(id) = self.focused_pane().filter(|_| matches!(self.view, View::Term(_))) else {
            self.toast(ToastLevel::Warn, "open a terminal tab to pass keys to its app");
            return;
        };
        let key = self.keymap.hint(Action::Passthrough).unwrap_or_else(|| "passthrough".into());
        if self.pass_once() {
            self.pass_next = Some(id);
            self.toast(ToastLevel::Info, "the next key goes to the app");
            return;
        }
        let Some(p) = self.panes.get_mut(&id) else { return };
        p.passthrough ^= true;
        let msg = if p.passthrough {
            format!("keys locked to the app · {key} to unlock")
        } else {
            "keys unlocked · NOBLE shortcuts are back".to_string()
        };
        self.toast(ToastLevel::Info, msg);
    }

    pub fn current_tab(&self) -> Option<&Tab> {
        match self.view {
            View::Term(i) => self.tabs.get(i),
            _ => None,
        }
    }

    pub fn current_tab_mut(&mut self) -> Option<&mut Tab> {
        match self.view {
            View::Term(i) => self.tabs.get_mut(i),
            _ => None,
        }
    }

    pub fn focused_pane(&self) -> Option<PaneId> {
        self.current_tab().map(|t| t.focus)
    }

    /// The folder a new tab opened from the focused pane starts in (`Pane::spawn_cwd`).
    pub(super) fn current_cwd(&self) -> Option<PathBuf> {
        self.focused_pane().and_then(|id| self.panes.get(&id)).map(|p| p.spawn_cwd())
    }

    pub fn tab_title(&self, i: usize) -> String {
        let Some(t) = self.tabs.get(i) else { return String::new() };
        if let Some(n) = &t.name {
            return n.clone();
        }
        // Launcher tabs ("project · claude") say what is running while it runs; once it
        // has exited (or after a restore) they are named after the project like any other.
        // The launcher name is the last part: a folder called "a · b" stays whole. Only a tab opened
        // by a launcher counts (`Tab::launched`, which outlives the launcher's pane in a split tab);
        // a plain tab in such a folder has no launcher part.
        let (base, launcher) = match t.origin.rsplit_once(" · ") {
            Some((base, _)) if t.launched => (base, true),
            _ => (t.origin.as_str(), false),
        };
        if launcher && t.panes().iter().any(|id| self.panes.get(id).is_some_and(|p| p.launch_running())) {
            return t.origin.clone();
        }
        // Named after the folder the focused pane is in now, or the one the tab opened in
        // (`terminal.tab_follows_cwd`).
        let pane = self.panes.get(&t.focus);
        let base = match pane {
            Some(p) if self.cfg.terminal.tab_follows_cwd => p.dir_name(),
            _ => base.to_string(),
        };
        let label = pane.map(|p| (p.label(), p.shell_label.clone()));
        match label {
            Some((l, shell)) if !l.eq_ignore_ascii_case(&shell) && !l.is_empty() => {
                format!("{base} · {}", crate::util::truncate(&l, 16))
            }
            _ => base,
        }
    }

    pub fn go_tab(&mut self, n: usize) {
        if n >= 1 && n <= self.tabs.len() {
            self.note_active_tab();
            self.view = View::Term(n - 1);
            self.tabs[n - 1].activity = false;
            self.note_active_tab();
        }
    }

    /// Opens System; esc returns to the page it was opened from (as Settings does).
    pub fn open_system(&mut self) {
        if self.view != View::System {
            let pane = match self.view {
                View::Term(i) => self.tabs.get(i).map(|t| t.focus),
                _ => None,
            };
            self.system_back = Some((self.view, pane));
        }
        self.view = View::System;
    }

    /// Leaves System for the page it was opened from (a tab is found by its pane in case tabs moved
    /// or closed meanwhile), Home otherwise.
    pub fn close_system(&mut self) {
        self.system.filter.clear();
        self.system.filtering = false;
        self.view = match self.system_back.take() {
            Some((View::Settings, _)) => View::Settings,
            Some((View::Term(_), Some(pane))) => self.tab_of(pane).map_or(View::Bridge, View::Term),
            _ => View::Bridge,
        };
    }

    /// Remembers the currently viewed terminal tab (and the one before it) by stable id.
    pub(super) fn note_active_tab(&mut self) {
        if let View::Term(i) = self.view
            && let Some(id) = self.tabs.get(i).map(|t| t.id)
            && self.last_tab != Some(id)
        {
            if let Some(old) = self.last_tab {
                self.prev_tab = Some(old);
            }
            self.last_tab = Some(id);
        }
    }

    /// Switches to the last terminal tab: from another screen, the terminal tab last viewed;
    /// from a terminal tab, the one viewed before it.
    pub fn go_last_tab(&mut self, notify: bool) {
        self.note_active_tab();
        let current = self.current_tab().map(|t| t.id);
        let target = if current.is_some() {
            self.prev_tab.filter(|&id| Some(id) != current).and_then(|id| self.tab_index(id))
        } else {
            self.last_tab.and_then(|id| self.tab_index(id)).or_else(|| self.prev_tab.and_then(|id| self.tab_index(id)))
        };
        match target {
            Some(i) => self.go_tab(i + 1),
            None if notify => {
                self.no_op(if current.is_some() { "no other tab visited yet" } else { "no previous terminal tab" })
            }
            None => {}
        }
    }

    /// Goes to the next pane whose agent needs you, else to the next one whose agent finished its
    /// answer (`next_waiting_agent`, across all tabs), focusing its tab; a zoomed tab showing
    /// another pane is restored so the pane is visible.
    pub fn jump_to_agent(&mut self) {
        let order: Vec<_> =
            self.tabs.iter().flat_map(|t| t.panes()).map(|p| (p, self.agent_state(p).map(|(_, s)| s))).collect();
        let current = match self.view {
            View::Term(i) => self.tabs.get(i).map(|t| t.focus),
            _ => None,
        };
        let Some(pane) = super::next_waiting_agent(&order, current) else {
            match self.unhooked_agents() {
                0 => self.toast(ToastLevel::Info, "no agent is waiting"),
                1 => self.toast_target(
                    ToastLevel::Info,
                    "1 agent runs without status hooks: NOBLE cannot see when it waits · Settings → Agent status hooks",
                    Some(super::ToastTarget::AgentHooks),
                ),
                n => self.toast_target(
                    ToastLevel::Info,
                    format!(
                        "{n} agents run without status hooks: NOBLE cannot see when they wait · Settings → Agent status hooks"
                    ),
                    Some(super::ToastTarget::AgentHooks),
                ),
            }
            return;
        };
        if let Some(tab) = self.tabs.iter_mut().find(|t| t.root.contains(pane))
            && tab.zoomed
            && tab.focus != pane
        {
            tab.zoomed = false;
            // A zoom animation still running would draw its pane over the tiled layout.
            self.zoom_anim = None;
        }
        self.focus_pane(pane);
    }

    fn cycle_tab(&mut self, delta: i32) {
        if self.tabs.is_empty() {
            return;
        }
        let len = self.tabs.len() as i32;
        let next = match self.view {
            View::Term(i) => (i as i32 + delta).rem_euclid(len),
            _ => {
                if delta > 0 {
                    0
                } else {
                    len - 1
                }
            }
        };
        self.go_tab(next as usize + 1);
    }

    /// Size a new pane gets in the terminal body (a tab with one pane).
    fn fresh_size(&self) -> (u16, u16) {
        let b = self.body();
        let inner = crate::ui::pane_outline(b, b, self.focus_mode_active()).inner();
        (inner.height.max(4), inner.width.max(10))
    }

    fn spawn_pane(&mut self, cwd: &Path, command: Option<&str>, rows: u16, cols: u16) -> Option<PaneId> {
        match self.try_spawn_pane(cwd, command, rows, cols, false) {
            Ok(id) => Some(id),
            Err(e) => {
                self.toast(ToastLevel::Error, e);
                None
            }
        }
    }

    /// Like `spawn_pane`, but the caller decides what a failure means.
    fn try_spawn_pane(
        &mut self,
        cwd: &Path,
        command: Option<&str>,
        rows: u16,
        cols: u16,
        exact_cwd: bool,
    ) -> Result<PaneId, String> {
        let id = self.next_id;
        self.next_id += 1;
        let spec = SpawnSpec {
            cwd,
            command,
            shell: &self.shell,
            rows,
            cols,
            scrollback: self.cfg.terminal.scrollback.clamp(100, 100_000),
            colors: &self.colors,
        };
        let pane = Pane::spawn_with_cwd(id, spec, self.tx.clone(), exact_cwd).map_err(|e| format!("{e:#}"))?;
        self.panes.insert(id, pane);
        if !self.zsh_warned
            && let Some(file) = self.shell.zsh_integration_blocked()
        {
            self.zsh_warned = true;
            self.toast(
                ToastLevel::Warn,
                format!(
                    "{} sets ZDOTDIR: zsh starts without NOBLE's integration (no directory tracking or exit codes); \
                     write it as ZDOTDIR=${{ZDOTDIR:-…}} to keep both",
                    file.display()
                ),
            );
        }
        Ok(id)
    }

    /// Opens a new terminal tab; if `command` is given the shell runs it first. `false` when the tab did not open
    /// (the shell could not start, and the error is already in a toast).
    pub fn new_tab(&mut self, cwd: PathBuf, command: Option<&str>, origin: Option<String>) -> bool {
        let (rows, cols) = self.fresh_size();
        let Some(id) = self.spawn_pane(&cwd, command, rows, cols) else { return false };
        // A command with its own title is a launcher tab: the title ends in " · <launcher>".
        let launched = command.is_some() && origin.is_some();
        let origin = origin.unwrap_or_else(|| dir_name(&cwd));
        let mut tab = Tab::new(id, origin);
        tab.launched = launched;
        self.tabs.push(tab);
        self.view = View::Term(self.tabs.len() - 1);
        self.note_active_tab();
        self.recent.record(&cwd);
        true
    }

    /// Closes tab `i` the user asked for: it is kept for `reopen_tab`, and a toast names the key.
    pub fn remove_tab(&mut self, i: usize) {
        self.remove_tab_as(i, true);
    }

    /// `user` is false when the tab's last shell exited on its own: that is not kept and not announced.
    fn remove_tab_as(&mut self, i: usize, user: bool) {
        if i >= self.tabs.len() {
            return;
        }
        // Snapshot first: the panes' directories and launchers are read from `self.panes`.
        if user {
            let saved = self.saved_tab(&self.tabs[i]);
            self.closed_tabs.push((i, saved));
            if self.closed_tabs.len() > CLOSED_TABS_KEPT {
                self.closed_tabs.remove(0);
            }
        }
        let tab = self.tabs.remove(i);
        self.partial_restores.remove(&tab.id);
        for id in tab.panes() {
            self.panes.remove(&id);
            self.forget_agent(id);
        }
        self.view = match self.view {
            View::Term(v) if v == i => {
                if self.tabs.is_empty() {
                    View::Bridge
                } else {
                    View::Term(i.min(self.tabs.len() - 1))
                }
            }
            View::Term(v) if v > i => View::Term(v - 1),
            other => other,
        };
        if let View::Term(v) = self.view {
            self.tabs[v].activity = false;
        }
        if user {
            let text = match self.keymap.hint(Action::ReopenTab) {
                Some(key) => format!("tab closed · {key} reopens it"),
                None => "tab closed".into(),
            };
            self.toast(ToastLevel::Info, text);
        }
    }

    /// Reopens the most recently closed tab through the restore path, at its old index (or the end),
    /// and focuses it. Nothing to reopen: a toast says so.
    pub fn reopen_tab(&mut self) {
        let Some((index, tab)) = self.closed_tabs.last().cloned() else {
            return self.no_op("no closed tab to reopen");
        };
        let ws = Workspace { name: "closed tab".into(), saved_at: 0, tabs: vec![tab], ..Default::default() };
        let before = self.tabs.len();
        if self.open_workspace(&ws) == 0 {
            // Every pane failed to start (already reported): the tab stays in the list for another try.
            return;
        }
        self.closed_tabs.pop();
        if self.tabs.len() == before + 1
            && let Some(opened) = self.tabs.pop()
        {
            let at = index.min(self.tabs.len());
            self.tabs.insert(at, opened);
            self.view = View::Term(at);
            self.note_active_tab();
        }
    }

    /// The "New Terminal Tab" action: asks for the folder (`picker.rs`), or opens in the focused pane's folder (home
    /// outside a terminal) when `terminal.project_picker` is off.
    fn request_new_tab(&mut self) {
        if self.cfg.terminal.project_picker {
            self.open_picker(PickTarget::Tab);
        } else {
            let cwd = self.current_cwd().unwrap_or_else(home);
            self.new_tab(cwd, None, None);
        }
    }

    /// The "Split right / down" actions and buttons: asks for the folder first (`picker.rs`) when
    /// `terminal.project_picker` is on. Launchers and duels split without asking (`split_with_in`).
    pub(super) fn split(&mut self, dir: Dir) {
        let pane = self.focused_pane();
        match pane {
            Some(pane) if self.cfg.terminal.project_picker => {
                // Asked only when the answer can be used.
                if self.check_split_room(pane, dir) {
                    self.open_picker(PickTarget::Split { pane, dir });
                }
            }
            _ => {
                self.split_with(dir, None);
            }
        }
    }

    /// Whether `pane` can be split in `dir` with both halves at the minimum size; when not, a toast says what is needed.
    pub(super) fn check_split_room(&mut self, pane: PaneId, dir: Dir) -> bool {
        let body = self.body();
        let Some(tab) = self.tab_of(pane).map(|i| &self.tabs[i]) else { return false };
        if tab.root.can_split(pane, dir, body) {
            return true;
        }
        let Some((_, rect)) = tab.root.layout(body).0.into_iter().find(|(id, _)| *id == pane) else { return false };
        self.toast(
            ToastLevel::Warn,
            format!(
                "not enough room to split: each pane needs {MIN_W}×{MIN_H}, this one is {}×{}",
                rect.width, rect.height
            ),
        );
        false
    }

    /// The working directory of the focused pane in the visible terminal tab.
    pub fn focused_cwd(&self) -> Option<PathBuf> {
        let tab = self.current_tab()?;
        self.panes.get(&tab.focus).map(|p| p.cwd())
    }

    /// Splits the focused pane; `command` (already wrapped for the shell) runs in the new pane.
    /// Returns the new pane when the split happened.
    fn split_with(&mut self, dir: Dir, command: Option<&str>) -> Option<PaneId> {
        self.split_with_in(dir, None, command)
    }

    /// `split_with`, with the new pane starting in `cwd` instead of the focused pane's folder (an agent duel's
    /// second worktree).
    pub(super) fn split_with_in(&mut self, dir: Dir, cwd: Option<PathBuf>, command: Option<&str>) -> Option<PaneId> {
        let body = self.body();
        let Some(tab) = self.current_tab() else {
            self.toast(ToastLevel::Info, "open a terminal tab first");
            return None;
        };
        let focus = tab.focus;
        if !self.check_split_room(focus, dir) {
            return None;
        }
        let tab = self.current_tab()?;
        let rect = tab.root.layout(body).0.into_iter().find(|(id, _)| *id == focus).map(|(_, r)| r)?;
        // The new pane's size: lay out the tree as it will be after the split.
        let mut after = tab.root.clone();
        after.split(focus, PaneId::MAX, dir);
        let tile = after.layout(body).0.into_iter().find(|(id, _)| *id == PaneId::MAX).map(|(_, r)| r);
        let inner = crate::ui::pane_outline(tile.unwrap_or(rect), body, self.focus_mode_active()).inner();
        let (rows, cols) = (inner.height, inner.width);
        // The folder the user is in now, also while a program they started there still runs (`Pane::spawn_cwd`).
        let cwd = cwd.unwrap_or_else(|| self.panes.get(&focus).map(|p| p.spawn_cwd()).unwrap_or_else(home));
        let new = self.spawn_pane(&cwd, command, rows, cols)?;
        if let Some(tab) = self.current_tab_mut() {
            tab.root.split(focus, new, dir);
            tab.focus = new;
            tab.zoomed = false;
            // A zoom animation still running would draw its pane over the tiled layout.
            self.zoom_anim = None;
        }
        Some(new)
    }

    /// Runs a launcher in a new split next to the focused pane, in that pane's directory.
    pub fn launch_in_split(&mut self, idx: usize) {
        let Some((launcher, available)) = self.launchers.get(idx).cloned() else { return };
        if !available {
            self.toast(
                ToastLevel::Warn,
                format!("{} is not installed ('{}' not on PATH)", launcher.name, launcher.command),
            );
            return;
        }
        self.warn_full_quota(&launcher.command);
        let (line, session_hooks) = self.claude_session_command(&launcher.command);
        let command = self.shell.invocation(&line);
        // Side by side, like "Split right"; the pane remembers the launcher so a restored session runs it again.
        if let Some(new) = self.split_with(Dir::Row, Some(&command))
            && let Some(p) = self.panes.get_mut(&new)
        {
            p.launcher = Some(launcher.command.clone());
            p.session_hooks = session_hooks;
        }
        self.note_agent_offer(&launcher.command);
    }

    /// A command that has nothing to act on: says why in a short toast instead of doing nothing silently.
    pub fn no_op(&mut self, reason: &str) {
        self.toast(ToastLevel::Info, reason);
    }

    /// Closes a pane the user asked to close; asks first while something still runs in it.
    pub fn request_close_pane(&mut self, id: PaneId) {
        match self.panes.get(&id).and_then(Pane::busy) {
            Some(what) => {
                self.overlay = Some(Overlay::Confirm(Confirm {
                    title: "CLOSE PANE".into(),
                    body: format!("Still running: {what} — close it?"),
                    yes: "close",
                    action: ConfirmAction::ClosePane(id),
                }));
            }
            None => self.close_pane(id),
        }
    }

    /// Closes a tab the user asked to close. Asks first while something still runs in one of its
    /// panes, and also when the tab has several panes (closing it takes them all); a single idle
    /// pane closes at once.
    pub fn request_close_tab(&mut self, i: usize) {
        let Some(tab) = self.tabs.get(i) else { return };
        let ids = tab.panes();
        let busy: Vec<String> = ids.iter().filter_map(|id| self.panes.get(id).and_then(Pane::busy)).collect();
        if busy.is_empty() && ids.len() <= 1 {
            return self.remove_tab(i);
        }
        let body = if busy.is_empty() {
            format!("Close the tab and its {} panes?", ids.len())
        } else {
            // Names are shown as they are (commands are case-sensitive), so the sentence starts with a fixed word.
            if busy.len() == 1 {
                format!("Still running: {} — close the tab?", busy[0])
            } else {
                format!("{} programs still running — close the tab?", busy.len())
            }
        };
        self.overlay = Some(Overlay::Confirm(Confirm {
            title: "CLOSE TAB".into(),
            body,
            yes: "close",
            action: ConfirmAction::CloseTab(tab.id),
        }));
    }

    /// Closes a pane the user asked to close (a closed last pane closes its tab, kept for `reopen_tab`).
    pub fn close_pane(&mut self, id: PaneId) {
        self.close_pane_as(id, true);
    }

    /// Restarts a kept exited pane in place with the current shell configuration, preserving its
    /// tab, split layout, folder, launcher and resume id.
    pub fn restart_pane(&mut self, id: PaneId) -> bool {
        let Some(old) = self.panes.get(&id) else { return false };
        let cwd = old.start_cwd.clone();
        let (rows, cols) = old.size;
        let launcher = old.launcher.clone();
        let resume = self.agent_resume.get(&id).filter(|_| self.cfg.terminal.resume_agents).cloned();
        let resumed =
            launcher.as_deref().zip(resume.as_ref()).and_then(|(l, r)| crate::hooks::resume::resume_command(l, r));
        let old_command = old.command.clone();
        let (command, session_hooks) = match resumed.as_deref().or(launcher.as_deref()) {
            Some(l) => {
                let (line, hooked) = self.claude_session_command(l);
                (Some(self.shell.invocation(&line)), hooked)
            }
            None => (old_command, false),
        };
        let spec = SpawnSpec {
            cwd: &cwd,
            command: command.as_deref(),
            shell: &self.shell,
            rows,
            cols,
            scrollback: self.cfg.terminal.scrollback.clamp(100, 100_000),
            colors: &self.colors,
        };
        match Pane::spawn_with_cwd(id, spec, self.tx.clone(), false) {
            Ok(mut pane) => {
                pane.launcher = launcher;
                pane.session_hooks = session_hooks;
                self.panes.insert(id, pane);
                self.dirty = true;
                true
            }
            Err(e) => {
                self.toast(ToastLevel::Error, format!("{e:#}"));
                false
            }
        }
    }

    /// `user` is false when the pane's shell exited on its own (see `remove_tab_as`).
    pub(super) fn close_pane_as(&mut self, id: PaneId, user: bool) {
        let Some(ti) = self.tabs.iter().position(|t| t.root.contains(id)) else {
            self.panes.remove(&id);
            self.forget_agent(id);
            return;
        };
        if self.tabs[ti].panes().len() <= 1 {
            self.remove_tab_as(ti, user);
            return;
        }
        self.panes.remove(&id);
        self.forget_agent(id);
        self.detach_pane(ti, id);
    }

    /// Gives the panes of the visible tab equal sizes (see `Node::equalize`); a zoomed tab shows its layout again.
    /// Refused when equal shares would push a pane under the minimum size (in a window too small for that anyway,
    /// only when they would not help).
    pub fn equalize_panes(&mut self) {
        let body = self.body();
        match self.current_tab_mut() {
            Some(tab) if tab.panes().len() > 1 => {
                let mut even = tab.root.clone();
                even.equalize();
                if !even.keeps_minimum(&tab.root, body) && even.shortfall(body) >= tab.root.shortfall(body) {
                    return self.toast(ToastLevel::Warn, format!("no room for equal panes of {MIN_W}×{MIN_H} or more"));
                }
                tab.root = even;
                tab.zoomed = false;
                // A zoom animation still running would draw its pane over the tiled layout.
                self.zoom_anim = None;
            }
            Some(_) => self.no_op("only one pane — nothing to equalize"),
            None => self.no_op("no pane here — open a terminal tab first"),
        }
    }

    /// Takes a pane out of its tab into a new tab of its own, opened right after it; the shell and
    /// what runs in it go along unchanged.
    pub fn move_pane_to_tab(&mut self, id: PaneId) {
        let Some(ti) = self.tabs.iter().position(|t| t.root.contains(id)) else { return };
        if self.tabs[ti].panes().len() < 2 {
            return self.no_op("only one pane — it already has the tab to itself");
        }
        self.detach_pane(ti, id);
        let origin = self.panes.get(&id).map(|p| dir_name(&p.cwd())).unwrap_or_default();
        self.tabs.insert(ti + 1, Tab::new(id, origin));
        self.view = View::Term(ti + 1);
        self.note_active_tab();
    }

    /// Takes pane `id` out of tab `ti`'s tree (it must have another pane); a focused pane hands the
    /// focus to its neighbour, as tmux does.
    pub(super) fn detach_pane(&mut self, ti: usize, id: PaneId) {
        let body = self.body();
        let tab = &mut self.tabs[ti];
        let (rects, _) = tab.root.layout(body);
        let fallback = [Direction::Left, Direction::Up, Direction::Right, Direction::Down]
            .iter()
            .find_map(|d| neighbor(&rects, id, *d));
        tab.root.remove(id);
        tab.zoomed = false;
        // A zoom animation still running would draw its pane over the tiled layout.
        self.zoom_anim = None;
        if tab.focus == id {
            tab.focus = fallback.filter(|f| tab.root.contains(*f)).unwrap_or_else(|| tab.root.leaves()[0]);
        }
    }

    /// Maximizes a pane or restores it; grows/shrinks in place.
    pub fn toggle_zoom(&mut self, ti: usize, pane: PaneId) {
        let body = self.body();
        let Some(tab) = self.tabs.get_mut(ti) else { return };
        if tab.panes().len() < 2 {
            self.no_op("only one pane — nothing to zoom");
            return;
        }
        tab.focus = pane;
        let tile = tab.root.layout(body).0.into_iter().find(|(id, _)| *id == pane).map(|(_, r)| frame_rect(r, body));
        tab.zoomed = !tab.zoomed;
        let zoomed = tab.zoomed;
        if let Some(tile) = tile
            && self.anim_on()
        {
            let (from, to) = if zoomed { (tile, body) } else { (body, tile) };
            self.zoom_anim = Some(super::ZoomAnim { pane, from, to, started: std::time::Instant::now() });
        }
    }

    fn focus_dir(&mut self, d: Direction) {
        let body = self.body();
        if let Some(tab) = self.current_tab_mut() {
            let was_zoomed = std::mem::replace(&mut tab.zoomed, false);
            let (rects, _) = tab.root.layout(body);
            if let Some(n) = neighbor(&rects, tab.focus, d) {
                tab.focus = n;
            }
            if was_zoomed {
                // A zoom animation still running would draw its pane over the tiled layout.
                self.zoom_anim = None;
            }
        }
    }

    fn nudge(&mut self, dir: Dir, delta: f32) {
        let body = self.body();
        if let Some(tab) = self.current_tab_mut() {
            let focus = tab.focus;
            tab.root.nudge(focus, dir, delta, body);
        }
    }

    fn scroll_page(&mut self, dir: i32) {
        if let Some(p) = self.focused_pane().and_then(|id| self.panes.get(&id)) {
            let page = p.size.0.saturating_sub(2).max(1) as i32;
            p.scroll(dir * page);
        }
    }

    /// Brings the visible tab's panes to their new size before drawing. Resizes are coalesced by the frame loop: it
    /// drains every waiting event (any number of window resizes) before it draws, and this runs once per draw, so a
    /// pane reflows at most once per frame and a pane already at its size does nothing (`Pane::resize`). A reflow
    /// costs a few milliseconds at the default history and about 100 ms at the largest (the ignored
    /// `reflow_cost_of_a_full_scrollback` test), which the frame limit absorbs.
    pub fn sync_layout(&mut self) {
        // While a divider is dragged the shells keep their size (the panes are drawn clipped or padded):
        // resizing a PTY on every mouse step makes the shell redraw its screen each time, which flickers
        // and lags. The single resize happens on release (`mouse_up` ends the drag).
        if matches!(self.drag, Some(super::Drag::Divider { .. })) {
            return;
        }
        let body = self.body();
        let Some(tab) = self.current_tab() else { return };
        let rects: Vec<(PaneId, ratatui::layout::Rect)> =
            if tab.zoomed { vec![(tab.focus, body)] } else { tab.root.layout(body).0 };
        let mut search_resized = false;
        for (id, tile) in rects {
            let inner = crate::ui::pane_outline(tile, body, self.focus_mode_active()).inner();
            if let Some(p) = self.panes.get_mut(&id)
                && p.resize(inner.height, inner.width)
            {
                search_resized |= self.search.as_ref().is_some_and(|s| s.pane == id);
            }
        }
        // The search's matches follow the new lines: they are marked stale and recomputed by the throttled refresh.
        if search_resized {
            self.search_resized();
        }
    }

    // ─── Launchers ───────────────────────────────────────────────────────

    /// Runs a launcher command in a new tab in the selected project (or a given directory).
    pub fn launch(&mut self, idx: usize, dir: Option<PathBuf>) {
        self.launch_with(idx, dir, false);
    }

    /// Index of the installed launcher that runs Claude Code, if there is one.
    pub fn claude_launcher(&self) -> Option<usize> {
        self.launchers
            .iter()
            .position(|(l, available)| *available && crate::ai::agent_kind(Some(&l.command), "") == Some("claude"))
    }

    /// Home's card line, project menu and palette: a new tab in `dir` (or the selected project)
    /// that continues its last Claude conversation (`claude --continue`, through the `claude` launcher).
    pub fn continue_claude_in(&mut self, dir: Option<PathBuf>) {
        match self.claude_launcher() {
            Some(idx) => self.launch_with(idx, dir, true),
            None => self.toast(ToastLevel::Warn, "claude is not installed ('claude' not on PATH)"),
        }
    }

    /// Home's card line: a new tab in the selected project that continues its last Claude conversation.
    pub fn continue_claude(&mut self) {
        self.continue_claude_in(None);
    }

    /// Attaches to a background Claude session from Home (`claude attach <id>`) in a new tab, in the folder the
    /// session was started in when that folder still exists.
    pub fn attach_bg_session(&mut self, i: usize) {
        let Some((cwd, line, origin)) = self.bg_attach(i) else { return };
        if self.claude_launcher().is_none() {
            return self.toast(ToastLevel::Warn, "claude is not installed ('claude' not on PATH)");
        }
        let command = self.shell.invocation(&line);
        self.new_tab(cwd, Some(&command), Some(origin));
    }

    /// The folder, command line and tab title `attach_bg_session` opens session `i` with.
    pub fn bg_attach(&self, i: usize) -> Option<(PathBuf, String, String)> {
        let s = self.bg_sessions.get(i)?;
        let line = crate::bg::attach_command(&s.id)?;
        // `cwd` never names a network path (`bg::parse`), so the check touches only local folders.
        let cwd = s.cwd.clone().filter(|c| c.is_dir()).unwrap_or_else(home);
        let origin = format!("{} · claude bg", dir_name(&cwd));
        Some((cwd, line, origin))
    }

    /// `launch`; with `continue_last` the command also gets Claude's `--continue` (unless the launcher already picks a
    /// conversation). The tab is remembered with the launcher's own command, as `launch` does.
    fn launch_with(&mut self, idx: usize, dir: Option<PathBuf>, continue_last: bool) {
        let Some((launcher, available)) = self.launchers.get(idx).cloned() else { return };
        if !available {
            self.toast(
                ToastLevel::Warn,
                format!("{} is not installed ('{}' not on PATH)", launcher.name, launcher.command),
            );
            return;
        }
        let target = dir.or_else(|| self.selected_project().map(|p| p.path.clone()));
        let Some(path) = target else {
            self.toast(ToastLevel::Warn, "select a project first");
            return;
        };
        self.warn_full_quota(&launcher.command);
        let origin = format!("{} · {}", dir_name(&path), launcher.name);
        let line = if continue_last {
            crate::hooks::resume::continue_command(&launcher.command).unwrap_or_else(|| launcher.command.clone())
        } else {
            launcher.command.clone()
        };
        let (line, session_hooks) = self.claude_session_command(&line);
        let command = self.shell.invocation(&line);
        let before = self.tabs.len();
        self.new_tab(path, Some(&command), Some(origin));
        // Remembered for the session: the restored pane runs the launcher again.
        if self.tabs.len() > before
            && let Some(p) = self.tabs.last().map(|t| t.focus).and_then(|id| self.panes.get_mut(&id))
        {
            p.launcher = Some(launcher.command.clone());
            p.session_hooks = session_hooks;
        }
        self.note_agent_offer(&launcher.command);
    }

    /// Home's `T` (tasks) is free unless a shown launcher uses that key: launchers are checked first.
    pub fn tasks_key_free(&self) -> bool {
        self.home_key_free('T')
    }

    /// No quick launcher holds Home's single key `c` (launchers are checked before Home's own keys).
    pub fn home_key_free(&self, c: char) -> bool {
        !self.quick_launchers().any(|(_, l)| l.key.starts_with(c))
    }

    /// Runs a quick task of the selected project (a card chip) in a new tab there.
    pub fn run_project_task(&mut self, idx: usize) {
        let Some(p) = self.selected_project() else { return };
        let Some(command) = p.tasks.get(idx).cloned() else { return };
        let path = p.path.clone();
        self.run_task(path, &command);
    }

    /// Runs a task command in a new tab in `path`, named like a launcher tab ("project · npm run dev").
    /// Unlike a launcher it is not remembered for the session: a restore does not start it again.
    pub fn run_task(&mut self, path: PathBuf, command: &str) {
        let origin = format!("{} · {command}", dir_name(&path));
        let invocation = self.shell.invocation(command);
        self.new_tab(path, Some(&invocation), Some(origin));
    }

    pub fn open_project_shell(&mut self, path: PathBuf) {
        let name = dir_name(&path);
        self.new_tab(path, None, Some(name));
    }

    /// Headless apps (tests, the screenshot example) start no program outside NOBLE: a test that clicks "Folder" or
    /// a link would otherwise open the file manager, browser or editor on the developer's desktop (explorer.exe opens
    /// Documents for the demo projects' made-up folders). They still answer with the same toast.
    pub(crate) fn starts_programs(&self) -> bool {
        self.services.is_some()
    }

    pub fn open_in_file_manager(&mut self, path: &Path) {
        if !self.starts_programs() {
            self.toast(ToastLevel::Info, format!("opened {}", crate::util::tilde(path)));
            return;
        }
        // No file manager without a graphical session (SSH, console): a shell tab there instead.
        if !crate::util::has_desktop() {
            self.open_project_shell(path.to_path_buf());
            return;
        }
        let program = if cfg!(windows) {
            "explorer"
        } else if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let report = Some((self.tx.clone(), format!("could not open {}", crate::util::tilde(path))));
        match crate::util::spawn_reporting(std::process::Command::new(program).arg(path), report) {
            Ok(_) => self.toast(ToastLevel::Info, format!("opened {}", crate::util::tilde(path))),
            Err(_) => self.toast(ToastLevel::Error, "could not open file manager"),
        }
    }

    /// Opens a file in a terminal editor in a new tab (at `line` when the editor
    /// understands `+N`). `false` when no editor is found. A file name the shell cannot
    /// pass on literally (`"`, `%` or `!` under cmd.exe) is refused with a toast.
    pub fn edit_in_tab(&mut self, path: &Path, line: Option<u32>, title: &str) -> bool {
        let Some(editor) = terminal_editor() else { return false };
        let program = editor.split_whitespace().next().unwrap_or("");
        let name = Path::new(program).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        let jump = match line {
            Some(l) if ["nano", "vi", "vim", "nvim", "emacs", "micro", "kak"].contains(&name.as_str()) => {
                format!(" +{l}")
            }
            _ => String::new(),
        };
        // The path is quoted for the pane's shell: a file name such as `a$(cmd).rs` or `a&cmd.rs`
        // must reach the editor as text, never run as a command.
        let Some(command) = self.shell.command_with_arg(&format!("{editor}{jump}"), &path.display().to_string()) else {
            self.toast(
                ToastLevel::Warn,
                format!("{} cannot pass this file name safely: {}", self.shell.label(), crate::util::tilde(path)),
            );
            return true;
        };
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_else(home);
        self.new_tab(dir, Some(&command), Some(title.into()));
        true
    }

    // ─── Theme / config ──────────────────────────────────────────────────────

    pub fn set_theme(&mut self, name: &str) {
        self.cfg.general.theme = name.to_string();
        self.theme = crate::theme::Theme::by_name(name, self.cfg.general.transparent);
        self.persist("general", "theme", &format!("\"{name}\""));
        self.toast(ToastLevel::Ok, format!("theme · {}", self.theme.label));
    }

    fn open_config(&mut self) {
        let path = self.paths.config.clone();
        let from_env = std::env::var("VISUAL").or_else(|_| std::env::var("EDITOR")).is_ok_and(|e| !e.trim().is_empty());
        if (from_env || !crate::util::has_desktop()) && self.edit_in_tab(&path, None, "config") {
            return;
        }
        let report = Some((self.tx.clone(), format!("could not open an editor for {}", crate::util::tilde(&path))));
        let result = if !self.starts_programs() {
            Ok(())
        } else if cfg!(windows) {
            crate::util::spawn_reporting(std::process::Command::new("notepad").arg(&path), report)
        } else if cfg!(target_os = "macos") {
            crate::util::spawn_reporting(std::process::Command::new("open").arg("-t").arg(&path), report)
        } else {
            crate::util::spawn_reporting(std::process::Command::new("xdg-open").arg(&path), report)
        };
        match result {
            Ok(_) => self
                .toast(ToastLevel::Info, format!("editing {} — saved changes apply live", crate::util::tilde(&path))),
            Err(_) => self.toast(ToastLevel::Error, format!("config: {}", path.display())),
        }
    }

    pub fn refresh_ai(&mut self) {
        if !self.cfg.ai.enabled {
            self.toast(ToastLevel::Info, "AI usage is off · Settings → Show AI usage");
            return;
        }
        if let Some(s) = &self.services {
            let _ = s.ai_refresh.send(crate::ai::AiReq::Refresh);
        }
        self.toast(ToastLevel::Info, "refreshing AI quotas…");
    }

    pub fn rescan_projects(&mut self) {
        if let Some(s) = &self.services {
            let _ = s.rescan.send(crate::projects::ProjectReq::Rescan);
        }
        if self.view == View::Bridge {
            let from = self.bridge.proj_sel.saturating_sub(10);
            let paths: Vec<_> = self
                .visible_projects()
                .iter()
                .skip(from)
                .take(25)
                .map(|&i| &self.projects[i])
                .filter(|p| p.repo)
                .map(|p| p.path.clone())
                .collect();
            for path in paths {
                // A worktree edit need not change any file in .git, so a forced refresh cannot use the scan cache.
                self.request_git(path, Duration::ZERO);
            }
        }
        self.toast(ToastLevel::Info, "scanning projects…");
    }

    pub fn request_kill(&mut self, pid: u32, started: u64, name: String) {
        self.overlay = Some(Overlay::Confirm(Confirm {
            title: "TERMINATE PROCESS".into(),
            body: format!("{name} · pid {pid}"),
            yes: "terminate",
            action: ConfirmAction::Kill { pid, started, name },
        }));
    }

    pub fn request_quit(&mut self) {
        let n = self.pane_count();
        if n == 0 {
            self.quit = true;
            return;
        }
        // In tab order, so the programs named first are those of the first tabs.
        let busy: Vec<String> = self
            .tabs
            .iter()
            .flat_map(|t| t.panes())
            .filter_map(|id| self.panes.get(&id).and_then(Pane::busy))
            .collect();
        let mut body = if busy.is_empty() {
            format!("{n} open terminal{}.", if n == 1 { "" } else { "s" })
        } else {
            let mut names = busy.iter().take(2).cloned().collect::<Vec<_>>().join(", ");
            if busy.len() > 2 {
                names.push_str(&format!(" (+{})", busy.len() - 2));
            }
            let they_end = if busy.len() == 1 { "It ends" } else { "They end" };
            format!("Still running: {names}. {they_end} when NOBLE quits.")
        };
        // Tabs, folders and launchers come back; what runs in them does not.
        if self.cfg.terminal.restore_session {
            body.push_str(" Tabs reopen next time.");
        }
        self.overlay = Some(Overlay::Confirm(Confirm {
            title: "QUIT NOBLE".into(),
            body,
            yes: "quit",
            action: ConfirmAction::Quit,
        }));
    }

    /// Removes a project from the list after a confirmation (a on Home adds it back).
    pub fn request_remove_project(&mut self, path: std::path::PathBuf) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.overlay = Some(Overlay::Confirm(Confirm {
            title: "REMOVE PROJECT".into(),
            body: format!("“{name}” leaves the list. a on Home adds it back."),
            yes: "remove",
            action: ConfirmAction::RemoveProject(path),
        }));
    }

    pub fn request_delete_workspace(&mut self, name: String) {
        self.overlay = Some(Overlay::Confirm(Confirm {
            title: "DELETE WORKSPACE".into(),
            body: name.clone(),
            yes: "delete",
            action: ConfirmAction::DeleteWorkspace(name),
        }));
    }

    pub fn confirm(&mut self, action: ConfirmAction) {
        match action {
            ConfirmAction::Quit => self.quit = true,
            ConfirmAction::ClosePane(id) => self.close_pane(id),
            ConfirmAction::CloseTab(id) => {
                if let Some(ti) = self.tab_index(id) {
                    self.remove_tab(ti);
                }
            }
            ConfirmAction::Paste { pane, text } => self.paste_now(pane, &text),
            ConfirmAction::ReplaceWorkspace(name) => self.save_workspace(&name),
            ConfirmAction::RemoveProject(path) => self.remove_project(&path),
            ConfirmAction::DeleteWorkspace(name) => {
                if self.workspaces.remove(&name) {
                    self.toast(ToastLevel::Ok, format!("workspace '{name}' deleted"));
                } else {
                    self.toast(ToastLevel::Warn, format!("workspace '{name}' not found"));
                }
            }
            ConfirmAction::Kill { pid, started, name } => match &self.services {
                Some(s) => {
                    let _ = s.sensor_req.send(SensorRequest::Kill { pid, started, name });
                }
                None => self.toast(ToastLevel::Warn, format!("cannot terminate {name}")),
            },
        }
    }

    /// The add prompt (`a` opens it in auto mode, `A` in project mode).
    pub fn open_add_prompt(&mut self, mode: AddMode) {
        let mut p = Prompt::new(String::new(), String::new(), PromptPurpose::Add(mode));
        p.set_add_mode(mode);
        self.overlay = Some(Overlay::Prompt(p));
    }

    pub fn submit_prompt(&mut self, prompt: Prompt) {
        let value = prompt.value.trim().to_string();
        // The add prompts validate first: on an error the prompt stays open with the typed text.
        let check = match prompt.purpose {
            PromptPurpose::Add(_) => Self::resolve_folder(&value).map(|_| ()),
            PromptPurpose::SaveWorkspace if value.is_empty() => Err("type a name first".to_string()),
            _ => Ok(()),
        };
        if let Err(e) = check {
            let mut prompt = prompt;
            prompt.error = Some(e);
            self.overlay = Some(Overlay::Prompt(prompt));
            return;
        }
        match prompt.purpose {
            PromptPurpose::RenameTab(id) => {
                // The tab may have closed while the prompt was open.
                if let Some(ti) = self.tab_index(id) {
                    self.tabs[ti].name = (!value.is_empty()).then_some(value);
                }
            }
            PromptPurpose::Add(mode) => self.add_by_mode(mode, &value),
            PromptPurpose::SaveWorkspace => {
                // A name that is already taken is replaced only after a confirmation.
                if self.workspaces.list.iter().any(|w| w.name.eq_ignore_ascii_case(&value)) {
                    self.overlay = Some(Overlay::Confirm(Confirm {
                        title: "REPLACE WORKSPACE".into(),
                        body: format!("“{value}” exists — replace it?"),
                        yes: "replace",
                        action: ConfirmAction::ReplaceWorkspace(value),
                    }));
                } else {
                    self.save_workspace(&value);
                }
            }
        }
    }

    /// Saves the open tabs as the workspace `name` (an existing one with that name is replaced).
    fn save_workspace(&mut self, name: &str) {
        let ws = self.snapshot(name);
        let panes = ws.pane_count();
        let out = self.workspaces.upsert(ws);
        let verb = if out.replaced { "replaced" } else { "saved" };
        let mut msg = format!("workspace '{name}' {verb} · {panes} panes");
        if let Some(old) = out.dropped {
            msg.push_str(&format!(" · limit of {} reached, dropped '{old}'", crate::store::MAX_WORKSPACES));
        }
        self.toast(ToastLevel::Ok, msg);
    }

    // ─── Session / workspace ─────────────────────────────────────────────

    fn save_node(&self, n: &Node) -> SavedNode {
        match n {
            Node::Leaf(id) => {
                let pane = self.panes.get(id);
                // Save the launcher only while its command still runs, its agent is still detected, or the pane
                // exited early before running (so a broken shell setting keeps the saved session intact).
                let launch = pane.and_then(|p| {
                    let launcher = p.launcher.as_deref()?;
                    let active = p.launch_running()
                        || p.is_exited()
                        || self.agent_state(*id).is_some_and(|(kind, _)| {
                            crate::ai::agent_kind(Some(launcher), "").is_none_or(|want| want == kind)
                        });
                    active.then(|| launcher.to_string())
                });
                SavedNode::Leaf {
                    cwd: pane.map(|p| p.cwd()).unwrap_or_else(home).display().to_string(),
                    resume: self.saved_resume(*id, launch.as_deref()),
                    launch,
                }
            }
            Node::Split { dir, ratio, a, b } => SavedNode::Split {
                dir: *dir,
                ratio: *ratio,
                a: Box::new(self.save_node(a)),
                b: Box::new(self.save_node(b)),
            },
        }
    }

    /// The conversation a pane resumes on restore: the session its agent reported, when the setting is on and its
    /// launcher runs that agent (`resume::resume_command` decides, so a shell launcher saves none).
    fn saved_resume(&self, pane: PaneId, launch: Option<&str>) -> Option<crate::hooks::resume::Resume> {
        let resume = self.agent_resume.get(&pane)?;
        let launch = launch?;
        let resumes = self.cfg.terminal.resume_agents && crate::hooks::resume::resume_command(launch, resume).is_some();
        resumes.then(|| resume.clone())
    }

    /// One tab as the session file and the workspaces store it.
    fn saved_tab(&self, t: &Tab) -> SavedTab {
        if let Some(partial) = self.partial_restores.get(&t.id).filter(|partial| partial.shown == t.root) {
            return partial.save(self, t);
        }
        let layout = self.save_node(&t.root);
        // A launcher tab whose launcher pane is gone restores as a plain tab, so it is
        // saved under the project name alone (`open_workspace` marks it by its panes).
        let origin = match t.origin.rsplit_once(" · ") {
            Some((base, _)) if t.launched && !has_launch(&layout) => base.to_string(),
            _ => t.origin.clone(),
        };
        SavedTab {
            name: t.name.clone(),
            origin,
            layout,
            focus: t.panes().iter().position(|p| *p == t.focus).unwrap_or(0),
        }
    }

    pub fn snapshot(&self, name: &str) -> Workspace {
        Workspace {
            name: name.to_string(),
            saved_at: crate::util::unix_now(),
            tabs: self.tabs.iter().map(|t| self.saved_tab(t)).collect(),
            extra: Default::default(),
        }
    }

    /// Rebuilds a saved layout; `started` records the outcome of each leaf in layout order.
    /// A pane whose directory is gone, did not answer the probe in time or cannot be entered gets
    /// a plain shell in home. The original directory, launcher and resume data are kept for a later restore.
    fn build_node(
        &mut self,
        n: &SavedNode,
        size: (u16, u16),
        usable: &HashSet<PathBuf>,
        unavailable: &mut Vec<String>,
        started: &mut Vec<RestoredLeaf>,
    ) -> Option<Node> {
        let (rows, cols) = size;
        match n {
            SavedNode::Leaf { cwd, launch, resume } => {
                let path = PathBuf::from(cwd);
                // A saved conversation resumes through the launcher's own command, with the agent's resume arguments
                // after it (only when the setting is on and the launcher runs that agent). Otherwise a quick-launch
                // pane runs its command again. The saved launcher stays as it was, so a later save does not repeat
                // the arguments.
                let resume = resume.as_ref().filter(|_| self.cfg.terminal.resume_agents);
                let resumed =
                    launch.as_deref().zip(resume).and_then(|(l, r)| crate::hooks::resume::resume_command(l, r));
                // A quick-launch pane runs its command again (prepared for the current shell).
                let (command, session_hooks) = match resumed.as_deref().or(launch.as_deref()) {
                    Some(l) => {
                        let (line, hooked) = self.claude_session_command(l);
                        (Some(self.shell.invocation(&line)), hooked)
                    }
                    None => (None, false),
                };
                let command = command.as_deref();
                // Never run a project launcher or resume a conversation outside its project directory.
                let id = if let Some(Ok(id)) =
                    usable.contains(&path).then(|| self.try_spawn_pane(&path, command, rows, cols, true))
                {
                    id
                } else {
                    let Some(id) = self.spawn_pane(&home(), None, rows, cols) else {
                        started.push(RestoredLeaf::Failed);
                        return None;
                    };
                    if !unavailable.contains(cwd) {
                        unavailable.push(cwd.clone());
                    }
                    started.push(RestoredLeaf::Home(id));
                    return Some(Node::Leaf(id));
                };
                if let Some(p) = self.panes.get_mut(&id) {
                    p.launcher = launch.clone();
                    p.session_hooks = session_hooks;
                }
                // The pane keeps the conversation, so saving it again (or closing it into the reopen list) keeps it.
                if let Some(r) = resume {
                    self.agent_resume.insert(id, r.clone());
                }
                started.push(RestoredLeaf::Started(id));
                Some(Node::Leaf(id))
            }
            SavedNode::Split { dir, ratio, a, b } => {
                let a = self.build_node(a, size, usable, unavailable, started);
                let b = self.build_node(b, size, usable, unavailable, started);
                match (a, b) {
                    (Some(a), Some(b)) => {
                        Some(Node::Split { dir: *dir, ratio: *ratio, a: Box::new(a), b: Box::new(b) })
                    }
                    (Some(x), None) | (None, Some(x)) => Some(x),
                    (None, None) => None,
                }
            }
        }
    }

    /// Reopens the saved tabs; returns how many were opened.
    pub fn open_workspace(&mut self, ws: &Workspace) -> usize {
        self.open_saved_tabs(&ws.tabs).0
    }

    /// Reopens saved tabs. Returns how many opened and the saved tabs that did not (no pane could start at
    /// all: the caller keeps them, see `App::unrestored`).
    pub(super) fn open_saved_tabs(&mut self, saved: &[SavedTab]) -> (usize, Vec<SavedTab>) {
        fn saved_dirs(n: &SavedNode, out: &mut Vec<PathBuf>) {
            match n {
                SavedNode::Leaf { cwd, .. } => out.push(PathBuf::from(cwd)),
                SavedNode::Split { a, b, .. } => {
                    saved_dirs(a, out);
                    saved_dirs(b, out);
                }
            }
        }
        let mut dirs = Vec::new();
        for t in saved {
            saved_dirs(&t.layout, &mut dirs);
        }
        dirs.sort();
        dirs.dedup();
        let usable = self.recent.probe_dirs(&dirs, DIR_PROBE_TIMEOUT, self.dir_probe);
        let mut unavailable = Vec::new();
        let size = self.fresh_size();
        let mut opened = 0;
        let mut failed = Vec::new();
        let mut partial_failures = 0;
        for t in saved {
            let mut started = Vec::new();
            let Some(root) = self.build_node(&t.layout, size, &usable, &mut unavailable, &mut started) else {
                failed.push(t.clone());
                continue;
            };
            let leaves = root.leaves();
            let started_ok: Vec<_> = started.iter().map(|leaf| leaf.pane().is_some()).collect();
            let focus = leaves[restored_focus(t.focus, &started_ok).min(leaves.len() - 1)];
            let mut tab = Tab::new(focus, t.origin.clone());
            tab.root = root;
            tab.name = t.name.clone();
            // A saved quick-launch pane runs its launcher again, so the tab is a launcher tab.
            tab.launched = has_launch(&t.layout);
            if started.iter().any(|leaf| !matches!(leaf, RestoredLeaf::Started(_))) {
                partial_failures += started.iter().filter(|leaf| matches!(leaf, RestoredLeaf::Failed)).count();
                self.partial_restores.insert(
                    tab.id,
                    PartialRestore { shown: tab.root.clone(), focus, original: t.clone(), leaves: started },
                );
            }
            self.tabs.push(tab);
            opened += 1;
        }
        if !unavailable.is_empty() {
            self.toast(
                ToastLevel::Warn,
                format!("not available, opened a plain shell in home: {}", unavailable.join(", ")),
            );
        }
        if partial_failures > 0 {
            self.toast(ToastLevel::Warn, format!("{partial_failures} panes could not start; original layouts kept"));
        }
        (opened, failed)
    }

    pub fn restore_workspace(&mut self, idx: usize) {
        let Some(ws) = self.workspaces.list.get(idx).cloned() else { return };
        let before = self.tabs.len();
        let opened = self.open_workspace(&ws);
        if opened > 0 {
            self.view = View::Term(before);
            self.note_active_tab();
            self.toast(ToastLevel::Ok, format!("workspace '{}' · {opened} tabs", ws.name));
        }
    }
}

/// The index, among the panes that started, of the pane a restored tab focuses. `saved` indexes the saved leaves and
/// `started` says which of them started (a split with a failed leaf collapses, so the started panes are numbered
/// without the gaps). The saved pane keeps the focus; when it failed (or the index is out of range) the nearest pane
/// that started after it takes it, else the nearest before it.
fn restored_focus(saved: usize, started: &[bool]) -> usize {
    let rank = |i: usize| started[..i].iter().filter(|s| **s).count();
    if started.get(saved) == Some(&true) {
        return rank(saved);
    }
    match started.iter().skip(saved).position(|s| *s) {
        Some(d) => rank(saved + d),
        None => rank(started.len()).saturating_sub(1),
    }
}

/// Does a saved layout hold a quick-launch pane (one that runs its launcher again on restore)?
fn has_launch(n: &SavedNode) -> bool {
    match n {
        SavedNode::Leaf { launch, .. } => launch.is_some(),
        SavedNode::Split { a, b, .. } => has_launch(a) || has_launch(b),
    }
}

/// Longest suggested workspace name, in columns.
const WORKSPACE_NAME_MAX: usize = 32;

/// The suggested name of a workspace: whole tab names joined with " + " while the result stays within
/// `WORKSPACE_NAME_MAX` columns (at least the first one, cut without an ellipsis if it alone is longer), so the
/// default never ends in "…" and is saved that way.
fn workspace_suggestion(names: &[&str]) -> String {
    let mut out = String::new();
    for name in names {
        let joined = if out.is_empty() { name.to_string() } else { format!("{out} + {name}") };
        if crate::util::width(&joined) > WORKSPACE_NAME_MAX {
            break;
        }
        out = joined;
    }
    if out.is_empty() {
        // The first name alone is too long: cut it at a character boundary, no ellipsis.
        let mut width = 0;
        for c in names.first().copied().unwrap_or("").chars() {
            let w = unicode_width::UnicodeWidthChar::width(c).unwrap_or(0);
            if width + w > WORKSPACE_NAME_MAX {
                break;
            }
            width += w;
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        App, Dir, Node, PartialRestore, RestoredLeaf, SavedNode, SavedTab, Tab, restored_focus, workspace_suggestion,
    };

    #[test]
    fn snapshot_keeps_a_partially_restored_split_without_duplicating_its_live_pane() {
        let mut app = App::headless(crate::config::Config::default(), (100, 30));
        let root = Node::Leaf(10);
        let missing = SavedNode::Leaf { cwd: "missing".into(), launch: Some("later".into()), resume: None };
        let original = SavedTab {
            name: None,
            origin: "split".into(),
            layout: SavedNode::Split {
                dir: Dir::Row,
                ratio: 0.5,
                a: Box::new(missing.clone()),
                b: Box::new(missing.clone()),
            },
            focus: 0,
        };
        let mut tab = Tab::new(10, "split".into());
        tab.name = Some("renamed".into());
        app.partial_restores.insert(
            tab.id,
            PartialRestore {
                shown: root,
                focus: tab.focus,
                original,
                leaves: vec![RestoredLeaf::Failed, RestoredLeaf::Started(10)],
            },
        );
        app.tabs.push(tab);

        let tabs = app.snapshot("session").tabs;
        assert_eq!(tabs.len(), 1);
        assert_eq!(tabs[0].name.as_deref(), Some("renamed"));
        assert_eq!(tabs[0].focus, 0, "the original focused pane will be retried");
        let SavedNode::Split { a, b, .. } = &tabs[0].layout else { panic!("the original split was lost") };
        assert_eq!(**a, missing);
        assert_ne!(**b, missing, "the healthy pane's session data is updated");
    }

    /// The saved focus follows its pane when another leaf of the split failed to start.
    #[test]
    fn restored_focus_follows_the_saved_pane() {
        assert_eq!(restored_focus(0, &[true, true, true]), 0);
        // The first leaf failed: the saved third leaf is now the second started pane.
        assert_eq!(restored_focus(2, &[false, true, true]), 1);
        assert_eq!(restored_focus(1, &[true, true, false]), 1);
    }

    /// When the focused leaf is the one that failed, the nearest started pane after it (else before) takes the focus.
    #[test]
    fn restored_focus_falls_back_to_a_neighbour() {
        assert_eq!(restored_focus(1, &[true, false, true]), 1);
        assert_eq!(restored_focus(0, &[false, true]), 0);
        assert_eq!(restored_focus(2, &[true, true, false]), 1);
        assert_eq!(restored_focus(9, &[true, true]), 1);
        assert_eq!(restored_focus(0, &[false]), 0);
    }

    /// The suggested workspace name is made of whole tab names and never ends in an ellipsis.
    #[test]
    fn workspace_suggestion_uses_whole_tab_names() {
        assert_eq!(workspace_suggestion(&["api"]), "api");
        assert_eq!(workspace_suggestion(&["api", "web", "docs"]), "api + web + docs");
        // "alpha-service + beta-service" is 28 columns; adding " + gamma-service" would pass 32.
        assert_eq!(
            workspace_suggestion(&["alpha-service", "beta-service", "gamma-service"]),
            "alpha-service + beta-service"
        );
        // A first name that is too long on its own is cut without "…".
        let long = "x".repeat(50);
        assert_eq!(workspace_suggestion(&[long.as_str(), "b"]), "x".repeat(32));
        // The next name does not fit: the first one stays whole.
        assert_eq!(workspace_suggestion(&["a".repeat(30).as_str(), "bb"]), "a".repeat(30));
        // Wide characters count by columns.
        assert_eq!(workspace_suggestion(&["日本語日本語日本語日本語日本語", "x"]), "日本語日本語日本語日本語日本語");
        assert_eq!(workspace_suggestion(&[]), "");
    }
}
