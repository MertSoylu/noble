//! Interpreting keyboard and mouse input.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

use super::agents::answers_prompt;
use super::palette::list_key;
use super::{App, Confirm, ConfirmAction, Drag, Hit, Overlay, ProjectAct, SortKey, ToastLevel, ToastTarget, View};
use crate::keys::{Action, Chord, legacy_key};
use crate::sensors::ProcInfo;
use crate::term::input::{encode_key, encode_mouse};
use crate::term::layout::{PaneId, ratio_from_point};
use crate::term::pane::key_mode;
use crate::theme::THEMES;

/// Ctrl held as a shortcut modifier. A character typed with AltGr (Ctrl+Alt on
/// Windows: '@', '\', '{' …) is text, not a shortcut.
pub(super) fn ctrl_held(k: &KeyEvent) -> bool {
    k.modifiers.contains(KeyModifiers::CONTROL)
        && !matches!(k.code, KeyCode::Char(c) if crate::term::input::is_altgr_char(k.modifiers, c))
}

/// Alt held as a shortcut modifier, not as the Alt half of AltGr.
pub(super) fn alt_held(k: &KeyEvent) -> bool {
    k.modifiers.contains(KeyModifiers::ALT)
        && !matches!(k.code, KeyCode::Char(c) if crate::term::input::is_altgr_char(k.modifiers, c))
}

impl App {
    /// Filtered and sorted process list.
    pub fn visible_procs(&self) -> Vec<ProcInfo> {
        let Some(s) = &self.sensors.last else { return Vec::new() };
        let q = self.system.filter.trim().to_lowercase();
        let mut list: Vec<ProcInfo> = s
            .procs
            .iter()
            .filter(|p| q.is_empty() || p.name.to_lowercase().contains(&q) || p.pid.to_string().starts_with(&q))
            .cloned()
            .collect();
        let desc = self.system.desc;
        list.sort_by(|a, b| {
            let ord = match self.system.sort {
                SortKey::Cpu => a.cpu.partial_cmp(&b.cpu).unwrap_or(std::cmp::Ordering::Equal),
                SortKey::Mem => a.mem.cmp(&b.mem),
                SortKey::Pid => a.pid.cmp(&b.pid),
                SortKey::Name => b.name.to_lowercase().cmp(&a.name.to_lowercase()),
            };
            if desc { ord.reverse() } else { ord }
        });
        list
    }

    pub(super) fn on_input(&mut self, e: Event) {
        match e {
            Event::Key(k) => {
                if k.kind != KeyEventKind::Release {
                    self.on_key(k);
                }
                // Any key event, a release too, shows the modifiers held now: the link highlight follows them.
                self.update_link_hover(None, k.modifiers);
            }
            Event::Mouse(m) => self.on_mouse(m),
            Event::Resize(w, h) => self.size = (w, h),
            Event::Paste(text) => self.on_paste(&text),
            // Only reported when the outer terminal supports focus reporting (`main` asks for it).
            Event::FocusGained => self.window_focused = Some(true),
            Event::FocusLost => {
                self.window_focused = Some(false);
                self.focus_top_since = None;
                self.update_link_hover(None, KeyModifiers::NONE);
                // The pointer may leave the window without another mouse event: a held notification counts down again.
                let now = Instant::now();
                for t in self.toasts.iter_mut() {
                    t.set_hovered(false, now);
                }
            }
        }
    }

    fn on_paste(&mut self, text: &str) {
        // Pasted text is not a command key: a pending prefix is dropped.
        self.prefix_armed = false;
        match &mut self.overlay {
            // Like a typed character: the query changed, so the best match is selected again.
            Some(Overlay::Palette(st)) => {
                st.query.push_str(text.lines().next().unwrap_or(""));
                st.selected = 0;
                st.refilter();
                return;
            }
            Some(Overlay::Prompt(p)) => {
                p.insert(text.lines().next().unwrap_or(""));
                return;
            }
            // A pasted folder path, or a search word.
            Some(Overlay::Picker(st)) => {
                st.query.push_str(text.lines().next().unwrap_or(""));
                st.selected = 0;
                st.refilter();
                return;
            }
            // The duel's task is the one field that takes a paste of several lines.
            Some(Overlay::Duel(_)) => {
                self.duel_paste(text);
                return;
            }
            // The keyboard reference's filter: a typed letter resets the selection and the scroll.
            Some(Overlay::Help(st)) => {
                st.query.push_str(text.lines().next().unwrap_or(""));
                st.selected = 0;
                st.scroll = 0;
                return;
            }
            // The key bindings' filter (`/`); while a key is awaited or a replace is asked, text is not taken.
            Some(Overlay::Bindings(st)) => {
                if st.filtering && st.capture.is_none() && st.replace.is_none() {
                    st.query.push_str(text.lines().next().unwrap_or(""));
                    st.selected = 0;
                }
                return;
            }
            Some(_) => return,
            None => {}
        }
        let line = text.lines().next().unwrap_or("");
        if self.search_paste(line) {
            return;
        }
        if let Some(id) = self.focused_pane().filter(|id| self.panes.contains_key(id)) {
            if self.panes.get(&id).is_some_and(|p| p.is_exited()) {
                return;
            }
            self.paste_into(id, text.to_string());
        } else if self.view == View::Bridge && self.bridge.filtering {
            self.bridge.filter.push_str(line);
            self.bridge.proj_sel = 0;
        } else if self.view == View::System && self.system.filtering {
            self.system.filter.push_str(line);
        } else if self.view == View::Settings && self.settings_filtering {
            self.settings_filter.push_str(line);
            self.settings_sel = 0;
        }
    }

    pub fn on_key(&mut self, raw: KeyEvent) {
        if self.boot.take().is_some() {
            return;
        }
        // Super, Hyper and Meta are never NOBLE's keys. A pane gets them only in the kitty form its program asked for
        // (`encode_key` sends nothing for them otherwise), and nothing else reads them.
        if raw.modifiers.intersects(KeyModifiers::SUPER | KeyModifiers::HYPER | KeyModifiers::META) {
            self.prefix_armed = false;
            if self.overlay.is_none() && self.search.is_none() && matches!(self.view, View::Term(_)) {
                self.term_key(raw);
            }
            return;
        }
        // NOBLE's screens and bindings see the legacy key (Ctrl+i is Tab, `keys::legacy_key`); a pane gets `raw`.
        let k = legacy_key(raw);
        // Esc cancels a pane drag: the release then does nothing.
        if k.code == KeyCode::Esc && matches!(self.drag, Some(Drag::Pane { .. })) {
            self.drag = None;
            return;
        }
        if self.overlay.is_some() {
            // A prefix armed before the overlay opened must not fire after it closes.
            self.prefix_armed = false;
            self.overlay_key(k);
            return;
        }
        if self.search.is_some() && !self.prefix_armed && self.search_key(k) {
            return;
        }
        let in_term = matches!(self.view, View::Term(_));
        // Only while the same pane is focused in a terminal; anything else drops it.
        if self.pass_next.take().is_some_and(|id| in_term && self.focused_pane() == Some(id)) {
            self.term_key(raw);
            return;
        }
        let chord = Chord::from_event(&k);
        if self.prefix_armed {
            self.prefix_armed = false;
            if chord == self.keymap.prefix {
                // Prefix twice: the key itself goes to the shell (routed like a typed key, so the scrollback resets).
                if in_term {
                    self.term_key(raw);
                }
            } else if k.code != KeyCode::Esc {
                match self.keymap.prefix_map.get(&chord).copied() {
                    Some(a) => self.run(a),
                    // "once": prefix + a direct shortcut sends that key to the app.
                    None if in_term && self.pass_once() && self.keymap.direct_map.contains_key(&chord) => {
                        self.term_key(raw)
                    }
                    None => {
                        // In a terminal a plain ? goes to the shell, so the hint is the key that reaches NOBLE.
                        let help = if in_term {
                            self.keymap.term_hint(Action::Help, self.focused_locked())
                        } else {
                            self.keymap.hint(Action::Help)
                        };
                        let help = help.map(|h| format!(" · {h} for keys")).unwrap_or_default();
                        self.toast(ToastLevel::Warn, format!("{} {chord} is not bound{help}", self.keymap.prefix));
                    }
                }
            }
            return;
        }
        if chord == self.keymap.prefix {
            self.prefix_armed = true;
            if !self.ui_state.data.prefix_used {
                self.edit_ui_state(|d| d.prefix_used = true);
            }
            return;
        }
        if let Some(a) = self.keymap.direct_map.get(&chord).copied() {
            if !(in_term && (self.focused_locked() || self.keymap.shell_first.contains(&chord))) {
                self.run(a);
                return;
            }
            if in_term && !self.focused_locked() {
                self.tell_shell_key(&chord, a);
            }
        }
        match self.view {
            View::Bridge => self.bridge_key(k),
            View::System => self.system_key(k),
            View::Settings => self.settings_key(k),
            View::Term(_) => self.term_key(raw),
        }
    }

    /// A shell key with a NOBLE shortcut goes to the shell. The first time each one does, a notice
    /// says how to reach NOBLE's action instead (once ever: `UiStateData::shell_keys_told`).
    fn tell_shell_key(&mut self, chord: &Chord, action: Action) {
        let key = chord.to_string();
        if self.ui_state.data.shell_keys_told.contains(&key) {
            return;
        }
        self.edit_ui_state(|d| d.shell_keys_told.push(key.clone()));
        let opens = if action == Action::Palette { " for commands" } else { "" };
        let text = match self.keymap.prefix_key(action) {
            Some(k) => format!("{key} went to the shell · NOBLE: {} {k}{opens}", self.keymap.prefix),
            None => format!("{key} went to the shell · Settings → Leave shell keys to the shell"),
        };
        self.toast(ToastLevel::Info, text);
    }

    fn term_key(&mut self, k: KeyEvent) {
        let Some(id) = self.focused_pane() else { return };
        if self.panes.get(&id).is_some_and(|p| p.is_exited()) {
            let plain = !ctrl_held(&k) && !alt_held(&k);
            match k.code {
                KeyCode::Enter if k.modifiers.is_empty() => {
                    self.restart_pane(id);
                }
                KeyCode::Char('r') if plain => {
                    self.restart_pane(id);
                }
                KeyCode::Char('x') if plain => self.close_pane(id),
                _ => {}
            }
            return;
        }
        self.pane_key(id, k);
    }

    /// A key typed to a pane's program: the pane's normal input path (its modes, the command clock, the prompt
    /// answer). The Agent Inbox's quick answers use it too. `false` when the key did not reach the pane.
    pub(super) fn pane_key(&mut self, id: PaneId, k: KeyEvent) -> bool {
        let answering = matches!(self.agent_state(id), Some((_, super::AgentState::NeedsYou))) && answers_prompt(&k);
        let Some(p) = self.panes.get_mut(&id) else { return false };
        p.selection = None;
        p.scroll_reset();
        let (mode, alt) = {
            let parser = p.parser();
            (key_mode(&parser), parser.screen().alternate_screen())
        };
        // A shell that marks command starts (OSC 133;C) times them itself. For one that does not
        // (cmd.exe, bash 3.2) the last Enter starts the clock, so a continuation line of a
        // multi-line command does not count its typing time. Ctrl+C at the prompt drops the line.
        if !alt && !p.start_marks {
            if k.code == KeyCode::Enter {
                p.command_started = Some(Instant::now());
            } else {
                let interrupt = k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL);
                p.edited = !(interrupt && p.command_started.is_none());
            }
        }
        if !p.write(&encode_key(&k, mode)) {
            self.input_refused();
            return false;
        }
        // Track whether the user has an unsent draft in the pane (`app/mail.rs`). Answering a permission prompt,
        // submitting with plain Enter, or cancelling with Ctrl+C clears it; typing text (including Shift+Enter
        // newlines) sets it.
        if answering
            || (k.code == KeyCode::Enter && k.modifiers.is_empty())
            || (matches!(k.code, KeyCode::Char('c' | 'C')) && ctrl_held(&k))
        {
            p.draft = false;
        } else if (matches!(k.code, KeyCode::Char(_) | KeyCode::Tab) && !ctrl_held(&k) && !alt_held(&k))
            || (k.code == KeyCode::Enter && k.modifiers == KeyModifiers::SHIFT)
        {
            p.draft = true;
        }
        if answers_prompt(&k) {
            self.answer_prompt(id);
        }
        true
    }

    fn overlay_key(&mut self, k: KeyEvent) {
        if matches!(self.overlay, Some(Overlay::Menu(_))) {
            self.menu_key(k);
            return;
        }
        let Some(mut ov) = self.overlay.take() else { return };
        let ctrl = ctrl_held(&k);
        let keep = match &mut ov {
            // The shortcut that opens the palette closes it again (a plain character is text, not a shortcut).
            Overlay::Palette(_)
                if (ctrl || alt_held(&k) || !matches!(k.code, KeyCode::Char(_)))
                    && self.keymap.direct_map.get(&Chord::from_event(&k)) == Some(&Action::Palette) =>
            {
                false
            }
            Overlay::Palette(st) if list_key(k.code, ctrl, st.selected, st.matches.len()).is_some() => {
                st.selected = list_key(k.code, ctrl, st.selected, st.matches.len()).unwrap_or(st.selected);
                st.scroll.follow();
                true
            }
            Overlay::Palette(st) => match k.code {
                KeyCode::Esc => false,
                KeyCode::Enter => {
                    if let Some(item) = st.current().cloned() {
                        self.run_palette(item.cmd);
                    }
                    // The command may have opened a new overlay (e.g. rename).
                    return;
                }
                // In the notification list: copies the selected text, whatever Enter does with it.
                KeyCode::Char('y') if ctrl => {
                    if let Some(super::PaletteCmd::Notice { text, .. }) = st.current().map(|i| i.cmd.clone()) {
                        self.copy_notice(&text);
                        return;
                    }
                    true
                }
                KeyCode::Backspace => {
                    st.query.pop();
                    st.selected = 0;
                    st.refilter();
                    true
                }
                KeyCode::Char('u') if ctrl => {
                    st.query.clear();
                    st.selected = 0;
                    st.refilter();
                    true
                }
                KeyCode::Char(c) if !ctrl && !alt_held(&k) => {
                    st.query.push(c);
                    st.selected = 0;
                    st.refilter();
                    true
                }
                _ => true,
            },
            Overlay::Picker(st) if list_key(k.code, ctrl, st.selected, st.matches.len()).is_some() => {
                st.selected = list_key(k.code, ctrl, st.selected, st.matches.len()).unwrap_or(st.selected);
                true
            }
            Overlay::Picker(st) => match k.code {
                KeyCode::Esc => false,
                KeyCode::Enter => {
                    if let Overlay::Picker(st) = ov {
                        self.picker_choose(st);
                    }
                    return;
                }
                KeyCode::Backspace => {
                    st.query.pop();
                    st.selected = 0;
                    st.refilter();
                    true
                }
                KeyCode::Char('u') if ctrl => {
                    st.query.clear();
                    st.selected = 0;
                    st.refilter();
                    true
                }
                KeyCode::Char(c) if !ctrl && !alt_held(&k) => {
                    st.query.push(c);
                    st.selected = 0;
                    st.refilter();
                    true
                }
                _ => true,
            },
            // Menu keys are handled in `menu_key`; they never reach here.
            Overlay::Menu(_) => true,
            Overlay::Welcome(w) => {
                let rows = w.rows();
                let n = rows.len();
                match k.code {
                    KeyCode::Enter | KeyCode::Char(' ') => {
                        self.finish_welcome(w, true);
                        return;
                    }
                    KeyCode::Esc => {
                        self.finish_welcome(w, false);
                        return;
                    }
                    KeyCode::Up | KeyCode::BackTab | KeyCode::Char('k') => w.row = (w.row + n - 1) % n,
                    KeyCode::Down | KeyCode::Tab | KeyCode::Char('j') => w.row = (w.row + 1) % n,
                    KeyCode::Left | KeyCode::Char('h') => self.welcome_step(w, rows[w.row.min(n - 1)], -1),
                    KeyCode::Right | KeyCode::Char('l') => self.welcome_step(w, rows[w.row.min(n - 1)], 1),
                    _ => {}
                }
                true
            }
            Overlay::Themes(p) => {
                let n = THEMES.len();
                let to = match k.code {
                    KeyCode::Up | KeyCode::Char('k') => Some(p.selected.saturating_sub(1)),
                    KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => Some((p.selected + 1).min(n - 1)),
                    KeyCode::PageUp => Some(p.selected.saturating_sub(8)),
                    KeyCode::PageDown => Some((p.selected + 8).min(n - 1)),
                    KeyCode::Home => Some(0),
                    KeyCode::End => Some(n - 1),
                    _ => None,
                };
                match k.code {
                    KeyCode::Esc => {
                        self.cancel_picker(&ov);
                        false
                    }
                    KeyCode::Enter | KeyCode::Char(' ') => {
                        self.set_theme(THEMES[p.selected].name);
                        false
                    }
                    _ => {
                        if let Some(to) = to {
                            p.selected = to;
                            self.preview_theme(to);
                        }
                        true
                    }
                }
            }
            Overlay::Schemes(p) => {
                let n = self.scheme_options().len();
                let step = |p: &mut super::SchemePicker, d: i32| {
                    p.selected = (p.selected as i32 + d).clamp(0, n as i32 - 1) as usize;
                };
                match k.code {
                    KeyCode::Esc => {
                        // Undo the preview.
                        self.cfg.terminal.colors = p.original.clone();
                        false
                    }
                    KeyCode::Enter | KeyCode::Char(' ') => {
                        if let Some(name) = self.scheme_options().get(p.selected).cloned() {
                            self.set_term_colors(&name);
                        }
                        false
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        step(p, -1);
                        self.preview_scheme(p.selected);
                        true
                    }
                    KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => {
                        step(p, 1);
                        self.preview_scheme(p.selected);
                        true
                    }
                    KeyCode::PageUp => {
                        step(p, -8);
                        self.preview_scheme(p.selected);
                        true
                    }
                    KeyCode::PageDown => {
                        step(p, 8);
                        self.preview_scheme(p.selected);
                        true
                    }
                    KeyCode::Home => {
                        p.selected = 0;
                        self.preview_scheme(0);
                        true
                    }
                    KeyCode::End => {
                        p.selected = n.saturating_sub(1);
                        self.preview_scheme(p.selected);
                        true
                    }
                    _ => true,
                }
            }
            Overlay::AgentHooks { selected, scroll } => {
                let n = crate::hooks::Agent::ALL.len();
                let sel = (*selected).min(n - 1);
                match k.code {
                    KeyCode::Esc | KeyCode::Char('q') => false,
                    KeyCode::Up | KeyCode::Char('k') => {
                        *selected = sel.saturating_sub(1);
                        scroll.follow();
                        true
                    }
                    KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => {
                        *selected = (sel + 1).min(n - 1);
                        scroll.follow();
                        true
                    }
                    KeyCode::Enter | KeyCode::Char(' ') => {
                        self.toggle_agent_hooks(crate::hooks::Agent::ALL[sel]);
                        true
                    }
                    _ => true,
                }
            }
            Overlay::Launchers { selected, scroll } => {
                let list = self.installed_launchers();
                let sel = (*selected).min(list.len().saturating_sub(1));
                match k.code {
                    KeyCode::Esc | KeyCode::Char('q') => false,
                    KeyCode::Up | KeyCode::Char('k') => {
                        *selected = sel.saturating_sub(1);
                        scroll.follow();
                        true
                    }
                    KeyCode::Down | KeyCode::Char('j') | KeyCode::Tab => {
                        *selected = (sel + 1).min(list.len().saturating_sub(1));
                        scroll.follow();
                        true
                    }
                    KeyCode::Enter | KeyCode::Char(' ') => {
                        if let Some(&i) = list.get(sel) {
                            self.change_launcher(i, false, 1);
                        }
                        true
                    }
                    KeyCode::Left | KeyCode::Right | KeyCode::Char('h' | 'l') => {
                        let dir = if matches!(k.code, KeyCode::Left | KeyCode::Char('h')) { -1 } else { 1 };
                        if let Some(&i) = list.get(sel) {
                            self.change_launcher(i, true, dir);
                        }
                        true
                    }
                    _ => true,
                }
            }
            // Typed keys filter the rows, so the letters (and `?` once something is typed) are text.
            // ↑↓ select a row, ⏎ runs it; esc clears the filter first, then closes.
            Overlay::Help(st) => match k.code {
                KeyCode::Esc if !st.query.is_empty() => {
                    st.query.clear();
                    st.selected = 0;
                    st.scroll = 0;
                    true
                }
                KeyCode::Esc | KeyCode::Char('?') if st.query.is_empty() => false,
                KeyCode::Enter => {
                    let query = st.query.clone();
                    if self.help_run(&query, st.selected) {
                        return;
                    }
                    true
                }
                KeyCode::Up => {
                    st.selected = st.selected.saturating_sub(1);
                    self.help_follow(st);
                    true
                }
                KeyCode::Down => {
                    let last = self.help_actions(&st.query).len().saturating_sub(1);
                    st.selected = (st.selected + 1).min(last);
                    self.help_follow(st);
                    true
                }
                KeyCode::PageUp => {
                    st.selected = st.selected.saturating_sub(8);
                    self.help_follow(st);
                    true
                }
                KeyCode::PageDown => {
                    let last = self.help_actions(&st.query).len().saturating_sub(1);
                    st.selected = (st.selected + 8).min(last);
                    self.help_follow(st);
                    true
                }
                KeyCode::Home => {
                    st.selected = 0;
                    st.scroll = 0;
                    true
                }
                KeyCode::End => {
                    st.selected = self.help_actions(&st.query).len().saturating_sub(1);
                    self.help_follow(st);
                    true
                }
                KeyCode::Backspace => {
                    st.query.pop();
                    st.selected = 0;
                    st.scroll = 0;
                    true
                }
                KeyCode::Char('u') if ctrl => {
                    st.query.clear();
                    st.selected = 0;
                    st.scroll = 0;
                    true
                }
                KeyCode::Char(c) if !ctrl && !alt_held(&k) => {
                    st.query.push(c);
                    st.selected = 0;
                    st.scroll = 0;
                    true
                }
                _ => true,
            },
            Overlay::Bindings(st) => self.bindings_key(st, k),
            Overlay::Inbox(st) => self.inbox_key(st, k),
            Overlay::Duel(view) => self.duel_key(view, k),
            Overlay::Confirm(_) => match k.code {
                // Enter is deliberately not "yes": these dialogs guard destructive actions, so only y confirms.
                KeyCode::Char('y' | 'Y') => {
                    if let Overlay::Confirm(c) = ov {
                        self.confirm(c.action);
                    }
                    return;
                }
                KeyCode::Char('n' | 'N') | KeyCode::Esc => false,
                _ => true,
            },
            Overlay::Prompt(p) => match k.code {
                KeyCode::Esc => false,
                KeyCode::Enter => {
                    if let Overlay::Prompt(p) = ov {
                        self.submit_prompt(p);
                    }
                    return;
                }
                KeyCode::Tab | KeyCode::BackTab if p.purpose.add_mode().is_some() => {
                    if let Some(mode) = p.purpose.add_mode() {
                        p.set_add_mode(mode.next());
                    }
                    true
                }
                KeyCode::Backspace => {
                    p.backspace();
                    true
                }
                KeyCode::Delete => {
                    p.delete();
                    true
                }
                KeyCode::Left => {
                    p.move_cursor(p.cursor.saturating_sub(1));
                    true
                }
                KeyCode::Right => {
                    p.move_cursor(p.cursor + 1);
                    true
                }
                KeyCode::Home => {
                    p.move_cursor(0);
                    true
                }
                KeyCode::End => {
                    p.move_cursor(usize::MAX);
                    true
                }
                KeyCode::Char('a') if ctrl => {
                    p.move_cursor(0);
                    true
                }
                KeyCode::Char('e') if ctrl => {
                    p.move_cursor(usize::MAX);
                    true
                }
                KeyCode::Char('u') if ctrl => {
                    p.clear();
                    true
                }
                KeyCode::Char(c) if !ctrl && !alt_held(&k) => {
                    p.insert(c.encode_utf8(&mut [0u8; 4]));
                    true
                }
                _ => true,
            },
        };
        if keep && self.overlay.is_none() {
            self.overlay = Some(ov);
        }
    }

    fn move_project(&mut self, delta: i32) {
        let n = self.visible_projects().len();
        if n == 0 {
            return;
        }
        self.bridge.proj_sel = (self.bridge.proj_sel as i32 + delta).clamp(0, n as i32 - 1) as usize;
        self.bridge.scroll.follow();
    }

    /// Directory of the selected project (for launchers and "open folder").
    fn bridge_target_dir(&self) -> Option<PathBuf> {
        self.selected_project().map(|p| p.path.clone())
    }

    /// `o` and the "Folder" button: the selected project's folder in the file manager. With no
    /// project selected (empty list, a filter without matches) it says so instead of doing nothing.
    fn open_selected_folder(&mut self) {
        match self.bridge_target_dir() {
            Some(p) => self.open_in_file_manager(&p),
            None => self.toast(ToastLevel::Info, "select a project first"),
        }
    }

    fn open_selected(&mut self) {
        match self.selected_project().map(|p| p.path.clone()) {
            Some(p) => self.open_project_shell(p),
            None => self.run(Action::NewTab),
        }
    }

    /// Clears the Home project filter while keeping the selected project selected in the full list.
    fn clear_home_filter(&mut self) {
        let keep = self.visible_projects().get(self.bridge.proj_sel).copied();
        self.bridge.filtering = false;
        self.bridge.filter.clear();
        if let Some(idx) = keep {
            self.bridge.proj_sel = idx;
        }
    }

    fn bridge_key(&mut self, k: KeyEvent) {
        let ctrl = ctrl_held(&k);
        if self.bridge.filtering {
            match k.code {
                KeyCode::Esc => self.clear_home_filter(),
                // End typing and keep the filter and selection so launcher letters, o, T and → act on it.
                KeyCode::Tab | KeyCode::Right => self.bridge.filtering = false,
                KeyCode::Enter => {
                    self.bridge.filtering = false;
                    if self.selected_project().is_some() {
                        self.open_selected();
                        self.clear_home_filter();
                    }
                }
                KeyCode::Backspace => {
                    if self.bridge.filter.pop().is_none() {
                        self.bridge.filtering = false;
                    }
                    self.bridge.proj_sel = 0;
                }
                KeyCode::Up => self.move_project(-1),
                KeyCode::Down => self.move_project(1),
                KeyCode::Char(c) if !ctrl && !alt_held(&k) => {
                    self.bridge.filter.push(c);
                    self.bridge.proj_sel = 0;
                }
                _ => {}
            }
            return;
        }
        // The focused quick action lasts only while ←/→/⏎ act on it; any other key leaves it.
        let act = self.bridge.proj_act.take();
        match (k.code, act) {
            (KeyCode::Right, None) if self.selected_project().is_some() => {
                self.bridge.proj_act = Some(ProjectAct::Pin);
                return;
            }
            (KeyCode::Right, Some(_)) => {
                self.bridge.proj_act = Some(ProjectAct::More);
                return;
            }
            (KeyCode::Left, Some(ProjectAct::More)) => {
                self.bridge.proj_act = Some(ProjectAct::Pin);
                return;
            }
            (KeyCode::Left | KeyCode::Esc, Some(_)) => return,
            (KeyCode::Enter, Some(ProjectAct::Pin)) => {
                if let Some(p) = self.bridge_target_dir() {
                    self.toggle_pin(&p);
                }
                self.bridge.proj_act = Some(ProjectAct::Pin);
                return;
            }
            (KeyCode::Enter, Some(ProjectAct::More)) => {
                let row = self.bridge.proj_sel;
                // The menu opens under the ⋯ button, as with a click.
                let at = self.hits.iter().find(|(_, h)| *h == Hit::ProjectAct(row, ProjectAct::More)).map(|(r, _)| r);
                let (x, y) = at.map(|r| (r.x, r.y)).unwrap_or((0, 0));
                self.project_action(row, ProjectAct::More, x, y + 1);
                return;
            }
            _ => {}
        }
        let launcher = match k.code {
            KeyCode::Char(c) if !ctrl && !alt_held(&k) => {
                self.quick_launchers().find(|(_, l)| l.key.starts_with(c)).map(|(i, _)| i)
            }
            _ => None,
        };
        if let Some(i) = launcher {
            let dir = self.bridge_target_dir();
            self.launch(i, dir);
            return;
        }
        // `T` lists the selected project's tasks, when it has any. A launcher on `T` keeps the key
        // (launchers are checked first) and the hint is left out while one holds it.
        let has_tasks = self.selected_project().is_some_and(|p| !p.tasks.is_empty());
        if k.code == KeyCode::Char('T') && has_tasks && !ctrl && !alt_held(&k) {
            self.open_task_list();
            return;
        }
        match k.code {
            KeyCode::Up | KeyCode::Char('k') => self.move_project(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_project(1),
            KeyCode::PageUp => self.move_project(-8),
            KeyCode::PageDown => self.move_project(8),
            KeyCode::Home => self.move_project(-10_000),
            KeyCode::End => self.move_project(10_000),
            KeyCode::Enter => self.open_selected(),
            KeyCode::Char('/') => self.start_home_filter(),
            KeyCode::Esc => {
                if !self.bridge.filter.is_empty() {
                    self.clear_home_filter();
                } else {
                    self.go_last_tab(false);
                }
            }
            KeyCode::Char('t') => self.run(Action::NewTab),
            KeyCode::Char('m') => self.run(Action::System),
            KeyCode::Char('s') => self.run(Action::Settings),
            KeyCode::Char('p' | ':') => self.run(Action::Palette),
            KeyCode::Char('?') => self.run(Action::Help),
            KeyCode::Char('q') => self.request_quit(),
            KeyCode::Char('c') if ctrl => self.request_quit(),
            KeyCode::Char('w') => self.run(Action::SaveWorkspace),
            KeyCode::Char('r') => self.rescan_projects(),
            KeyCode::Char('R') => self.refresh_ai(),
            KeyCode::Char('a') => self.run(Action::AddProjectFolder),
            KeyCode::Char('A') => self.run(Action::AddProject),
            KeyCode::Char('o') => self.open_selected_folder(),
            KeyCode::Char(c @ '1'..='9') => self.go_tab(c as usize - '0' as usize),
            _ => {}
        }
    }

    /// Home's "/": the project filter starts empty.
    fn start_home_filter(&mut self) {
        self.bridge.filtering = true;
        self.bridge.filter.clear();
        self.bridge.proj_sel = 0;
    }

    /// System's "/": the process filter starts empty.
    fn start_system_filter(&mut self) {
        self.system.filtering = true;
        self.system.filter.clear();
    }

    /// System's "K" and its button: asks before terminating the selected process.
    fn terminate_selected(&mut self) {
        let procs = self.visible_procs();
        if let Some(p) = self.system.selected_pid.and_then(|pid| procs.iter().find(|p| p.pid == pid)) {
            self.request_kill(p.pid, p.started, p.name.clone());
        } else {
            self.toast(ToastLevel::Info, "select a process first (↑/↓)");
        }
    }

    fn system_key(&mut self, k: KeyEvent) {
        let ctrl = ctrl_held(&k);
        if self.system.filtering {
            match k.code {
                KeyCode::Esc => {
                    self.system.filtering = false;
                    self.system.filter.clear();
                }
                KeyCode::Enter => self.system.filtering = false,
                KeyCode::Backspace => {
                    if self.system.filter.pop().is_none() {
                        self.system.filtering = false;
                    }
                }
                KeyCode::Up => self.move_proc(-1),
                KeyCode::Down => self.move_proc(1),
                KeyCode::Char(c) if !ctrl && !alt_held(&k) => self.system.filter.push(c),
                _ => {}
            }
            return;
        }
        match k.code {
            KeyCode::Up | KeyCode::Char('k') => self.move_proc(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_proc(1),
            KeyCode::PageUp => self.move_proc(-15),
            KeyCode::PageDown => self.move_proc(15),
            KeyCode::Home => self.move_proc(-100_000),
            KeyCode::End => self.move_proc(100_000),
            KeyCode::Char('c') if !ctrl => self.set_sort(SortKey::Cpu),
            KeyCode::Char('m') => self.set_sort(SortKey::Mem),
            KeyCode::Char('p') => self.set_sort(SortKey::Pid),
            KeyCode::Char('n') => self.set_sort(SortKey::Name),
            KeyCode::Char('/') => self.start_system_filter(),
            KeyCode::Char('K') | KeyCode::Delete => self.terminate_selected(),
            KeyCode::Esc => {
                if self.system.filter.is_empty() {
                    self.close_system();
                } else {
                    self.system.filter.clear();
                }
            }
            KeyCode::Char('q') => self.close_system(),
            KeyCode::Char('c') if ctrl => self.close_system(),
            KeyCode::Char('?') => self.run(Action::Help),
            KeyCode::Char(':') => self.run(Action::Palette),
            KeyCode::Char(c @ '1'..='9') => self.go_tab(c as usize - '0' as usize),
            _ => {}
        }
    }

    fn set_sort(&mut self, key: SortKey) {
        if self.system.sort == key {
            self.system.desc = !self.system.desc;
        } else {
            self.system.sort = key;
            self.system.desc = !matches!(key, SortKey::Name | SortKey::Pid);
        }
    }

    fn move_proc(&mut self, delta: i32) {
        let procs = self.visible_procs();
        if procs.is_empty() {
            return;
        }
        let cur = self.system.selected_pid.and_then(|pid| procs.iter().position(|p| p.pid == pid));
        let next = match cur {
            Some(i) => (i as i32 + delta).clamp(0, procs.len() as i32 - 1) as usize,
            None => 0,
        };
        self.system.selected_pid = Some(procs[next].pid);
        self.system.scroll.follow();
    }

    // ─── Mouse ──────────────────────────────────────────────────────────────

    pub(super) fn hit_at(&self, x: u16, y: u16) -> Option<Hit> {
        self.hits.iter().rev().find(|(r, _)| r.contains(Position { x, y })).map(|(_, h)| h.clone())
    }

    /// The pane under a scroll helper (the position bar or the "↓ live" chip): everything but a
    /// left click (the wheel, right and middle click) acts on the pane content below it.
    fn pane_under(&self, x: u16, y: u16, pane: PaneId) -> Option<Hit> {
        self.hits
            .iter()
            .rev()
            .find(|(r, h)| r.contains(Position { x, y }) && matches!(h, Hit::Pane { pane: p, .. } if *p == pane))
            .map(|(_, h)| h.clone())
    }

    pub(super) fn tab_of(&self, pane: PaneId) -> Option<usize> {
        self.tabs.iter().position(|t| t.root.contains(pane))
    }

    /// The current index of a tab by its stable id; `None` once it has closed.
    pub(super) fn tab_index(&self, id: crate::term::TabId) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    fn forward_mouse(&mut self, pane: PaneId, inner: Rect, m: &MouseEvent) -> bool {
        let Some(p) = self.panes.get(&pane) else { return false };
        let (mode, enc) = {
            let parser = p.parser();
            (parser.screen().mouse_protocol_mode(), parser.screen().mouse_protocol_encoding())
        };
        let col = m.column.saturating_sub(inner.x).min(inner.width.saturating_sub(1));
        let row = m.row.saturating_sub(inner.y).min(inner.height.saturating_sub(1));
        match encode_mouse(m, col, row, mode, enc) {
            Some(bytes) => {
                if !p.write(&bytes) {
                    self.input_refused();
                }
                true
            }
            None => false,
        }
    }

    fn pane_wants_mouse(&self, pane: PaneId) -> bool {
        self.panes
            .get(&pane)
            .map(|p| p.parser().screen().mouse_protocol_mode() != crate::vt100::MouseProtocolMode::None)
            .unwrap_or(false)
    }

    /// The pointer on a notification pauses its countdown; off it, the countdown goes on.
    fn hold_toasts(&mut self, x: u16, y: u16) {
        let over = match self.hit_at(x, y) {
            Some(Hit::Toast(id)) => Some(id),
            _ => None,
        };
        let now = Instant::now();
        for t in self.toasts.iter_mut() {
            t.set_hovered(over == Some(t.id), now);
        }
    }

    /// A click dismisses a notification (by its id: the list may have changed since the last frame) and
    /// goes where it leads (`follow_toast`).
    fn toast_clicked(&mut self, id: u64) {
        let Some(i) = self.toasts.iter().position(|t| t.id == id) else { return };
        let toast = self.toasts.remove(i);
        self.dirty = true;
        if let Some(target) = toast.target {
            self.follow_toast(target);
        }
    }

    /// Goes where a notification leads: a config error opens the config file at its line, a pane's
    /// notification shows the pane. Choosing the notification in the list does the same.
    pub(super) fn follow_toast(&mut self, target: ToastTarget) {
        match target {
            ToastTarget::Config { line: Some(line) } => {
                let path = self.paths.config.clone();
                self.open_link(crate::term::link::Link::File { path, line: Some(line), col: None });
            }
            ToastTarget::Config { line: None } => self.run(Action::OpenConfig),
            ToastTarget::Pane { tab, pane } => self.show_toast_pane(tab, pane),
            ToastTarget::AgentHooks => self.open_agent_hooks(),
        }
    }

    /// Whether a notification still leads somewhere: a pane's notification needs its tab and pane to be open.
    pub fn toast_target_open(&self, target: &ToastTarget) -> bool {
        match target {
            ToastTarget::Pane { tab, pane } => self.toast_pane_tab(*tab, *pane).is_some(),
            ToastTarget::Config { .. } | ToastTarget::AgentHooks => true,
        }
    }

    /// The tab a notification's pane is in now: the tab it was raised in, or the one the pane was moved to
    /// (`move_pane_to_tab`); pane ids are never reused.
    fn toast_pane_tab(&self, tab: crate::term::TabId, pane: PaneId) -> Option<usize> {
        self.tab_index(tab)
            .filter(|&ti| self.tabs[ti].root.contains(pane))
            .or_else(|| self.tabs.iter().position(|t| t.root.contains(pane)))
    }

    /// Shows a notification's pane: its tab is switched to and the pane focused. A zoomed tab that shows
    /// another pane goes back to its layout first, so the pane is visible (as `jump_to_agent`). Nothing moves
    /// when the tab or the pane has closed.
    fn show_toast_pane(&mut self, tab: crate::term::TabId, pane: PaneId) {
        let Some(ti) = self.toast_pane_tab(tab, pane) else {
            self.toast(ToastLevel::Info, "that pane has closed");
            return;
        };
        if self.tabs[ti].zoomed && self.tabs[ti].focus != pane {
            self.tabs[ti].zoomed = false;
            // A zoom animation still running would draw its pane over the tiled layout.
            self.zoom_anim = None;
        }
        self.focus_pane(pane);
    }

    fn on_mouse(&mut self, m: MouseEvent) {
        self.hover = Some((m.column, m.row));
        self.track_focus_edge(m.column, m.row);
        self.hold_toasts(m.column, m.row);
        if self.boot.is_some() {
            if matches!(m.kind, MouseEventKind::Down(_)) {
                self.boot = None;
            }
            return;
        }
        // Every mouse event carries the pointer and the modifiers: the link highlight follows them.
        self.update_link_hover(Some((m.column, m.row)), m.modifiers);
        match m.kind {
            MouseEventKind::Down(btn) => self.mouse_down(btn, &m),
            MouseEventKind::Drag(MouseButton::Left) => self.mouse_drag(&m),
            MouseEventKind::Drag(_) => {
                if let Some(Drag::Forward { pane, inner }) = &self.drag {
                    self.forward_mouse(*pane, *inner, &m);
                }
            }
            MouseEventKind::Up(_) => self.mouse_up(&m),
            MouseEventKind::ScrollUp => self.mouse_wheel(&m, 1),
            MouseEventKind::ScrollDown => self.mouse_wheel(&m, -1),
            MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight => {
                if self.overlay.is_none() {
                    let hit = match self.hit_at(m.column, m.row) {
                        Some(Hit::ScrollLive(pane) | Hit::ScrollTrack { pane, .. }) => {
                            self.pane_under(m.column, m.row, pane)
                        }
                        hit => hit,
                    };
                    if let Some(Hit::Pane { pane, inner }) = hit {
                        self.forward_mouse(pane, inner, &m);
                    }
                }
            }
            MouseEventKind::Moved => {
                // Moving without a button: the release was lost (e.g. outside the window), end a divider
                // drag so the deferred PTY resize happens.
                if matches!(self.drag, Some(Drag::Divider { .. } | Drag::Pane { .. })) {
                    self.drag = None;
                }
                let over = match self.hit_at(m.column, m.row) {
                    Some(Hit::Pane { pane, inner }) if self.overlay.is_none() => Some((pane, inner)),
                    _ => None,
                };
                if let Some((pane, inner)) = over
                    && Some(pane) == self.focused_pane()
                {
                    self.forward_mouse(pane, inner, &m);
                }
            }
        }
    }

    fn mouse_down(&mut self, btn: MouseButton, m: &MouseEvent) {
        let (x, y) = (m.column, m.row);
        // Only left clicks count towards a double click: a right click before a left click is not one.
        let left = btn == MouseButton::Left;
        let quick = left
            && self
                .last_click
                .is_some_and(|(t, lx, ly)| t.elapsed() < Duration::from_millis(450) && lx == x && ly == y);
        if left {
            self.last_click = Some((Instant::now(), x, y));
            // 1 → 2 → 3 → back to 1 while the clicks keep coming quickly on the same cell.
            self.click_streak = if quick { self.click_streak % 3 + 1 } else { 1 };
        }
        // A double click is the second click of a streak: the third (a line selection in a pane) and the fourth
        // (the streak starts over) must not run a double-click action again (zoom, rename, open).
        let double = quick && self.click_streak == 2;
        // A click ends a pending prefix (the next key is a plain key again).
        self.prefix_armed = false;
        // A click ends the keyboard focus on a project's quick actions.
        self.bridge.proj_act = None;
        let Some(mut hit) = self.hit_at(x, y) else { return };
        if btn != MouseButton::Left
            && let Hit::ScrollLive(pane) | Hit::ScrollTrack { pane, .. } = hit
            && let Some(under) = self.pane_under(x, y, pane)
        {
            hit = under;
        }
        let shift = m.modifiers.contains(KeyModifiers::SHIFT);
        // Right click: context menu for a tab, a pane title and a project.
        if btn == MouseButton::Right && self.overlay.is_none() {
            match &hit {
                Hit::Tab(id) => {
                    if let Some(i) = self.tab_index(*id) {
                        self.open_tab_menu(i, x, y + 1);
                    }
                    return;
                }
                Hit::PaneTitle(p) => return self.open_pane_menu(*p, x, y + 1),
                Hit::Project(row) => {
                    self.bridge.proj_sel = *row;
                    if let Some(p) = self.selected_project().map(|p| p.path.clone()) {
                        self.open_project_menu(p, x, y + 1);
                    }
                    return;
                }
                _ => {}
            }
        }
        // Another button acts only where it has a meaning of its own; a right or middle click never presses a
        // button, confirms a dialog or follows a toast.
        if btn != MouseButton::Left {
            let own = matches!(
                (&hit, btn),
                (Hit::Pane { .. } | Hit::Backdrop, _)
                    | (Hit::Tab(_), MouseButton::Middle)
                    | (Hit::Setting(_), MouseButton::Right)
            );
            if !own {
                return;
            }
        }
        match hit {
            Hit::Backdrop if matches!(self.overlay, Some(Overlay::Welcome { .. })) => {}
            Hit::Backdrop => {
                // Clicking outside a selector cancels it, preview included.
                if let Some(ov) = self.overlay.take() {
                    self.cancel_picker(&ov);
                }
            }
            // Inert: an overlay box, or a revealed focus-mode bar's empty cells (`Hit::Bar`): nothing happens.
            Hit::Inert | Hit::Bar => {}
            Hit::TabBridge => self.view = View::Bridge,
            Hit::TabSystem => self.open_system(),
            Hit::TabSettings => self.open_settings(),
            // Middle click closes a tab, as in a browser (asks first while something runs in it).
            Hit::Tab(id) => {
                let Some(i) = self.tab_index(id) else { return };
                if btn == MouseButton::Middle {
                    self.request_close_tab(i);
                } else if double && self.view == View::Term(i) {
                    self.rename_tab_prompt(i);
                } else {
                    self.go_tab(i + 1);
                    self.drag = Some(Drag::Tab { id });
                }
            }
            Hit::CommandBadge(p) => self.show_last_command(p),
            Hit::PaneTitle(p) => {
                self.focus_pane(p);
                // A double click on the title zooms the pane, or puts it back.
                if double
                    && btn == MouseButton::Left
                    && let Some(ti) = self.tab_of(p)
                {
                    self.toggle_zoom(ti, p);
                    // A third click starts over rather than undoing the zoom.
                    self.last_click = None;
                    self.click_streak = 0;
                } else if btn == MouseButton::Left && self.overlay.is_none() {
                    // A drag of the title moves the pane: in a split tab, or into another tab.
                    self.drag = Some(Drag::Pane { pane: p, start: (x, y), moved: false, drop: None });
                }
            }
            Hit::MenuItem(i) => {
                let cmd = match &self.overlay {
                    Some(Overlay::Menu(m)) => m.items.get(i).filter(|it| it.enabled).map(|it| it.cmd.clone()),
                    _ => None,
                };
                if let Some(cmd) = cmd {
                    self.run_menu(cmd);
                }
            }
            Hit::ProjectAct(row, act) => self.project_action(row, act, x, y + 1),
            Hit::PromptMode(mode) => {
                if let Some(Overlay::Prompt(p)) = &mut self.overlay
                    && p.purpose.add_mode().is_some()
                {
                    p.set_add_mode(mode);
                }
            }
            Hit::Update => self.start_update(),
            Hit::UpdateDismiss => self.dismiss_update(),
            Hit::HooksOffer => self.accept_hooks_offer(),
            Hit::HooksOfferDismiss => self.dismiss_hooks_offer(),
            Hit::ProjectPr => {
                let url = self.selected_project().and_then(|p| self.project_pr(p)).map(|pr| pr.url.clone());
                if let Some(url) = url {
                    self.open_link(crate::term::link::Link::Url(url));
                }
            }
            Hit::Toast(id) => self.toast_clicked(id),
            Hit::Duel(h) => self.duel_click(h),
            Hit::Port(port) => self.open_link(crate::term::link::Link::Url(format!("http://localhost:{port}"))),
            Hit::TabClose(id) => {
                if let Some(i) = self.tab_index(id) {
                    self.request_close_tab(i);
                }
            }
            Hit::NewTab => self.run(Action::NewTab),
            Hit::HomeAction(action) => self.run(action),
            Hit::Palette => self.run(Action::Palette),
            Hit::HiddenTabs => self.open_tab_list(),
            Hit::FocusAlert(id) => {
                if let Some(i) = self.tab_index(id) {
                    self.go_tab(i + 1);
                }
            }
            Hit::Pane { pane, inner } => {
                if let Some(ti) = self.tab_of(pane) {
                    self.tabs[ti].focus = pane;
                }
                let ctrl = m.modifiers.contains(KeyModifiers::CONTROL);
                if btn == MouseButton::Left && ctrl && self.open_link_at(pane) {
                    return;
                }
                let wants = self.pane_wants_mouse(pane) && !shift;
                match btn {
                    MouseButton::Left => {
                        if wants {
                            self.forward_mouse(pane, inner, m);
                            self.drag = Some(Drag::Forward { pane, inner });
                        } else {
                            for p in self.panes.values_mut() {
                                p.selection = None;
                            }
                            let at = (y.saturating_sub(inner.y), x.saturating_sub(inner.x));
                            // Double click selects the word, triple click the line; a plain click
                            // starts a drag selection. (With mouse reporting on and no shift, the
                            // click went to the app above.)
                            let multi = match self.click_streak {
                                2 => self.panes.get(&pane).and_then(|p| p.word_selection(at.0, at.1)),
                                3 => self.panes.get(&pane).and_then(|p| p.line_selection(at.0)),
                                _ => None,
                            };
                            if let Some(sel) = multi {
                                if let Some(p) = self.panes.get_mut(&pane) {
                                    p.selection = Some(sel);
                                }
                                if self.cfg.terminal.copy_on_select
                                    && let Some(t) = self.panes.get(&pane).and_then(|p| p.selected_text())
                                {
                                    self.set_clipboard(&t, true);
                                }
                            } else {
                                if let Some(p) = self.panes.get_mut(&pane) {
                                    p.selection = Some(p.selection_at(at.0, at.1));
                                }
                                self.drag = Some(Drag::Select { pane, inner });
                            }
                        }
                    }
                    MouseButton::Right | MouseButton::Middle => {
                        if self.panes.get(&pane).is_some_and(|p| p.is_exited()) {
                            return;
                        }
                        if wants {
                            self.forward_mouse(pane, inner, m);
                            // Its drag and release reach the program too (`mouse_up`), as the left button's do.
                            self.drag = Some(Drag::Forward { pane, inner });
                        } else {
                            self.paste_clipboard(pane);
                        }
                    }
                }
            }
            Hit::PaneZoom(id) => {
                if let Some(ti) = self.tab_of(id) {
                    self.toggle_zoom(ti, id);
                }
            }
            Hit::PaneClose(id) => self.request_close_pane(id),
            Hit::PaneRestart(id) => {
                self.focus_pane(id);
                self.restart_pane(id);
            }
            Hit::PaneCloseExited(id) => self.close_pane(id),
            Hit::ScrollLive(id) => {
                self.focus_pane(id);
                if let Some(p) = self.panes.get(&id) {
                    p.scroll_reset();
                }
            }
            Hit::ScrollTrack { pane, track } => {
                self.focus_pane(pane);
                if let Some(p) = self.panes.get(&pane) {
                    let (history, rows) = (p.history_len(), p.size.0 as usize);
                    p.scroll_to_line(crate::ui::terminal::track_line(track, y, history + rows), history);
                }
            }
            Hit::Divider { tab, div } => self.drag = Some(Drag::Divider { tab, div }),
            Hit::Project(i) => {
                if self.bridge.proj_sel == i && double {
                    self.open_selected();
                } else {
                    self.bridge.proj_sel = i;
                }
            }
            Hit::OpenSelected => self.open_selected(),
            // The same action as Home's `a` key.
            Hit::AddProject => self.run(Action::AddProjectFolder),
            Hit::AiRefresh => self.refresh_ai(),
            Hit::SettingsSection(first) => {
                self.settings_sel = first;
                self.settings_follow = true;
            }
            Hit::Setting(i)
                if self.settings_items().get(i)
                    == Some(&super::SettingItem::Setting(super::SettingKey::TermColors)) =>
            {
                self.settings_sel = i;
                self.open_scheme_picker();
            }
            Hit::Setting(i)
                if self.settings_items().get(i) == Some(&super::SettingItem::Setting(super::SettingKey::Theme)) =>
            {
                self.settings_sel = i;
                self.open_theme_picker();
            }
            Hit::Setting(i) => {
                self.settings_sel = i;
                if let Some(item) = self.settings_items().get(i).copied() {
                    let dir = self.setting_click_dir(i, item, x, btn);
                    self.activate_setting(item, dir);
                }
            }
            Hit::AgentHook(i) => {
                if let Some(Overlay::AgentHooks { selected, .. }) = &mut self.overlay {
                    *selected = i;
                }
                if let Some(&agent) = crate::hooks::Agent::ALL.get(i) {
                    self.toggle_agent_hooks(agent);
                }
            }
            Hit::LaunchShow(i) | Hit::LaunchKey(i) => {
                if let Some(Overlay::Launchers { selected, .. }) = &mut self.overlay
                    && let Some(row) =
                        self.launchers.iter().enumerate().filter(|(_, (_, ok))| *ok).position(|(j, _)| j == i)
                {
                    *selected = row;
                }
                self.change_launcher(i, matches!(hit, Hit::LaunchKey(_)), 1);
            }
            Hit::ThemeOption(i) => {
                if let Some(t) = THEMES.get(i) {
                    self.overlay = None;
                    self.set_theme(t.name);
                }
            }
            Hit::TermScheme(i) => {
                if let Some(name) = self.scheme_options().get(i).cloned() {
                    self.overlay = None;
                    self.set_term_colors(&name);
                }
            }
            Hit::PaneSplit { pane, dir } => {
                if let Some(ti) = self.tab_of(pane) {
                    self.tabs[ti].focus = pane;
                    self.view = View::Term(ti);
                    self.split(dir);
                }
            }
            Hit::Launcher(i) => {
                let dir = self.bridge_target_dir();
                self.launch(i, dir);
            }
            Hit::MoreLaunchers => {
                if let Some(path) = self.bridge_target_dir() {
                    self.open_start_menu(path, x, y);
                }
            }
            Hit::ProjectTask(i) => self.run_project_task(i),
            Hit::ClaudeContinue => self.continue_claude(),
            Hit::BgSession(i) => self.attach_bg_session(i),
            Hit::OpenFiles => self.open_selected_folder(),
            Hit::Proc(pid) => self.system.selected_pid = Some(pid),
            Hit::SortCol(k) => self.set_sort(k),
            Hit::SystemFilter => self.start_system_filter(),
            Hit::SystemTerminate => self.terminate_selected(),
            Hit::HomeSearch => self.start_home_filter(),
            Hit::BindingsRow(i) => self.bindings_click(i, double),
            Hit::Inbox => self.open_inbox(),
            Hit::InboxRow(pane) => self.inbox_click(pane),
            Hit::InboxAnswer(answer) => self.inbox_chip(answer),
            Hit::InboxHooks => self.open_agent_hooks(),
            Hit::HelpRow(i) => {
                if let Some(Overlay::Help(st)) = &self.overlay {
                    let query = st.query.clone();
                    self.help_run(&query, i);
                }
            }
            Hit::PaletteItem(i) => {
                if let Some(Overlay::Palette(st)) = &mut self.overlay {
                    st.selected = i;
                    if let Some(item) = st.current().cloned() {
                        self.overlay = None;
                        self.run_palette(item.cmd);
                    }
                }
            }
            Hit::PickerRow(i) => {
                if let Some(Overlay::Picker(mut st)) = self.overlay.take() {
                    st.selected = i;
                    self.picker_choose(st);
                }
            }
            Hit::ConfirmYes => {
                if let Some(Overlay::Confirm(c)) = self.overlay.take() {
                    self.confirm(c.action);
                }
            }
            Hit::ConfirmNo => self.overlay = None,
            Hit::WelcomeRow(i) => {
                if let Some(Overlay::Welcome(w)) = &mut self.overlay {
                    w.row = i;
                }
            }
            Hit::WelcomeStep(i, dir) => {
                // Taken out for the step (it previews on `self`), then put back.
                if let Some(Overlay::Welcome(mut w)) = self.overlay.take() {
                    if let Some(row) = w.rows().get(i).copied() {
                        w.row = i;
                        self.welcome_step(&mut w, row, dir);
                    }
                    self.overlay = Some(Overlay::Welcome(w));
                }
            }
            Hit::WelcomePrefix(i) => {
                if let Some(Overlay::Welcome(w)) = &mut self.overlay {
                    w.prefix = i;
                    w.row = w.rows().iter().position(|r| *r == super::WelcomeRow::Prefix).unwrap_or(w.row);
                }
            }
            Hit::WelcomeDone => {
                if let Some(Overlay::Welcome(w)) = self.overlay.take() {
                    self.finish_welcome(&w, true);
                }
            }
        }
    }

    /// Which way a click on a settings row steps: right click and the left half of a "‹ value ›"
    /// chip go backward, everything else forward.
    fn setting_click_dir(&self, i: usize, item: super::SettingItem, x: u16, btn: MouseButton) -> i32 {
        if btn == MouseButton::Right {
            return -1;
        }
        let super::SettingItem::Setting(key) = item else { return 1 };
        if key.is_toggle() || key.opens_popup() {
            return 1;
        }
        let Some(row) = self.hits.iter().rev().find(|(_, h)| *h == Hit::Setting(i)).map(|(r, _)| *r) else {
            return 1;
        };
        // The chip is drawn right-aligned, two columns inside the row (see `ui::settings::setting_row`).
        let w = crate::util::width(&self.setting_choice(key, row.width)) as u16;
        let start = row.right().saturating_sub(2).saturating_sub(w);
        if x >= start && x < start + w / 2 { -1 } else { 1 }
    }

    fn mouse_drag(&mut self, m: &MouseEvent) {
        let (x, y) = (m.column, m.row);
        match &self.drag {
            Some(Drag::Divider { tab, div }) => {
                let ratio = ratio_from_point(div, x, y);
                if let Some(i) = self.tab_index(*tab)
                    && self.view == View::Term(i)
                {
                    let body = self.body();
                    self.tabs[i].root.resize(&div.path, ratio, body);
                }
            }
            Some(Drag::Select { pane, inner }) => {
                let (pane, inner) = (*pane, *inner);
                let row = y.clamp(inner.y, inner.bottom().saturating_sub(1)) - inner.y;
                let col = x.clamp(inner.x, inner.right().saturating_sub(1)) - inner.x;
                if let Some(p) = self.panes.get_mut(&pane) {
                    p.drag_selection(row, col);
                }
            }
            Some(Drag::Forward { pane, inner }) => {
                let (pane, inner) = (*pane, *inner);
                self.forward_mouse(pane, inner, m);
            }
            Some(Drag::Pane { pane, start, moved, .. }) => {
                let (pane, start) = (*pane, *start);
                let moved = *moved || start != (x, y);
                let drop = if moved { self.drop_at(pane, x, y) } else { None };
                self.drag = Some(Drag::Pane { pane, start, moved, drop });
            }
            Some(Drag::Tab { id }) => {
                let Some(from) = self.tab_index(*id) else { return };
                // Each tab's slot on the bar: its hit rect plus the "× " after it.
                let slot = |i: usize| {
                    self.hits
                        .iter()
                        .find(|(_, h)| *h == Hit::Tab(self.tabs[i].id))
                        .map(|(r, _)| (r.x, r.right() + 2, r.y))
                };
                let Some((f0, f1, bar_y)) = slot(from) else { return };
                let target = (0..self.tabs.len())
                    .filter(|&i| i != from)
                    .find_map(|i| slot(i).filter(|&(a, b, _)| x >= a && x < b).map(|(a, b, _)| (i, a, b)));
                let Some((to, t0, t1)) = target else { return };
                // Only move once the pointer would be over the dragged tab after the move; with tabs of
                // different widths it would otherwise land on the other tab and swap back (jitter).
                let w = f1 - f0;
                let past = if to > from { x >= t1.saturating_sub(w) } else { x < t0 + w };
                if past && y <= bar_y + 1 {
                    self.move_tab(from, to);
                    // The tab rects are stale until the next frame; several drag events can arrive
                    // before it, so no further move until then.
                    self.hits.retain(|(_, h)| !matches!(h, Hit::Tab(_) | Hit::TabClose(_)));
                }
            }
            None => {}
        }
    }

    fn mouse_up(&mut self, m: &MouseEvent) {
        match self.drag.take() {
            Some(Drag::Select { pane, .. }) => {
                let text = self.panes.get(&pane).and_then(|p| p.selected_text());
                match text {
                    Some(t) if self.cfg.terminal.copy_on_select => self.set_clipboard(&t, true),
                    Some(_) => {}
                    None => {
                        if let Some(p) = self.panes.get_mut(&pane) {
                            p.selection = None;
                        }
                    }
                }
            }
            Some(Drag::Forward { pane, inner }) => {
                self.forward_mouse(pane, inner, m);
            }
            // The drop is the one shown while dragging; a release where it would change nothing does nothing. A press
            // right after a drag is no double click, even where another title has come to lie.
            Some(Drag::Pane { pane, moved, drop, .. }) => {
                if moved {
                    self.last_click = None;
                    self.click_streak = 0;
                }
                if let Some(drop) = drop {
                    self.apply_drop(pane, drop);
                } else if moved && self.drop_too_small(pane, m.column, m.row) {
                    self.no_room_toast();
                }
            }
            _ => {}
        }
    }

    fn mouse_wheel(&mut self, m: &MouseEvent, dir: i32) {
        let query = match &self.overlay {
            Some(Overlay::Help(st)) => Some(st.query.clone()),
            _ => None,
        };
        if let Some(query) = query {
            let max = self.help_geometry(&query).map_or(0, |g| g.max_scroll());
            if let Some(Overlay::Help(st)) = &mut self.overlay {
                st.scroll = if dir > 0 { st.scroll.saturating_sub(3) } else { (st.scroll + 3).min(max) };
            }
            return;
        }
        if matches!(self.overlay, Some(Overlay::Bindings(_))) {
            self.bindings_wheel(dir);
            return;
        }
        if let Some(Overlay::Themes(p)) = &mut self.overlay {
            p.selected = if dir > 0 { p.selected.saturating_sub(1) } else { (p.selected + 1).min(THEMES.len() - 1) };
            let sel = p.selected;
            self.preview_theme(sel);
            return;
        }
        if let Some(Overlay::Schemes(p)) = &mut self.overlay {
            let n = self.term_schemes.len() + 1;
            p.selected = if dir > 0 { p.selected.saturating_sub(1) } else { (p.selected + 1).min(n - 1) };
            let sel = p.selected;
            self.preview_scheme(sel);
            return;
        }
        if let Some(Overlay::Palette(st)) = &mut self.overlay {
            st.scroll.wheel(dir, 3);
            return;
        }
        if let Some(Overlay::Inbox(st)) = &mut self.overlay {
            st.scroll.wheel(dir, 1);
            return;
        }
        if let Some(Overlay::Launchers { scroll, .. } | Overlay::AgentHooks { scroll, .. }) = &mut self.overlay {
            scroll.wheel(dir, 1);
            return;
        }
        if let Some(Overlay::Picker(st)) = &mut self.overlay {
            st.selected = if dir > 0 {
                st.selected.saturating_sub(1)
            } else {
                (st.selected + 1).min(st.matches.len().saturating_sub(1))
            };
            return;
        }
        // A menu taller than the window scrolls with its selection, so the wheel moves that.
        if let Some(Overlay::Menu(menu)) = &mut self.overlay {
            let last = menu.items.len().saturating_sub(1);
            menu.selected = if dir > 0 { menu.selected.saturating_sub(1) } else { (menu.selected + 1).min(last) };
            return;
        }
        if self.overlay.is_some() {
            return;
        }
        if self.view == View::Settings {
            // The wheel scrolls the page (clamped when drawn); the selection stays where it is.
            self.settings_scroll =
                if dir > 0 { self.settings_scroll.saturating_sub(3) } else { self.settings_scroll.saturating_add(3) };
            self.settings_follow = false;
            return;
        }
        let hit = match self.hit_at(m.column, m.row) {
            Some(Hit::ScrollLive(pane) | Hit::ScrollTrack { pane, .. }) => self.pane_under(m.column, m.row, pane),
            hit => hit,
        };
        match hit {
            Some(Hit::Pane { pane, inner }) => {
                if self.pane_wants_mouse(pane) {
                    self.forward_mouse(pane, inner, m);
                    return;
                }
                let Some(p) = self.panes.get(&pane) else { return };
                let (alt, mode) = {
                    let parser = p.parser();
                    (parser.screen().alternate_screen(), key_mode(&parser))
                };
                if alt {
                    // On the alternate screen (less, man…) the wheel becomes arrow keys.
                    let code = if dir > 0 { KeyCode::Up } else { KeyCode::Down };
                    let bytes = encode_key(&KeyEvent::new(code, KeyModifiers::NONE), mode);
                    let mut sent = true;
                    for _ in 0..3 {
                        sent &= p.write(&bytes);
                    }
                    if !sent {
                        self.input_refused();
                    }
                } else {
                    p.scroll(dir * 3);
                }
            }
            Some(Hit::Project(_) | Hit::ProjectAct(..)) => self.bridge.scroll.wheel(dir, 3),
            Some(Hit::Proc(_)) => self.system.scroll.wheel(dir, 3),
            _ => {}
        }
    }
}

/// Clipboard use from input: copying a selection out and pasting text into a pane.
impl App {
    pub fn set_clipboard(&mut self, text: &str, announce: bool) {
        match self.clipboard.set(text) {
            Some(via) => {
                if announce {
                    let n = text.chars().count();
                    let how = if via == crate::clipboard::Copied::Terminal { " via the terminal" } else { "" };
                    self.toast(ToastLevel::Ok, format!("copied {n} chars{how}"));
                }
            }
            None => self.toast(ToastLevel::Warn, "clipboard unavailable"),
        }
    }

    /// Pastes the system clipboard into a pane.
    pub fn paste_clipboard(&mut self, pane: PaneId) {
        match self.clipboard.get() {
            Some(text) => self.paste_into(pane, text),
            None => self.toast(ToastLevel::Warn, "clipboard unavailable — paste with your terminal's shortcut"),
        }
    }

    /// Pastes text into a pane. Text with a line break would run as commands in an app without bracketed paste
    /// (cmd, older PowerShell, a plain `sh`): that asks first.
    pub fn paste_into(&mut self, pane: PaneId, text: String) {
        let Some(p) = self.panes.get_mut(&pane) else { return };
        let bracketed = p.parser().screen().bracketed_paste();
        if !bracketed && text.contains(['\n', '\r']) {
            let lines = text.lines().count().max(1);
            let s = if lines == 1 { "" } else { "s" };
            self.overlay = Some(Overlay::Confirm(Confirm {
                title: "PASTE".into(),
                body: format!("{lines} line{s} — each may run as a command. Paste?"),
                yes: "paste",
                action: ConfirmAction::Paste { pane, text },
            }));
            return;
        }
        self.paste_now(pane, &text);
    }

    /// Pastes text into a pane at once, the scroll back at the newest output. Text the program did not take (too
    /// much is waiting for it, or it has exited) gets a toast: a big paste is never dropped in silence.
    pub(super) fn paste_now(&mut self, pane: PaneId, text: &str) {
        let Some(p) = self.panes.get_mut(&pane) else { return };
        p.scroll_reset();
        if !text.is_empty() {
            p.draft = true;
        }
        if !p.paste(text) {
            self.toast(ToastLevel::Warn, "paste too large, or the program is not reading its input: part was not sent");
        }
    }

    /// Input the program did not take (`Pane::write` refused it): a toast says so, once while it shows.
    pub(super) fn input_refused(&mut self) {
        const TEXT: &str = "input not sent: the program is not reading its input";
        if !self.toasts.iter().any(|t| t.text == TEXT) {
            self.toast(ToastLevel::Warn, TEXT);
        }
    }
}
