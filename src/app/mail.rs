//! Agent-to-agent messages on `App`: the pane list `noble panes` reads, the mail `noble send` leaves, and the
//! "Introduce agents" action. The file formats and the commands are in `crate::mail`.

use super::*;
use crate::mail::{self, IntroPeer, Message, Neighbors, Peer, PeerList};
use crate::term::layout::{Direction, neighbor};

/// How long after a message is pasted its Enter is sent. Pasted text and the key that submits it are kept apart, so
/// an agent's input box takes the paste as a whole before Enter (some debounce a paste that arrives with its Enter).
pub const ENTER_DELAY: Duration = Duration::from_millis(250);

/// A pasted agent message whose Enter is scheduled (`App::mail_enter`).
pub(super) struct PendingEnter {
    pub(super) pane: PaneId,
    pub(super) route: String,
    pub(super) at: Instant,
}

impl App {
    /// The panes of every tab as `noble panes` lists them, each with its neighbors in the tab's tiled layout.
    pub fn peer_list(&self) -> PeerList {
        let body = self.body();
        let mut panes = Vec::new();
        for (i, tab) in self.tabs.iter().enumerate() {
            let title = self.tab_title(i);
            let duel = self.duel_of_tab(i).is_some();
            let (rects, _) = tab.root.layout(body);
            for id in tab.panes() {
                let side = |d| neighbor(&rects, id, d);
                let neighbors = Neighbors {
                    left: side(Direction::Left),
                    right: side(Direction::Right),
                    up: side(Direction::Up),
                    down: side(Direction::Down),
                };
                let Some(p) = self.panes.get(&id) else { continue };
                let agent = self.agent_state(id);
                panes.push(Peer {
                    pane: id,
                    tab: tab.id,
                    tab_title: title.clone(),
                    agent: agent.map(|(kind, _)| kind.to_string()),
                    state: agent.map(|(_, state)| state.label().to_string()),
                    label: p.label(),
                    folder: crate::util::tilde(&p.shown_cwd()),
                    neighbors,
                    duel,
                    draft: p.draft,
                });
            }
        }
        PeerList { window: mail::window_token().to_string(), panes }
    }

    /// Writes the pane list for `noble panes` / `noble send` when it changed; with `pane_messages` off the list and
    /// the mail folder are removed, so the commands say the feature is off.
    pub fn share_peers(&mut self) {
        let instance = std::process::id();
        if !self.cfg.terminal.pane_messages {
            self.mail_held.clear();
            if self.peers_shared.take().is_some() {
                mail::clear(&self.paths.data, instance);
            }
            return;
        }
        let list = self.peer_list();
        if self.peers_shared.as_ref() != Some(&list) && mail::try_write_peers(&self.paths.data, instance, &list).is_ok()
        {
            self.peers_shared = Some(list);
        }
    }

    /// Delivers the messages waiting in this window's mail folder (`mail::take`) and retries any held messages.
    pub fn poll_mail(&mut self) {
        self.poll_mail_at(crate::util::unix_now());
    }

    /// `poll_mail` with an explicit clock, so tests can check message expiry without waiting `MAX_AGE_SECS`.
    pub fn poll_mail_at(&mut self, now: i64) {
        if !self.cfg.terminal.pane_messages {
            self.mail_held.clear();
            return;
        }
        // Retry previously held messages first (in order) so a pane gets its oldest waiting message before new ones.
        let held = std::mem::take(&mut self.mail_held);
        for msg in held {
            if self.mail_enter.iter().any(|e| e.pane == msg.to) {
                self.mail_held.push(msg);
            } else {
                self.deliver(msg, now);
            }
        }
        let ready = mail::take_ready(&self.paths.data, std::process::id(), mail::window_token(), now, |id| {
            self.mail_enter.iter().any(|e| e.pane == id) || self.mail_held.iter().any(|m| m.to == id)
        });
        for msg in ready {
            self.deliver(msg, now);
        }
    }

    /// Why `msg` must wait rather than be pasted or submitted right now: the target agent is asking the user for
    /// input (permission prompt, question) or the user has typed or pasted an unsent draft there.
    fn busy_reason(&self, pane: PaneId) -> Option<&'static str> {
        if matches!(self.agent_state(pane), Some((_, AgentState::NeedsYou))) {
            return Some("it is waiting for the user");
        }
        if self.panes.get(&pane).is_some_and(|p| p.draft) {
            return Some("it has an unsent draft");
        }
        None
    }

    /// Why `msg` may not reach its target now, checked against the live state rather than the list the sender read:
    /// both panes still open in one tab, an agent in the target, and bracketed paste on there.
    fn undeliverable(&self, msg: &Message) -> Option<&'static str> {
        let tab = self.tabs.iter().find(|t| t.root.contains(msg.to))?;
        if msg.from == msg.to || !tab.root.contains(msg.from) || !self.panes.contains_key(&msg.from) {
            return Some("the sender is not in the target's tab");
        }
        let target = self.panes.get(&msg.to)?;
        if self.agent_state(msg.to).is_none() {
            return Some("no agent runs there");
        }
        if !target.bracketed_paste() {
            return Some("its program takes no pasted input now");
        }
        None
    }

    fn deliver(&mut self, msg: Message, now: i64) {
        let from_agent = self.agent_state(msg.from).map(|(kind, _)| kind);
        let to_agent = self.agent_state(msg.to).map(|(kind, _)| kind);
        let route = format!("{} → {}", mail::pane_name(msg.from, from_agent), mail::pane_name(msg.to, to_agent));
        let missing = !self.tabs.iter().any(|t| t.root.contains(msg.to));
        if let Some(reason) = self.undeliverable(&msg).or(missing.then_some("that pane is closed")) {
            self.toast(ToastLevel::Warn, format!("message {route} not delivered: {reason}"));
            return;
        }
        // Hold while the target waits on the user or holds a draft; give up with a warning once MAX_AGE_SECS passes.
        if let Some(reason) = self.busy_reason(msg.to) {
            if now.saturating_sub(msg.sent) > mail::MAX_AGE_SECS {
                self.toast(ToastLevel::Warn, format!("message {route} not delivered: {reason}"));
            } else {
                self.mail_held.push(msg);
            }
            return;
        }
        let text = mail::delivery_text(msg.from, from_agent, &msg.text, &mail::cli_name());
        let Some(pane) = self.panes.get_mut(&msg.to) else { return };
        if !pane.paste(&text) {
            self.toast(ToastLevel::Warn, format!("message {route} not delivered: the pane is not reading its input"));
            return;
        }
        self.mail_enter.push(PendingEnter { pane: msg.to, route: route.clone(), at: Instant::now() + ENTER_DELAY });
        self.toast(ToastLevel::Info, format!("{route}: {}", crate::util::truncate(&msg.text, 60)));
    }

    /// Sends the Enter of each message whose `ENTER_DELAY` is over (`redraw_after` wakes the loop for it).
    pub(super) fn send_due_enters(&mut self) {
        let now = Instant::now();
        let (due, later): (Vec<_>, Vec<_>) = self.mail_enter.drain(..).partition(|e| e.at <= now);
        self.mail_enter = later;
        for entry in due {
            // The agent may have exited since the paste: a bare Enter must not reach the shell then.
            if self.agent_state(entry.pane).is_none() {
                continue;
            }
            // If the pane started waiting for the user or gained a draft after the paste, do not submit it.
            if let Some(reason) = self.busy_reason(entry.pane) {
                let target = self
                    .tabs
                    .iter()
                    .find(|t| t.root.contains(entry.pane))
                    .map(|t| ToastTarget::Pane { tab: t.id, pane: entry.pane });
                self.toast_target(
                    ToastLevel::Warn,
                    format!("message {} pasted, Enter skipped: {reason}", entry.route),
                    target,
                );
                continue;
            }
            if let Some(p) = self.panes.get(&entry.pane).filter(|p| p.bracketed_paste()) {
                p.write(b"\r");
            }
        }
    }

    /// When the next message's Enter is due (`redraw_after`).
    pub(super) fn mail_enter_wake(&self) -> Option<Duration> {
        let next = self.mail_enter.iter().map(|e| e.at).min()?;
        Some(next.saturating_duration_since(Instant::now()) + Duration::from_millis(1))
    }

    /// Tells every agent of the visible tab about the others and the two commands (`mail::intro_text`). The text is
    /// pasted, not submitted: the user adds the task and presses Enter. Needs two agents that take pasted input.
    pub fn introduce_agents(&mut self) {
        if !self.cfg.terminal.pane_messages {
            return self.no_op("agent messages are off (`pane_messages` in the config)");
        }
        let Some(tab) = self.current_tab() else { return self.no_op("open a terminal tab first") };
        let (rects, _) = tab.root.layout(self.body());
        let agents: Vec<IntroPeer> = tab
            .panes()
            .into_iter()
            .filter_map(|id| {
                let (kind, _) = self.agent_state(id)?;
                let p = self.panes.get(&id)?;
                Some(IntroPeer {
                    pane: id,
                    agent: Some(kind.to_string()),
                    folder: crate::util::tilde(&p.shown_cwd()),
                    side: None,
                })
            })
            .collect();
        if agents.len() < 2 {
            return self.no_op("introducing needs two agents in this tab");
        }
        // The commands must find this window's list at once.
        self.share_peers();
        let cli = mail::cli_name();
        let mut told = 0;
        for me in &agents {
            let id = me.pane;
            // Where each other agent sits seen from this one: the side the focus keys would move to.
            let sides: Vec<(&'static str, PaneId)> = [
                ("left", Direction::Left),
                ("right", Direction::Right),
                ("above", Direction::Up),
                ("below", Direction::Down),
            ]
            .into_iter()
            .filter_map(|(word, d)| neighbor(&rects, id, d).map(|n| (word, n)))
            .collect();
            let others: Vec<IntroPeer> = agents
                .iter()
                .filter(|o| o.pane != id)
                .map(|o| IntroPeer { side: sides.iter().find(|(_, n)| *n == o.pane).map(|(w, _)| *w), ..o.clone() })
                .collect();
            let text = mail::intro_text(id, &others, &cli);
            if let Some(p) = self.panes.get_mut(&id)
                && p.bracketed_paste()
                && p.paste(&text)
            {
                // The introduction is pasted for the user to finish and press Enter: it is an unsent draft.
                p.draft = true;
                told += 1;
            }
        }
        let text = if told == agents.len() {
            format!("introduced {told} agents · add the task in each and press Enter")
        } else {
            format!("introduced {told} of {} agents · the others take no pasted input now", agents.len())
        };
        self.toast(ToastLevel::Info, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use std::collections::HashMap;

    fn split_agent_app() -> (App, PaneId, PaneId) {
        let mut cfg = Config::default();
        cfg.terminal.project_picker = false;
        let mut app = App::headless(cfg, (120, 30));
        let _ = std::fs::create_dir_all(&app.paths.data);
        app.new_tab(std::env::temp_dir(), None, Some("work".into()));
        let a = app.tabs[0].focus;
        app.run(crate::keys::Action::SplitRight);
        let b = app.tabs[0].focus;
        // Enable bracketed paste in the target emulator and register both panes as agents.
        app.panes[&b].parser().process(b"\x1b[?2004h");
        let now = crate::util::unix_now();
        let rec = |event: &str, agent| crate::hooks::HookRecord {
            event: event.into(),
            message: None,
            ts: now,
            agent: Some(agent),
            session: None,
            subagents: 0,
        };
        app.apply_hook_records(HashMap::from([
            (a, rec("stop", crate::hooks::Agent::Codex)),
            (b, rec("stop", crate::hooks::Agent::Claude)),
        ]));
        (app, a, b)
    }

    fn queue(app: &App, from: PaneId, to: PaneId, text: &str, sent: i64) {
        let msg = Message { window: mail::window_token().to_string(), from, to, text: text.into(), sent };
        mail::post(&app.paths.data, std::process::id(), &msg).unwrap();
    }

    #[test]
    fn mail_waits_while_target_needs_user_or_has_draft_and_delivers_once_clear() {
        let (mut app, a, b) = split_agent_app();
        let now = crate::util::unix_now();
        // Target waits on a permission prompt: message is held, not pasted.
        app.apply_hook_records(HashMap::from([
            (
                a,
                crate::hooks::HookRecord {
                    event: "stop".into(),
                    message: None,
                    ts: now - 2,
                    agent: Some(crate::hooks::Agent::Codex),
                    session: None,
                    subagents: 0,
                },
            ),
            (
                b,
                crate::hooks::HookRecord {
                    event: crate::hooks::PERMISSION_REQUEST.into(),
                    message: Some("Claude asks to run Bash".into()),
                    ts: now - 1,
                    agent: Some(crate::hooks::Agent::Claude),
                    session: None,
                    subagents: 0,
                },
            ),
        ]));
        queue(&app, a, b, "review parser", now);
        app.poll_mail_at(now);
        assert_eq!(app.mail_held.len(), 1, "held while target needs user");
        assert!(app.mail_enter.is_empty(), "not pasted while target needs user");

        // Answering the prompt clears NeedsYou and does not leave a draft: next poll delivers it.
        app.pane_key(b, KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE));
        assert!(!app.panes[&b].draft, "answering a permission prompt is not an unsent draft");
        app.poll_mail_at(now + 1);
        assert!(app.mail_held.is_empty(), "delivered once target is clear");
        assert_eq!(app.mail_enter.len(), 1);
        app.mail_enter.clear();

        // Target holds a user-typed draft: message is held until Enter submits the draft.
        app.pane_key(b, KeyEvent::new(KeyCode::Char('h'), KeyModifiers::NONE));
        assert!(app.panes[&b].draft);
        queue(&app, a, b, "second message", now + 2);
        app.poll_mail_at(now + 2);
        assert_eq!(app.mail_held.len(), 1, "held while target holds a draft");
        assert!(app.mail_enter.is_empty());

        app.pane_key(b, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!app.panes[&b].draft);
        app.poll_mail_at(now + 3);
        assert!(app.mail_held.is_empty(), "delivered once draft was submitted");
        assert_eq!(app.mail_enter.len(), 1);
    }

    #[test]
    fn held_mail_warns_when_max_age_expires() {
        let (mut app, a, b) = split_agent_app();
        let now = crate::util::unix_now();
        app.pane_key(b, KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
        queue(&app, a, b, "too late", now);
        app.poll_mail_at(now);
        assert_eq!(app.mail_held.len(), 1);
        app.toasts.clear();
        app.poll_mail_at(now + mail::MAX_AGE_SECS + 1);
        assert!(app.mail_held.is_empty());
        assert!(
            app.toasts.iter().any(|t| t.level == ToastLevel::Warn
                && t.text.contains("not delivered")
                && t.text.contains("unsent draft")),
            "{:?}",
            app.toasts.iter().map(|t| &t.text).collect::<Vec<_>>()
        );
    }

    #[test]
    fn enter_is_skipped_and_user_warned_if_state_changes_after_paste() {
        let (mut app, a, b) = split_agent_app();
        let now = crate::util::unix_now();
        queue(&app, a, b, "hello", now);
        app.poll_mail_at(now);
        assert_eq!(app.mail_enter.len(), 1);
        // Before Enter fires, the user starts typing a draft (or a permission prompt arrives).
        app.pane_key(b, KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE));
        app.mail_enter[0].at = Instant::now() - Duration::from_millis(1);
        app.toasts.clear();
        app.send_due_enters();
        assert!(app.mail_enter.is_empty());
        assert!(
            app.toasts.iter().any(|t| t.level == ToastLevel::Warn && t.text.contains("Enter skipped")),
            "{:?}",
            app.toasts.iter().map(|t| &t.text).collect::<Vec<_>>()
        );
    }
}
