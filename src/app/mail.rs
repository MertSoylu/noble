//! Agent-to-agent messages on `App`: the pane list `noble panes` reads, the mail `noble send` leaves, and the
//! "Introduce agents" action. The file formats and the commands are in `crate::mail`.

use super::*;
use crate::mail::{self, IntroPeer, Message, Neighbors, Peer, PeerList};
use crate::term::layout::{Direction, neighbor};

/// How long after a message is pasted its Enter is sent. Pasted text and the key that submits it are kept apart, so
/// an agent's input box takes the paste as a whole before Enter (some debounce a paste that arrives with its Enter).
pub const ENTER_DELAY: Duration = Duration::from_millis(250);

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

    /// Delivers the messages waiting in this window's mail folder (`mail::take`).
    pub fn poll_mail(&mut self) {
        if !self.cfg.terminal.pane_messages {
            return;
        }
        let ready = mail::take_ready(
            &self.paths.data,
            std::process::id(),
            mail::window_token(),
            crate::util::unix_now(),
            |id| self.mail_enter.iter().any(|&(pending, _)| pending == id),
        );
        for msg in ready {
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
            // The agent may have exited since the paste: a bare Enter must not reach the shell then.
            if self.agent_state(id).is_none() {
                continue;
            }
            if let Some(p) = self.panes.get(&id).filter(|p| p.bracketed_paste()) {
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
