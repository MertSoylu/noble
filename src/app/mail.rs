//! Agent-to-agent messages on `App`: the pane list `noble panes` reads, the mail `noble send` leaves, and the
//! "Introduce agents" action. The file formats and the commands are in `crate::mail`.

use super::*;
use crate::mail::{self, Message, Peer, PeerList};

/// How long after a message is pasted its Enter is sent. Pasted text and the key that submits it are kept apart, so
/// an agent's input box takes the paste as a whole before Enter (some debounce a paste that arrives with its Enter).
pub const ENTER_DELAY: Duration = Duration::from_millis(250);

impl App {
    /// The panes of every tab as `noble panes` lists them.
    pub fn peer_list(&self) -> PeerList {
        let mut panes = Vec::new();
        for (i, tab) in self.tabs.iter().enumerate() {
            let title = self.tab_title(i);
            for id in tab.panes() {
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
                });
            }
        }
        PeerList { panes }
    }

    /// Writes the pane list for `noble panes` / `noble send` when it changed; with `pane_messages` off the list and
    /// the mail folder are removed, so the commands say the feature is off.
    pub fn share_peers(&mut self) {
        let instance = std::process::id();
        if !self.cfg.terminal.pane_messages {
            if self.peers_shared.take().is_some() {
                mail::clear(&self.paths.data, instance);
            }
            return;
        }
        let list = self.peer_list();
        if self.peers_shared.as_ref() != Some(&list) {
            mail::write_peers(&self.paths.data, instance, &list);
            self.peers_shared = Some(list);
        }
    }

    /// Delivers the messages waiting in this window's mail folder (`mail::take`).
    pub fn poll_mail(&mut self) {
        if !self.cfg.terminal.pane_messages {
            return;
        }
        for msg in mail::take(&self.paths.data, std::process::id(), crate::util::unix_now()) {
            self.deliver(&msg);
        }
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

    fn deliver(&mut self, msg: &Message) {
        let from_agent = self.agent_state(msg.from).map(|(kind, _)| kind);
        let to_agent = self.agent_state(msg.to).map(|(kind, _)| kind);
        let route = format!("{} → {}", mail::pane_name(msg.from, from_agent), mail::pane_name(msg.to, to_agent));
        let missing = !self.tabs.iter().any(|t| t.root.contains(msg.to));
        if let Some(reason) = self.undeliverable(msg).or(missing.then_some("that pane is closed")) {
            self.toast(ToastLevel::Warn, format!("message {route} not delivered: {reason}"));
            return;
        }
        let text = mail::delivery_text(msg.from, from_agent, &msg.text, &mail::cli_name());
        let Some(pane) = self.panes.get_mut(&msg.to) else { return };
        if !pane.paste(&text) {
            self.toast(ToastLevel::Warn, format!("message {route} not delivered: the pane is not reading its input"));
            return;
        }
        self.mail_enter.push((msg.to, Instant::now() + ENTER_DELAY));
        self.toast(ToastLevel::Info, format!("{route}: {}", crate::util::truncate(&msg.text, 60)));
    }

    /// Sends the Enter of each message whose `ENTER_DELAY` is over (`redraw_after` wakes the loop for it).
    pub(super) fn send_due_enters(&mut self) {
        let now = Instant::now();
        let (due, later): (Vec<_>, Vec<_>) = self.mail_enter.drain(..).partition(|(_, at)| *at <= now);
        self.mail_enter = later;
        for (id, _) in due {
            if let Some(p) = self.panes.get(&id) {
                p.write(b"\r");
            }
        }
    }

    /// When the next message's Enter is due (`redraw_after`).
    pub(super) fn mail_enter_wake(&self) -> Option<Duration> {
        let next = self.mail_enter.iter().map(|(_, at)| *at).min()?;
        Some(next.saturating_duration_since(Instant::now()) + Duration::from_millis(1))
    }

    /// Tells every agent of the visible tab about the others and the two commands (`mail::intro_text`). The text is
    /// pasted, not submitted: the user adds the task and presses Enter. Needs two agents that take pasted input.
    pub fn introduce_agents(&mut self) {
        if !self.cfg.terminal.pane_messages {
            return self.no_op("agent messages are off (`pane_messages` in the config)");
        }
        let Some(tab) = self.current_tab() else { return self.no_op("open a terminal tab first") };
        let agents: Vec<(PaneId, Option<String>, String)> = tab
            .panes()
            .into_iter()
            .filter_map(|id| {
                let (kind, _) = self.agent_state(id)?;
                let p = self.panes.get(&id)?;
                Some((id, Some(kind.to_string()), crate::util::tilde(&p.shown_cwd())))
            })
            .collect();
        if agents.len() < 2 {
            return self.no_op("introducing needs two agents in this tab");
        }
        // The commands must find this window's list at once.
        self.share_peers();
        let cli = mail::cli_name();
        let mut told = 0;
        for (id, _, _) in &agents {
            let others: Vec<_> = agents.iter().filter(|(o, _, _)| o != id).cloned().collect();
            let text = mail::intro_text(*id, &others, &cli);
            if let Some(p) = self.panes.get_mut(id)
                && p.bracketed_paste()
                && p.paste(&text)
            {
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
