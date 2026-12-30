//! Agent tracking: the state of the AI agents running in panes (from their hook records, their own OSC 7501 state
//! reports, or guessed from the launcher command / window title), their badges and the session lists shown on Home
//! and in the tab strip.

use std::collections::HashMap;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::*;

/// An agent session's state from its last hook event. While subagents still run the
/// session is working even after the main answer ended (`stop`); a question from the agent
/// or one of its subagents (a permission prompt) still needs you, at once; a failed turn is an error. A tool the
/// agent ran (Cursor reports those) means it is working.
pub(super) fn hook_state(rec: &crate::hooks::HookRecord) -> Option<AgentState> {
    use crate::hooks::{NOTIFICATION, PERMISSION_REQUEST, PROMPT, SESSION_START, STOP, STOP_FAILURE, TOOL_USE};
    let state = match rec.event.as_str() {
        PROMPT | TOOL_USE => AgentState::Working,
        NOTIFICATION | PERMISSION_REQUEST => AgentState::NeedsYou,
        STOP_FAILURE => return Some(AgentState::Error),
        STOP | SESSION_START => AgentState::Idle,
        _ => return None,
    };
    Some(if state == AgentState::Idle && rec.subagents > 0 { AgentState::Working } else { state })
}

/// The state an agent's own report (OSC 7501) shows: a turn that is done is the user's turn, like idle.
pub(super) fn report_state(state: crate::term::pane::ReportState) -> AgentState {
    use crate::term::pane::ReportState;
    match state {
        ReportState::Working => AgentState::Working,
        ReportState::Blocked => AgentState::NeedsYou,
        ReportState::Error => AgentState::Error,
        ReportState::Idle | ReportState::Done => AgentState::Idle,
    }
}

/// Two records of one permission prompt: the agent sends a permission request and a notification for it, in
/// either order. Both need you, so only the first one is announced.
fn same_prompt(old: &crate::hooks::HookRecord, new: &crate::hooks::HookRecord) -> bool {
    use crate::hooks::{NOTIFICATION, PERMISSION_REQUEST};
    matches!(
        (old.event.as_str(), new.event.as_str()),
        (PERMISSION_REQUEST, NOTIFICATION) | (NOTIFICATION, PERMISSION_REQUEST)
    ) && hook_state(old) == hook_state(new)
}

/// A question or permission prompt the user answered (`App::answer_prompt`): the record that showed it and when
/// (Unix seconds, like the records).
#[derive(Clone, Debug)]
pub(super) struct Answered {
    rec: crate::hooks::HookRecord,
    pub(super) at: i64,
}

impl Answered {
    /// Whether `rec` belongs to the answered prompt: the answered record itself, or the other record of that prompt
    /// (`same_prompt`) written no later than the answer. Records are timed in whole seconds, so the next question can
    /// carry the answer's second: after a permission request only its notification is the other record, and after
    /// a notification only a request with the same message.
    fn covers(&self, rec: &crate::hooks::HookRecord) -> bool {
        let old = &self.rec;
        rec.ts <= self.at
            && ((&rec.event, &rec.message, rec.ts) == (&old.event, &old.message, old.ts)
                || (same_prompt(old, rec)
                    && (old.event == crate::hooks::PERMISSION_REQUEST || rec.message == old.message)))
    }
}

/// The state a record shows. A question the user answered reads as working: Claude sends no event for an answer, so
/// the record still says "needs you" until its next event. Only the records of that question are masked
/// (`Answered::covers`); the next one needs you again.
pub(super) fn shown_state(rec: &crate::hooks::HookRecord, answered: Option<&Answered>) -> Option<AgentState> {
    match hook_state(rec)? {
        AgentState::NeedsYou if answered.is_some_and(|a| a.covers(rec)) => Some(AgentState::Working),
        state => Some(state),
    }
}

/// Whether a key answers a question or permission prompt: Enter submits, and a digit or y / n picks an option. Esc is
/// no answer: it interrupts the turn, and Claude sends no event for that. Arrow keys and other letters are no answer
/// either (a typed answer ends with Enter), and Shift+Enter is a newline.
pub(super) fn answers_prompt(key: &KeyEvent) -> bool {
    match key.code {
        KeyCode::Enter => key.modifiers.is_empty(),
        KeyCode::Char(c) => {
            !key.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                && matches!(c.to_ascii_lowercase(), '1'..='9' | 'y' | 'n')
        }
        _ => false,
    }
}

/// How a notice names the agent: Claude's own name is short.
fn agent_who(agent: crate::hooks::Agent) -> &'static str {
    match agent {
        crate::hooks::Agent::Claude => "Claude",
        other => other.name(),
    }
}

/// How a notice or inbox row names an agent identified by its `agent_kind` id.
fn kind_who(kind: &'static str) -> &'static str {
    crate::hooks::Agent::from_id(kind).map_or("The agent", agent_who)
}

/// Inbox and notification text for a `Blocked` OSC 7501 report, in the style of the hook messages ("Claude asks for
/// permission", with the program's own sanitized line when present).
pub(super) fn report_blocked_message(kind: &'static str, report: &crate::term::pane::AgentReport) -> String {
    use crate::term::pane::ReportKind;
    let who = kind_who(kind);
    let base = match report.kind {
        Some(ReportKind::Permission) => format!("{who} asks for permission"),
        Some(ReportKind::Question) => format!("{who} asks a question"),
        Some(ReportKind::Auth) => format!("{who} needs authentication"),
        None => format!("{who} needs your attention"),
    };
    match report.msg.as_deref().filter(|m| !m.is_empty()) {
        Some(msg) => crate::util::truncate(&format!("{base}: {msg}"), 120),
        None => base,
    }
}

/// Notification text and tab marker for an OSC 7501 state report (`Blocked`, `Done`, `Error`). `Idle` (including an
/// idle report at start) and `Working` never notify.
pub(super) fn report_notice(kind: &'static str, report: &crate::term::pane::AgentReport) -> Option<(String, TabAlert)> {
    use crate::term::pane::ReportState;
    let who = kind_who(kind);
    let with_msg = |base: String| match report.msg.as_deref().filter(|m| !m.is_empty()) {
        Some(msg) => crate::util::truncate(&format!("{base}: {msg}"), 120),
        None => base,
    };
    match report.state {
        ReportState::Blocked => Some((report_blocked_message(kind, report), TabAlert::Notice)),
        ReportState::Error => Some((with_msg(format!("{who} stopped with an error")), TabAlert::Failed)),
        ReportState::Done => Some((with_msg(format!("{who} finished")), TabAlert::Done)),
        ReportState::Idle | ReportState::Working => None,
    }
}

impl App {
    /// The state and running subagents of every pane with a hook record (in pane order), to see
    /// whether they changed.
    fn hook_states(&self) -> Vec<(PaneId, Option<AgentState>, usize)> {
        let mut states: Vec<_> = self
            .agent_hooks
            .iter()
            .map(|(p, rec)| (*p, shown_state(rec, self.agent_answered.get(p)), rec.subagents))
            .collect();
        states.sort_by_key(|(p, ..)| *p);
        states
    }

    /// Processes the hook records: notifies when a changed state is not seen by the user.
    pub fn apply_hook_records(&mut self, records: HashMap<PaneId, crate::hooks::HookRecord>) {
        let visible = self.visible_panes();
        let mut changed = Vec::new();
        let mut live = HashMap::new();
        for (pane, rec) in records {
            // Orphans (pane closed or never ours), finished sessions, and records from
            // before the pane's shell prompt came back (the agent has exited since).
            let stale = !self.panes.contains_key(&pane)
                || rec.event == crate::hooks::SESSION_END
                || self.agent_cleared.get(&pane).is_some_and(|&t| rec.ts <= t);
            if stale {
                crate::hooks::remove_record(&self.paths.data, std::process::id(), pane);
                continue;
            }
            // The conversation the agent reported: kept after its record goes (prompt, session end), so a later
            // save of the pane can resume it. A session id that is not safe is ignored.
            if let Some(id) = rec.session.as_deref().and_then(crate::hooks::resume::valid_id) {
                let resume = crate::hooks::resume::Resume { agent: rec.agent(), id };
                self.agent_resume.insert(pane, resume);
            }
            // A new event notifies, and so does the state changing without one: the last
            // background subagent ending after `stop` turns Working into Idle with the same
            // event. A count change that keeps the state (2 subagents to 1) does not.
            let new_event = self.agent_hooks.get(&pane).is_none_or(|old| {
                (&old.event, &old.message, old.ts, old.agent()) != (&rec.event, &rec.message, rec.ts, rec.agent())
                    || hook_state(old) != hook_state(&rec)
            });
            // The other record of a prompt is not announced again. After an answer only the answered prompt's records
            // are quiet: what comes next is a new question, even if it looks like the other record of the old one.
            let announced = match self.agent_answered.get(&pane) {
                Some(answered) => answered.covers(&rec),
                None => self.agent_hooks.get(&pane).is_some_and(|old| same_prompt(old, &rec)),
            };
            if new_event && !announced {
                changed.push((pane, rec.clone()));
            }
            live.insert(pane, rec);
        }
        // A session that stays Working keeps the time it started working; a new stretch starts
        // at the record that turned it Working.
        let since: HashMap<PaneId, i64> = live
            .iter()
            .filter(|(_, rec)| hook_state(rec) == Some(AgentState::Working))
            .map(|(pane, rec)| {
                let was_working = self.agent_hooks.get(pane).and_then(hook_state) == Some(AgentState::Working);
                let kept = self.agent_working_since.get(pane).copied().filter(|_| was_working);
                (*pane, kept.unwrap_or(rec.ts))
            })
            .collect();
        self.agent_working_since = since;
        let before = self.hook_states();
        self.agent_hooks = live;
        // An answer stands only while the pane's record is still the question it answered: a newer record ends it.
        let hooks = &self.agent_hooks;
        self.agent_answered.retain(|pane, answered| hooks.get(pane).is_some_and(|rec| answered.covers(rec)));
        // The states show on Home, in the pane titles and as the tab strip's dots (the top bar is on
        // every screen), and those only redraw by the clock (once a minute on battery): a changed state
        // asks for its own frame. A changed subagent count ("+2") only shows in a visible pane's title.
        let after = self.hook_states();
        let state_of = |v: &[(PaneId, Option<AgentState>, usize)]| -> Vec<(PaneId, Option<AgentState>)> {
            v.iter().map(|(p, s, _)| (*p, *s)).collect()
        };
        let shown = |v: &[(PaneId, Option<AgentState>, usize)]| -> Vec<(PaneId, usize)> {
            v.iter().filter(|(p, ..)| visible.contains(p)).map(|(p, _, n)| (*p, *n)).collect()
        };
        if state_of(&after) != state_of(&before) || shown(&after) != shown(&before) {
            self.dirty = true;
        }
        for (pane, rec) in changed {
            let who = agent_who(rec.agent());
            // The tab marker says which of the three it is: only an agent that waits for the user gets ◆.
            let notice = match hook_state(&rec) {
                Some(AgentState::NeedsYou) => Some((
                    rec.message.clone().unwrap_or_else(|| format!("{who} needs your attention")),
                    TabAlert::Notice,
                )),
                Some(AgentState::Error) => Some((
                    rec.message.clone().unwrap_or_else(|| format!("{who} stopped with an error")),
                    TabAlert::Failed,
                )),
                Some(AgentState::Idle) if rec.event == crate::hooks::STOP => {
                    Some((format!("{who} finished"), TabAlert::Done))
                }
                _ => None,
            };
            let Some((notice, notice_mark)) = notice else { continue };
            let pane_visible = visible.contains(&pane);
            if pane_visible && self.window_focused != Some(false) {
                continue;
            }
            let signal = PaneSignal {
                id: pane,
                visible: pane_visible,
                bell: false,
                notice: Some(notice),
                notice_mark,
                started: None,
                finished: None,
                cwd: None,
                exit: None,
                failed: false,
            };
            self.notify(&signal);
        }
    }

    /// The pane's shell prompt came back, so whatever agent ran there has exited:
    /// its hook record goes, and records written until now are ignored if they show up
    /// later (a hook finishing its write just as the agent exits).
    ///
    /// Only the shell emits the prompt marks (OSC 7 / 9;9 / 133); Claude Code sets
    /// the title and OSC 9;4 progress but none of these, so a running agent is not
    /// cleared by it. Should one ever emit them, its next hook event (every prompt,
    /// notification and stop) writes a newer record and the state comes back.
    pub(super) fn clear_agent(&mut self, pane: PaneId) {
        self.agent_cleared.insert(pane, crate::util::unix_now());
        self.agent_working_since.remove(&pane);
        self.agent_answered.remove(&pane);
        self.agent_reports.remove(&pane);
        self.claude_readings.remove(&pane);
        if self.agent_hooks.remove(&pane).is_some() {
            crate::hooks::remove_record(&self.paths.data, std::process::id(), pane);
        }
    }

    /// Forgets a closed pane's agent state and deletes its hook files. They are deleted even when no record was read
    /// yet: a hook may have written its record, or what its agent was told about the others (`.told`), just before.
    pub(crate) fn forget_agent(&mut self, pane: PaneId) {
        self.agent_resume.remove(&pane);
        self.agent_cleared.remove(&pane);
        self.agent_working_since.remove(&pane);
        self.agent_answered.remove(&pane);
        self.agent_reports.remove(&pane);
        self.claude_readings.remove(&pane);
        self.agent_hooks.remove(&pane);
        crate::hooks::remove_record(&self.paths.data, std::process::id(), pane);
    }

    /// Processes a changed OSC 7501 state report on `pane` (from `on_pty_output`). When the pane has no hook record
    /// (hook records keep precedence and avoid duplicates), a `Blocked`, `Done` or `Error` report the user does not see
    /// notifies through the same path and rules as a hook record. An `Idle` report (at start or later) never notifies.
    pub(super) fn on_agent_report(&mut self, pane: PaneId, visible: bool) {
        use crate::term::pane::ReportState;
        let next = self.pane_report(pane);
        let prev = match &next {
            Some(r) => self.agent_reports.insert(pane, r.clone()),
            None => self.agent_reports.remove(&pane),
        };
        let Some(report) = next else { return };
        if prev
            .as_ref()
            .is_some_and(|old| old.state == report.state && old.kind == report.kind && old.msg == report.msg)
        {
            return;
        }
        let has_hook = |app: &App| {
            app.agent_hooks.get(&pane).and_then(|r| shown_state(r, app.agent_answered.get(&pane))).is_some()
        };
        if has_hook(self) {
            return;
        }
        // If hooks are active (global or per-session), check disk once before raising a report notification so a hook
        // record written moments ago wins without producing a duplicate notification.
        if self.services.is_some()
            && self.hooks_live()
            && matches!(report.state, ReportState::Blocked | ReportState::Done | ReportState::Error)
        {
            self.last_hook_scan = Instant::now();
            let records = crate::hooks::read_records(&self.paths.data, std::process::id());
            self.apply_hook_records(records);
            if has_hook(self) {
                return;
            }
        }
        let Some(p) = self.panes.get(&pane) else { return };
        let command = p.command.as_deref().filter(|_| p.launch_running());
        let label = if p.at_prompt() { String::new() } else { p.program_label() };
        let guessed = crate::ai::agent_kind(command, &label);
        let Some(kind) = report.app.map(crate::hooks::Agent::id).or(guessed) else { return };
        let Some((notice, notice_mark)) = report_notice(kind, &report) else { return };
        if visible && self.window_focused != Some(false) {
            return;
        }
        let signal = PaneSignal {
            id: pane,
            visible,
            bell: false,
            notice: Some(notice),
            notice_mark,
            started: None,
            finished: None,
            cwd: None,
            exit: None,
            failed: false,
        };
        self.notify(&signal);
    }

    /// Called once after an agent's hooks were written: Codex runs user-level hooks only after the user trusted
    /// them in its `/hooks` view, so NOBLE says so. Other agents need nothing.
    pub fn announce_hook_install(&mut self, agent: crate::hooks::Agent) {
        if agent == crate::hooks::Agent::Codex {
            self.toast(ToastLevel::Info, crate::hooks::codex::TRUST_NOTICE);
        }
    }

    /// The AI agent running in a pane and its state: from the agent's hook record, else from the state the agent
    /// reports itself (OSC 7501), else guessed from the launcher command (while it still runs) or the window title
    /// (while something runs: never at the shell's prompt, and not from a folder's name in the title).
    pub fn agent_state(&self, pane: PaneId) -> Option<(&'static str, AgentState)> {
        // A record whose event this build does not map falls through to the guess below.
        if let Some(rec) = self.agent_hooks.get(&pane)
            && let Some(state) = shown_state(rec, self.agent_answered.get(&pane))
        {
            return Some((rec.agent().id(), state));
        }
        let p = self.panes.get(&pane)?;
        if p.is_exited() {
            return None;
        }
        // Once the launcher command has exited, the pane runs whatever was typed at the prompt.
        let command = p.command.as_deref().filter(|_| p.launch_running());
        // A shell at its prompt runs no program, whatever its title says (a prompt that titles with the folder).
        let label = if p.at_prompt() { String::new() } else { p.program_label() };
        let guessed = crate::ai::agent_kind(command, &label);
        // The agent's own state report (OSC 7501, or what was read for a typed `claude`), when it names the agent or the pane's agent is known otherwise.
        if let Some(report) = self.pane_report(pane)
            && let Some(kind) = report.app.map(crate::hooks::Agent::id).or(guessed)
        {
            return Some((kind, report_state(report.state)));
        }
        let kind = guessed?;
        // Only a notice (bell, notification) from this pane means its agent asks for the user; a finished or failed
        // command does not, nor does another pane of the split.
        let alert = self.tabs.iter().any(|t| t.noticed(pane) && t.root.contains(pane));
        // Without hooks the progress report (OSC 9;4) is the only sign that the agent works.
        let state = if alert {
            AgentState::NeedsYou
        } else if self.pane_busy(pane) {
            AgentState::Working
        } else {
            AgentState::Running
        };
        Some((kind, state))
    }

    /// The user answered a question or permission prompt in a pane (`answers_prompt`, from `term_key`). Only a Claude
    /// pane that shows "needs you" changes: its record is masked as working from now on (`shown_state`), with the
    /// answer's time as the start of the stretch. Other agents keep their own states.
    pub(super) fn answer_prompt(&mut self, pane: PaneId) {
        let Some(rec) = self.agent_hooks.get(&pane) else { return self.claude_reading_answered(pane) };
        if rec.agent() != crate::hooks::Agent::Claude
            || shown_state(rec, self.agent_answered.get(&pane)) != Some(AgentState::NeedsYou)
        {
            return;
        }
        let answered = Answered { rec: rec.clone(), at: crate::util::unix_now() };
        self.agent_answered.insert(pane, answered);
        self.dirty = true;
    }

    /// The pane's program reports work in progress (OSC 9;4 states 1 and 3, `Progress::busy`).
    pub fn pane_busy(&self, pane: PaneId) -> bool {
        self.pane_progress(pane).is_some_and(|g| g.busy())
    }

    /// The pane's progress report, if it has one (`Pane::progress`).
    pub fn pane_progress(&self, pane: PaneId) -> Option<crate::term::pane::Progress> {
        self.panes.get(&pane)?.progress()
    }

    /// A tab with a busy progress report in any of its panes: a busy marker on the tab strip.
    pub fn tab_busy(&self, tab: usize) -> bool {
        self.tabs.get(tab).is_some_and(|t| t.panes().into_iter().any(|p| self.pane_busy(p)))
    }

    /// The agent part of a pane's title: its state, how long it has been working and its subagents.
    pub fn agent_badge(&self, pane: PaneId) -> Option<AgentBadge> {
        let (kind, state) = self.agent_state(pane)?;
        let rec = self.agent_hooks.get(&pane);
        // An answered question's stretch of work starts at the answer (`answer_prompt`), not at the question's record.
        let working_since = (state == AgentState::Working)
            .then(|| {
                self.agent_working_since
                    .get(&pane)
                    .copied()
                    .or(self.agent_answered.get(&pane).map(|a| a.at))
                    .or(rec.map(|r| r.ts))
            })
            .flatten();
        let quota = self.agent_quota_warning(kind);
        Some(AgentBadge { kind, state, working_since, subagents: rec.map_or(0, |r| r.subagents), quota })
    }

    /// The most urgent agent state among a tab's panes (the dot in the tab strip).
    pub fn tab_agent_state(&self, tab: usize) -> Option<AgentState> {
        let tab = self.tabs.get(tab)?;
        tab.panes().into_iter().filter_map(|p| self.agent_state(p).map(|(_, s)| s)).max_by_key(AgentState::urgency)
    }

    /// Agents that wait for the user (`AgentState::NeedsYou`) in any tab, visible or not: the outer terminal's
    /// progress pause and the count in its title (`App::outer_sequences`).
    pub fn agents_waiting(&self) -> usize {
        self.tabs
            .iter()
            .flat_map(|t| t.panes())
            .filter(|&p| matches!(self.agent_state(p), Some((_, AgentState::NeedsYou))))
            .count()
    }

    /// Panes drawn in the visible terminal tab (only the focused one while zoomed).
    pub fn visible_panes(&self) -> Vec<PaneId> {
        match self.view {
            View::Term(i) => self.tabs.get(i).map(|t| if t.zoomed { vec![t.focus] } else { t.panes() }),
            _ => None,
        }
        .unwrap_or_default()
    }

    /// Working agents spin (`hud::agent_spinner`) only while one in a visible pane is live
    /// (`agent_live`) and not on battery; otherwise they show a static "…" and ask for no extra frames.
    /// A busy progress report with no percentage (`progress_spins`) spins the same way.
    pub fn agent_spinning(&self) -> bool {
        !self.on_battery() && self.visible_panes().into_iter().any(|p| self.agent_live(p) || self.progress_spins(p))
    }

    /// The pane's progress report is busy with no percentage to show (`Progress::spins`).
    pub fn progress_spins(&self, pane: PaneId) -> bool {
        self.pane_progress(pane).is_some_and(|g| g.spins())
    }

    /// The pane's agent is working and shows it: its pane printed something within `AGENT_LIVE`
    /// (an agent's own screen animates while it works). A session stays Working after an interrupt
    /// (Esc sends no hook event) or with a leftover subagent marker; such a stale state must not
    /// keep the screen redrawing.
    pub fn agent_live(&self, pane: PaneId) -> bool {
        matches!(self.agent_state(pane), Some((_, AgentState::Working)))
            && self.panes.get(&pane).and_then(|p| p.last_output).is_some_and(|t| t.elapsed() < AGENT_LIVE)
    }

    /// AI sessions across all tabs (in tab order).
    pub fn all_agent_sessions(&self) -> Vec<AgentSession> {
        let mut out = Vec::new();
        for (ti, tab) in self.tabs.iter().enumerate() {
            for pane in tab.panes() {
                let Some((kind, state)) = self.agent_state(pane) else { continue };
                let cwd = self.panes.get(&pane).map(|p| p.cwd()).unwrap_or_default();
                let place = crate::projects::project_containing(&self.projects, &cwd)
                    .map(|p| p.name.clone())
                    .or_else(|| cwd.file_name().map(|n| n.to_string_lossy().into_owned()))
                    .unwrap_or_default();
                out.push(AgentSession { tab: ti, pane, kind, place, state });
            }
        }
        out
    }

    /// Open AI sessions in the project: (agent, state). If the same agent is in
    /// several panes, the state needing most attention is shown.
    pub fn agent_sessions(&self, project: &std::path::Path) -> Vec<(&'static str, AgentState)> {
        self.agent_sessions_by_project(&self.all_agent_sessions()).remove(project).unwrap_or_default()
    }

    /// `agent_sessions` for every project at once, from an already collected session list: Home builds this
    /// once per frame instead of scanning the panes for every project row.
    pub fn agent_sessions_by_project(&self, sessions: &[AgentSession]) -> AgentsByProject {
        let mut out: AgentsByProject = std::collections::HashMap::new();
        for s in sessions {
            let Some(p) = self.panes.get(&s.pane) else { continue };
            let Some(project) = crate::projects::project_containing(&self.projects, &p.cwd()) else { continue };
            let list = out.entry(project.path.clone()).or_default();
            match list.iter_mut().find(|(k, _)| *k == s.kind) {
                Some(entry) if s.state.urgency() > entry.1.urgency() => entry.1 = s.state,
                Some(_) => {}
                None => list.push((s.kind, s.state)),
            }
        }
        out
    }
}

/// Whether the one-time hooks offer should show for a launch: the launched agent is installed here with its hooks
/// off (`missing`), and the offer was never made.
pub(super) fn should_offer_hooks(missing: bool, offered: bool) -> bool {
    missing && !offered
}

impl App {
    /// Open agents across all tabs whose state NOBLE really cannot see and that have status hooks in NOBLE:
    /// no active hook record, no OSC 7501 state report, no Claude session hooks, and global hooks off for that agent.
    pub fn unhooked_agents(&self) -> usize {
        self.tabs.iter().flat_map(|t| t.panes()).filter(|&pane| self.pane_without_status_hooks(pane).is_some()).count()
    }

    /// If `pane` runs a hook-capable agent whose state NOBLE does not know (no hook record, no OSC 7501 report, no
    /// session hooks, and global hooks off for that agent), returns that `Agent`.
    pub(super) fn pane_without_status_hooks(&self, pane: PaneId) -> Option<crate::hooks::Agent> {
        let p = self.panes.get(&pane)?;
        if p.session_hooks || self.pane_report(pane).is_some() {
            return None;
        }
        if self.agent_hooks.get(&pane).and_then(|r| shown_state(r, self.agent_answered.get(&pane))).is_some() {
            return None;
        }
        let (kind, _) = self.agent_state(pane)?;
        let agent = crate::hooks::Agent::from_id(kind)?;
        (!self.hooks_on(agent)).then_some(agent)
    }

    /// After a quick launch: the first time an agent is started whose status hooks are off, offers to enable the
    /// hooks of every installed agent that lacks them (a clickable notice, see `Hit::HooksOffer`). Recorded in
    /// `state.json`, so it is offered only once.
    pub(super) fn note_agent_offer(&mut self, launch_command: &str) {
        let Some(agent) = crate::ai::agent_kind(Some(launch_command), "").and_then(crate::hooks::Agent::from_id) else {
            return;
        };
        self.note_agent_offer_for(agent);
    }

    /// Same one-time offer when a hook-capable agent is recognized in a pane where it was typed by hand and NOBLE
    /// does not already know its state (via hooks or OSC 7501).
    pub(super) fn note_typed_agent_offer(&mut self, pane: PaneId) {
        if self.ui_state.data.hooks_offered || self.services.is_none() {
            return;
        }
        if let Some(agent) = self.pane_without_status_hooks(pane) {
            self.note_agent_offer_for(agent);
        }
    }

    fn note_agent_offer_for(&mut self, agent: crate::hooks::Agent) {
        let missing = self.missing_hooks().contains(&agent);
        if !should_offer_hooks(missing, self.ui_state.data.hooks_offered) {
            return;
        }
        self.edit_ui_state(|d| d.hooks_offered = true);
        self.hooks_offer = true;
        self.dirty = true;
    }

    /// The offer is showing (and still makes sense: an installed agent other than Claude lacks its hooks).
    pub fn hooks_offer_notice(&self) -> bool {
        self.hooks_offer && self.agents_found.iter().any(|a| *a != crate::hooks::Agent::Claude && !self.hooks_on(*a))
    }

    /// Click on the offer: installs the hooks of every installed agent that lacks them (the Settings popup's path).
    pub(super) fn accept_hooks_offer(&mut self) {
        self.hooks_offer = false;
        let missing = self.missing_hooks();
        self.install_agent_hooks(&missing, true);
    }

    /// Click on the notice's x, or the palette's "Dismiss Agent Status Offer": hides the offer for this run.
    pub(super) fn dismiss_hooks_offer(&mut self) {
        self.hooks_offer = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::HookRecord;

    fn rec(event: &str, ts: i64, subagents: usize) -> HookRecord {
        HookRecord { event: event.into(), message: None, ts, agent: None, session: None, subagents }
    }

    /// A headless app with one shell pane and its own data folder (the records are deleted from there;
    /// the folder goes when the app is dropped).
    fn app_with_pane() -> (App, PaneId) {
        let mut app = App::headless(Config::default(), (100, 30));
        let _ = std::fs::create_dir_all(&app.paths.data);
        app.open_project_shell(std::env::temp_dir());
        let pane = app.tabs.last().expect("tab").focus;
        (app, pane)
    }

    fn apply(app: &mut App, pane: PaneId, r: HookRecord) {
        app.apply_hook_records(HashMap::from([(pane, r)]));
    }

    fn state(app: &App, pane: PaneId) -> Option<AgentState> {
        app.agent_hooks.get(&pane).and_then(hook_state)
    }

    #[test]
    fn hooks_offer_only_for_a_missing_agent_and_once() {
        assert!(should_offer_hooks(true, false));
        assert!(!should_offer_hooks(false, false), "the launched agent has its hooks on or is not installed here");
        assert!(!should_offer_hooks(true, true), "offered before");
    }

    /// The launcher's command names the agent the offer is about: `cursor-agent` is Cursor's, and the IDE's `cursor`
    /// is not (the offer and the pane's agent name read the same mapping).
    #[test]
    fn a_launched_agent_is_named_by_its_command() {
        use crate::hooks::Agent;
        let named = |cmd: &str| crate::ai::agent_kind(Some(cmd), "").and_then(Agent::from_id);
        assert_eq!(named("cursor-agent"), Some(Agent::Cursor));
        assert_eq!(named("cursor"), None);
        assert_eq!(named("agy"), Some(Agent::Antigravity));
        assert_eq!(named("cursor-agent --model x"), Some(Agent::Cursor), "the arguments do not hide the agent");
    }

    #[test]
    fn headless_launch_never_offers() {
        let mut app = App::headless(Config::default(), (100, 30));
        app.note_agent_offer("claude");
        assert!(!app.hooks_offer && !app.ui_state.data.hooks_offered);
    }

    #[test]
    fn hook_state_maps_events_and_subagents() {
        assert_eq!(hook_state(&rec("prompt", 1, 0)), Some(AgentState::Working));
        assert_eq!(hook_state(&rec("notification", 1, 0)), Some(AgentState::NeedsYou));
        assert_eq!(hook_state(&rec("stop", 1, 0)), Some(AgentState::Idle));
        assert_eq!(hook_state(&rec("session-start", 1, 0)), Some(AgentState::Idle));
        // A tool the agent ran (Cursor's tool events) is work, and a turn that ended after it is idle again.
        assert_eq!(hook_state(&rec("tool-use", 1, 0)), Some(AgentState::Working));
        assert_eq!(hook_state(&rec("tool-use", 1, 2)), Some(AgentState::Working));
        // Subagents still running keep the session working after the main answer; a question still needs you.
        assert_eq!(hook_state(&rec("stop", 1, 2)), Some(AgentState::Working));
        assert_eq!(hook_state(&rec("notification", 1, 2)), Some(AgentState::NeedsYou));
        assert_eq!(hook_state(&rec("something-else", 1, 0)), None);
    }

    /// A permission request needs you at once (also with subagents running); a failed turn is an error
    /// and does not wait for subagents.
    #[test]
    fn permission_requests_and_failed_turns() {
        use crate::hooks::{PERMISSION_REQUEST, STOP_FAILURE};
        assert_eq!(hook_state(&rec(PERMISSION_REQUEST, 1, 2)), Some(AgentState::NeedsYou));
        assert_eq!(hook_state(&rec(STOP_FAILURE, 1, 0)), Some(AgentState::Error));
        assert_eq!(hook_state(&rec(STOP_FAILURE, 1, 2)), Some(AgentState::Error));
        // One prompt, two records (in either order): the second is not a new question.
        let (req, note) = (rec(PERMISSION_REQUEST, 1, 0), rec("notification", 2, 0));
        assert!(same_prompt(&req, &note) && same_prompt(&note, &req));
        assert!(!same_prompt(&rec("stop", 1, 0), &note), "a stop in between is another turn");
        assert!(!same_prompt(&req, &rec(STOP_FAILURE, 2, 0)));
    }

    /// The records of an agent other than Claude show under that agent's name; a record without one is Claude's.
    #[test]
    fn records_show_under_their_own_agent() {
        use crate::hooks::Agent;
        let (mut app, pane) = app_with_pane();
        let mut codex = rec("prompt", 100, 0);
        codex.agent = Some(Agent::Codex);
        apply(&mut app, pane, codex);
        assert_eq!(app.agent_state(pane), Some(("codex", AgentState::Working)));
        apply(&mut app, pane, rec("stop", 110, 0));
        assert_eq!(app.agent_state(pane), Some(("claude", AgentState::Idle)));
    }

    /// A record whose event is not mapped does not hide the pane's agent: the launcher's guess shows instead.
    #[test]
    fn an_unmapped_record_falls_back_to_the_guess() {
        let (mut app, pane) = app_with_pane();
        apply(&mut app, pane, rec("something-else", 100, 0));
        assert_eq!(app.agent_state(pane), None, "no launcher or title names an agent here");
    }

    #[test]
    fn records_drive_working_needs_you_and_your_turn() {
        let (mut app, pane) = app_with_pane();
        apply(&mut app, pane, rec("prompt", 100, 0));
        assert_eq!(state(&app, pane), Some(AgentState::Working));
        assert_eq!(app.agent_working_since.get(&pane), Some(&100));
        // Still working with a newer record: the start of the stretch is kept.
        apply(&mut app, pane, rec("prompt", 110, 1));
        assert_eq!(app.agent_working_since.get(&pane), Some(&100));
        apply(&mut app, pane, rec("notification", 120, 0));
        assert_eq!(state(&app, pane), Some(AgentState::NeedsYou));
        assert!(!app.agent_working_since.contains_key(&pane));
        apply(&mut app, pane, rec("stop", 130, 0));
        assert_eq!(state(&app, pane), Some(AgentState::Idle));
        // The agent badge reports the hook session.
        assert_eq!(app.agent_state(pane), Some(("claude", AgentState::Idle)));
        // A new stretch of work starts at its own record.
        apply(&mut app, pane, rec("prompt", 140, 0));
        assert_eq!(app.agent_working_since.get(&pane), Some(&140));
    }

    #[test]
    fn running_subagents_keep_the_session_working_after_stop() {
        let (mut app, pane) = app_with_pane();
        apply(&mut app, pane, rec("prompt", 100, 0));
        apply(&mut app, pane, rec("stop", 110, 2));
        assert_eq!(state(&app, pane), Some(AgentState::Working));
        assert_eq!(app.agent_working_since.get(&pane), Some(&100));
        assert_eq!(app.agent_badge(pane).map(|b| b.subagents), Some(2));
        // The last subagent ends: the same stop record now reads as the user's turn.
        apply(&mut app, pane, rec("stop", 110, 0));
        assert_eq!(state(&app, pane), Some(AgentState::Idle));
    }

    #[test]
    fn older_orphan_and_ended_records_are_ignored() {
        let (mut app, pane) = app_with_pane();
        apply(&mut app, pane, rec("prompt", 100, 0));
        assert!(app.agent_hooks.contains_key(&pane));
        // The prompt came back: the agent is gone and records written before that are ignored.
        app.clear_agent(pane);
        assert!(!app.agent_hooks.contains_key(&pane));
        apply(&mut app, pane, rec("prompt", 100, 0));
        assert!(!app.agent_hooks.contains_key(&pane));
        // A record newer than the clearing is a new session.
        apply(&mut app, pane, rec("prompt", crate::util::unix_now() + 5, 0));
        assert_eq!(state(&app, pane), Some(AgentState::Working));
        // The session ends: the record goes.
        apply(&mut app, pane, rec(crate::hooks::SESSION_END, crate::util::unix_now() + 6, 0));
        assert!(!app.agent_hooks.contains_key(&pane));
        // A record of a pane that does not exist is dropped.
        apply(&mut app, 9999, rec("prompt", 100, 0));
        assert!(!app.agent_hooks.contains_key(&9999));
    }

    /// Output of a pane, as the reader thread would feed it (the main loop then takes the change).
    fn feed_pane(app: &App, pane: PaneId, bytes: &[u8]) {
        app.panes[&pane].parser().process(bytes);
    }

    /// An agent without hooks (guessed from its command) counts as working while its progress report is busy; a clear
    /// (state 0) brings it back to running. A plain shell's busy report marks its tab but names no agent, and the
    /// shell's prompt ends whatever report the program left.
    #[test]
    fn a_busy_progress_report_marks_an_agent_without_hooks() {
        let (mut app, pane) = app_with_pane();
        let tab = app.tabs.iter().position(|t| t.root.contains(pane)).expect("tab");
        app.panes.get_mut(&pane).unwrap().command = Some("codex".into());
        assert_eq!(app.agent_state(pane), Some(("codex", AgentState::Running)));
        assert!(!app.tab_busy(tab));
        feed_pane(&app, pane, b"\x1b]9;4;3;0\x07");
        assert_eq!(app.agent_state(pane), Some(("codex", AgentState::Working)));
        assert!(app.tab_busy(tab));
        assert!(app.progress_spins(pane), "busy with no percentage: a spinner");
        // A percentage is shown in the title instead of a spinner, and the agent still works.
        feed_pane(&app, pane, b"\x1b]9;4;1;40\x07");
        assert_eq!(app.agent_state(pane), Some(("codex", AgentState::Working)));
        assert!(!app.progress_spins(pane));
        feed_pane(&app, pane, b"\x1b]9;4;0\x07");
        assert_eq!(app.agent_state(pane), Some(("codex", AgentState::Running)));
        assert!(!app.tab_busy(tab));
        // A paused or failed report is no sign of work.
        feed_pane(&app, pane, b"\x1b]9;4;4;10\x07");
        assert_eq!(app.agent_state(pane), Some(("codex", AgentState::Running)));
        feed_pane(&app, pane, b"\x1b]9;4;2;10\x07");
        assert_eq!(app.agent_state(pane), Some(("codex", AgentState::Running)));
        // The shell's prompt ends the report (the agent's exit itself is handled on the main loop).
        feed_pane(&app, pane, b"\x1b]9;4;3;0\x07\x1b]133;A\x07");
        assert!(app.panes[&pane].progress().is_none());
        assert!(!app.tab_busy(tab));

        // A plain shell: no agent state, but its tab is busy while the report is.
        app.open_project_shell(std::env::temp_dir());
        let shell_tab = app.tabs.len() - 1;
        let shell = app.tabs[shell_tab].focus;
        feed_pane(&app, shell, b"\x1b]9;4;1;5\x07");
        assert_eq!(app.agent_state(shell), None);
        assert!(app.tab_busy(shell_tab));
        feed_pane(&app, shell, b"\x1b]9;4;0\x07");
        assert!(!app.tab_busy(shell_tab));
    }

    /// An agent's own state report (OSC 7501: OpenCode 2, Codex) gives the pane its agent and state without hooks. A
    /// hook record still wins, an app NOBLE does not know needs the launcher to name the agent, and the shell's prompt
    /// (the agent exited) ends the report.
    #[test]
    fn an_agent_state_report_drives_a_pane_without_hooks() {
        let (mut app, pane) = app_with_pane();
        let tab = app.tabs.iter().position(|t| t.root.contains(pane)).expect("tab");
        feed_pane(&app, pane, b"\x1b]7501;state=idle:app=opencode\x1b\\");
        assert_eq!(app.agent_state(pane), Some(("opencode", AgentState::Idle)));
        feed_pane(&app, pane, b"\x1b]7501;state=working:id=ses_1:app=opencode\x1b\\");
        assert_eq!(app.agent_state(pane), Some(("opencode", AgentState::Working)));
        assert_eq!(app.tab_agent_state(tab), Some(AgentState::Working));
        feed_pane(&app, pane, b"\x1b]7501;state=blocked:app=opencode:kind=permission\x1b\\");
        assert_eq!(app.agent_state(pane), Some(("opencode", AgentState::NeedsYou)));
        assert_eq!(app.agents_waiting(), 1);
        feed_pane(&app, pane, b"\x1b]7501;state=error:app=opencode\x1b\\");
        assert_eq!(app.agent_state(pane), Some(("opencode", AgentState::Error)));
        feed_pane(&app, pane, b"\x1b]7501;state=done:app=codex\x07");
        assert_eq!(app.agent_state(pane), Some(("codex", AgentState::Idle)), "a finished turn is the user's turn");
        // A hook record wins over the report.
        let mut claude = rec("prompt", 100, 0);
        claude.agent = Some(crate::hooks::Agent::Claude);
        apply(&mut app, pane, claude);
        assert_eq!(app.agent_state(pane), Some(("claude", AgentState::Working)));
        app.clear_agent(pane);
        // An app NOBLE does not know: only a launcher that names the agent gives the report a name.
        feed_pane(&app, pane, b"\x1b]7501;state=working:app=zed\x07");
        assert_eq!(app.agent_state(pane), None);
        app.panes.get_mut(&pane).unwrap().command = Some("opencode".into());
        assert_eq!(app.agent_state(pane), Some(("opencode", AgentState::Working)));
        // The shell's prompt came back: the agent exited, and only the launcher's guess is left.
        feed_pane(&app, pane, b"\x1b]133;A\x07");
        assert_eq!(app.agent_state(pane), Some(("opencode", AgentState::Running)));
        feed_pane(&app, pane, b"\x1b]7501;state=working:app=opencode\x07\x1b]7501;state=clear\x07");
        assert_eq!(app.agent_state(pane), Some(("opencode", AgentState::Running)), "cleared by the agent");
    }

    /// The dev build's outer title says `NOBLE dev`, like its top bar.
    #[test]
    fn outer_title_names_the_dev_build() {
        let (mut app, _) = app_with_pane();
        app.dev = true;
        assert_eq!(app.outer_sequences(true).as_deref(), Some("\x1b]0;NOBLE dev\x07"));
    }

    /// The outer terminal's progress pause and title follow the agents that need you; only a change is written.
    #[test]
    fn outer_status_follows_the_agents_that_need_you() {
        let (mut app, pane) = app_with_pane();
        app.open_project_shell(std::env::temp_dir());
        let other = app.tabs.last().expect("tab").focus;
        // Both records in one snapshot: a snapshot replaces the records it does not list.
        let both = |app: &mut App, a: &str, b: &str| {
            app.apply_hook_records(HashMap::from([(pane, rec(a, 100, 0)), (other, rec(b, 100, 0))]));
        };
        // The first write sets the title; nothing waits, so no pause.
        assert_eq!(app.outer_sequences(true).as_deref(), Some("\x1b]0;NOBLE\x07"));
        assert_eq!(app.outer_sequences(true), None, "nothing changed");
        both(&mut app, "notification", "stop");
        assert_eq!(app.agents_waiting(), 1);
        assert_eq!(app.outer_sequences(true).as_deref(), Some("\x1b]9;4;4;0\x1b\\\x1b]0;NOBLE · ◆ 1\x07"));
        assert_eq!(app.outer_sequences(true), None);
        // A second agent waits: the count moves, the pause is not repeated.
        both(&mut app, "notification", crate::hooks::PERMISSION_REQUEST);
        assert_eq!(app.agents_waiting(), 2);
        assert_eq!(app.outer_sequences(true).as_deref(), Some("\x1b]0;NOBLE · ◆ 2\x07"));
        // Both finish: the pause is cleared with the last one.
        both(&mut app, "stop", "stop");
        assert_eq!(app.agents_waiting(), 0);
        assert_eq!(app.outer_sequences(true).as_deref(), Some("\x1b]9;4;0;0\x1b\\\x1b]0;NOBLE\x07"));
        // A terminal without the progress report (Windows console host) gets the title only.
        both(&mut app, "notification", "stop");
        assert_eq!(app.outer_sequences(false).as_deref(), Some("\x1b]0;NOBLE · ◆ 1\x07"));
    }

    /// Keys that answer a prompt: Enter, a digit, y or n, without Ctrl or Alt. Shift+Enter is a newline in Claude's
    /// prompt, Esc interrupts the turn (no answer), and arrows and other letters are no answer.
    #[test]
    fn answer_keys_are_enter_digits_and_yes_no() {
        let key = |code, mods| KeyEvent::new(code, mods);
        assert!(answers_prompt(&key(KeyCode::Enter, KeyModifiers::NONE)));
        assert!(!answers_prompt(&key(KeyCode::Esc, KeyModifiers::NONE)));
        assert!(answers_prompt(&key(KeyCode::Char('2'), KeyModifiers::NONE)));
        assert!(answers_prompt(&key(KeyCode::Char('Y'), KeyModifiers::SHIFT)));
        assert!(!answers_prompt(&key(KeyCode::Enter, KeyModifiers::SHIFT)));
        assert!(!answers_prompt(&key(KeyCode::Char('0'), KeyModifiers::NONE)));
        assert!(!answers_prompt(&key(KeyCode::Char('1'), KeyModifiers::CONTROL)));
        assert!(!answers_prompt(&key(KeyCode::Char('a'), KeyModifiers::NONE)));
        assert!(!answers_prompt(&key(KeyCode::Up, KeyModifiers::NONE)));
    }

    /// An answer reads as working at once and keeps doing so while the records still show that question: its
    /// notification may arrive after the answer, and every second's re-read brings the same record back. The next
    /// question is written after the answer and needs you again. The working stretch starts at the answer.
    #[test]
    fn an_answered_claude_prompt_reads_as_working_until_the_next_record() {
        use crate::hooks::{NOTIFICATION, PERMISSION_REQUEST, STOP};
        let (mut app, pane) = app_with_pane();
        let now = crate::util::unix_now();
        apply(&mut app, pane, rec(PERMISSION_REQUEST, now - 2, 0));
        assert_eq!(app.agent_state(pane), Some(("claude", AgentState::NeedsYou)));
        assert_eq!(app.agents_waiting(), 1);
        app.answer_prompt(pane);
        assert_eq!(app.agent_state(pane), Some(("claude", AgentState::Working)));
        assert_eq!(app.agents_waiting(), 0);
        let at = app.agent_answered[&pane].at;
        assert_eq!(app.agent_badge(pane).and_then(|b| b.working_since), Some(at), "the stretch starts at the answer");
        // The once-a-second re-read of the same record, and the notification of the same prompt arriving late.
        let same = app.agent_hooks.clone();
        app.apply_hook_records(same);
        assert_eq!(app.agent_state(pane), Some(("claude", AgentState::Working)), "a re-read does not revert it");
        apply(&mut app, pane, rec(NOTIFICATION, now - 2, 0));
        assert_eq!(app.agent_state(pane), Some(("claude", AgentState::Working)), "the other record of the prompt");
        // A second answer keeps the first answer's time: the pane already reads as working.
        app.answer_prompt(pane);
        assert_eq!(app.agent_answered[&pane].at, at);
        // The turn ends: its own state (written after the answer).
        apply(&mut app, pane, rec(STOP, at + 1, 0));
        assert_eq!(app.agent_state(pane), Some(("claude", AgentState::Idle)));
        assert!(!app.agent_answered.contains_key(&pane), "a newer record ends the answer");
        // The next question comes after the answer: it needs you again.
        apply(&mut app, pane, rec(PERMISSION_REQUEST, at + 5, 0));
        assert_eq!(app.agent_state(pane), Some(("claude", AgentState::NeedsYou)));
        assert_eq!(app.agents_waiting(), 1);
    }

    /// The next question after an answered one is announced from a background tab, also when it looks like the other
    /// record of the answered one; a prompt's request and notification alone are one notice.
    #[test]
    fn the_question_after_an_answer_is_announced() {
        use crate::hooks::{NOTIFICATION, PERMISSION_REQUEST};
        let (mut app, pane) = app_with_pane();
        let tab = app.tabs.iter().position(|t| t.root.contains(pane)).expect("tab");
        app.view = View::Bridge;
        app.toasts.clear();
        let now = crate::util::unix_now();
        apply(&mut app, pane, rec(PERMISSION_REQUEST, now - 2, 0));
        apply(&mut app, pane, rec(NOTIFICATION, now - 2, 0));
        assert_eq!(app.toasts.len(), 1, "one notice for one prompt");
        app.answer_prompt(pane);
        app.tabs[tab].alert = None;
        // A toast with the same text would replace the first one, so the screen is emptied first.
        app.toasts.clear();
        let next = app.agent_answered[&pane].at + 1;
        apply(&mut app, pane, rec(PERMISSION_REQUEST, next, 0));
        assert_eq!(app.toasts.len(), 1, "the second question");
        assert_eq!(app.tabs[tab].alert, Some(TabAlert::Notice));
    }

    /// Records are timed in whole seconds: a new question in the second of the answer needs you, while the other
    /// record of the answered prompt, in either order, stays quiet.
    #[test]
    fn a_question_in_the_second_of_the_answer_needs_you() {
        use crate::hooks::{NOTIFICATION, PERMISSION_REQUEST};
        for (first, late) in [(PERMISSION_REQUEST, NOTIFICATION), (NOTIFICATION, PERMISSION_REQUEST)] {
            let (mut app, pane) = app_with_pane();
            let now = crate::util::unix_now();
            apply(&mut app, pane, rec(first, now - 2, 0));
            app.answer_prompt(pane);
            let at = app.agent_answered[&pane].at;
            apply(&mut app, pane, rec(late, at, 0));
            assert_eq!(app.agent_state(pane), Some(("claude", AgentState::Working)), "{first} then {late}");
            assert!(app.inbox_items().is_empty());
        }
        let (mut app, pane) = app_with_pane();
        let asks = |tool: &str, ts: i64| {
            let mut r = rec(PERMISSION_REQUEST, ts, 0);
            r.message = Some(format!("Claude asks to run {tool}"));
            r
        };
        apply(&mut app, pane, asks("Bash", crate::util::unix_now() - 2));
        app.answer_prompt(pane);
        let at = app.agent_answered[&pane].at;
        apply(&mut app, pane, asks("Edit", at));
        assert_eq!(app.agent_state(pane), Some(("claude", AgentState::NeedsYou)));
        assert_eq!(app.inbox_items().len(), 1);
    }

    /// An answer to a pane that does not show "needs you" changes nothing, and the answer of another agent's
    /// permission request is no answer for Claude: its own rules stay.
    #[test]
    fn answers_change_only_a_claude_pane_that_needs_you() {
        use crate::hooks::{Agent, PERMISSION_REQUEST, PROMPT};
        let (mut app, pane) = app_with_pane();
        let now = crate::util::unix_now();
        apply(&mut app, pane, rec(PROMPT, now - 2, 0));
        app.answer_prompt(pane);
        assert_eq!(app.agent_state(pane), Some(("claude", AgentState::Working)));
        assert!(app.agent_answered.is_empty(), "a working pane is not answered");
        let mut codex = rec(PERMISSION_REQUEST, now - 2, 0);
        codex.agent = Some(Agent::Codex);
        apply(&mut app, pane, codex);
        app.answer_prompt(pane);
        assert_eq!(app.agent_state(pane), Some(("codex", AgentState::NeedsYou)));
        assert!(app.agent_answered.is_empty(), "another agent's question is not masked");
    }

    /// Answering a Claude question clears the outer terminal's waiting marks (the pause and the title count) at once.
    #[test]
    fn answering_clears_the_outer_waiting_marks() {
        use crate::hooks::PERMISSION_REQUEST;
        let (mut app, pane) = app_with_pane();
        let now = crate::util::unix_now();
        assert_eq!(app.outer_sequences(true).as_deref(), Some("\x1b]0;NOBLE\x07"));
        apply(&mut app, pane, rec(PERMISSION_REQUEST, now - 2, 0));
        assert_eq!(app.outer_sequences(true).as_deref(), Some("\x1b]9;4;4;0\x1b\\\x1b]0;NOBLE · ◆ 1\x07"));
        app.answer_prompt(pane);
        assert_eq!(app.outer_sequences(true).as_deref(), Some("\x1b]9;4;0;0\x1b\\\x1b]0;NOBLE\x07"));
    }

    /// OSC 7501 report-only notifications in background tabs: `idle` at start never notifies; `blocked`, `done` and
    /// `error` notify with sanitized kind/msg text; hook records keep precedence without duplicates; answering a
    /// report-only prompt does not guess (`agent_answered` stays empty).
    #[test]
    fn osc_7501_report_notifications_and_precedence() {
        use crate::hooks::PERMISSION_REQUEST;
        let (mut app, pane) = app_with_pane();
        app.cfg.terminal.notify = true;
        // Put the agent pane in a background tab.
        app.open_project_shell(std::env::temp_dir());
        app.view = View::Term(1);
        let send = |app: &mut App, bytes: &[u8]| {
            app.panes[&pane].parser().process(bytes);
            app.panes[&pane].dirty.store(true, std::sync::atomic::Ordering::Release);
            app.on_pty_output();
        };

        // Idle at start: no notification.
        send(&mut app, b"\x1b]7501;state=idle:app=claude-code\x1b\\");
        assert_eq!(app.agent_state(pane), Some(("claude", AgentState::Idle)));
        assert!(app.toasts.is_empty(), "idle at start must not notify");

        // Blocked with kind=permission and base64 msg: notifies with hook-style text and appears in Inbox.
        let msg = crate::util::base64_encode(b"Run cargo test");
        send(&mut app, format!("\x1b]7501;state=blocked:kind=permission:app=claude-code:msg={msg}\x1b\\").as_bytes());
        assert_eq!(app.agent_state(pane), Some(("claude", AgentState::NeedsYou)));
        assert!(
            app.toasts.iter().any(|t| t.text.contains("Claude asks for permission: Run cargo test")),
            "{:?}",
            app.toasts.iter().map(|t| &t.text).collect::<Vec<_>>()
        );
        assert_eq!(app.tabs[0].alert, Some(TabAlert::Notice));
        let items = app.inbox_items();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].message, "Claude asks for permission: Run cargo test");
        assert!(items[0].permission);

        // Answering a report-only prompt does not guess: the program reports its next state itself.
        app.answer_prompt(pane);
        assert!(app.agent_answered.is_empty());
        assert_eq!(app.agent_state(pane), Some(("claude", AgentState::NeedsYou)));

        // Finished (`done`) and failed (`error`) notify with their respective tab markers.
        app.toasts.clear();
        app.tabs[0].alert = None;
        send(&mut app, b"\x1b]7501;state=done:app=claude-code\x1b\\");
        assert!(app.toasts.iter().any(|t| t.text.contains("Claude finished")));
        assert_eq!(app.tabs[0].alert, Some(TabAlert::Done));

        app.toasts.clear();
        app.tabs[0].alert = None;
        let err = crate::util::base64_encode(b"rate limit");
        send(&mut app, format!("\x1b]7501;state=error:app=claude-code:msg={err}\x1b\\").as_bytes());
        assert!(app.toasts.iter().any(|t| t.text.contains("Claude stopped with an error: rate limit")));
        assert_eq!(app.tabs[0].alert, Some(TabAlert::Failed));

        // When a hook record exists, the hook keeps precedence and a subsequent 7501 report does not duplicate.
        app.toasts.clear();
        apply(&mut app, pane, rec(PERMISSION_REQUEST, crate::util::unix_now(), 0));
        app.toasts.clear();
        send(&mut app, b"\x1b]7501;state=blocked:kind=question:app=claude-code\x1b\\");
        assert!(app.toasts.is_empty(), "hook record suppresses duplicate 7501 notification");
    }

    /// `unhooked_agents` counts only open hook-capable agents whose state NOBLE genuinely does not know.
    #[test]
    fn unhooked_agents_counts_only_unknown_state_hook_capable_agents() {
        use crate::hooks::Agent;
        let (mut app, pane) = app_with_pane();
        assert_eq!(app.unhooked_agents(), 0, "plain shell");

        // Codex without hooks or OSC 7501: counted.
        app.panes.get_mut(&pane).unwrap().command = Some("codex".into());
        assert_eq!(app.unhooked_agents(), 1);

        // Once Codex reports via OSC 7501, NOBLE knows its state: not counted.
        feed_pane(&app, pane, b"\x1b]7501;state=idle:app=codex\x1b\\");
        assert_eq!(app.unhooked_agents(), 0);
        feed_pane(&app, pane, b"\x1b]7501;state=clear\x1b\\");
        assert_eq!(app.unhooked_agents(), 1);

        // Turning global Codex hooks on excludes it.
        app.hooks_on = vec![Agent::Codex];
        assert_eq!(app.unhooked_agents(), 0);
        app.hooks_on.clear();

        // Claude with session hooks is known: not counted.
        app.panes.get_mut(&pane).unwrap().command = Some("claude".into());
        app.panes.get_mut(&pane).unwrap().session_hooks = true;
        assert_eq!(app.unhooked_agents(), 0);
        app.panes.get_mut(&pane).unwrap().session_hooks = false;
        assert_eq!(app.unhooked_agents(), 1, "hand-typed claude without OSC 7501 or hooks");

        // Non-hook agent (`pi`): turning hooks on cannot help it, so not counted.
        app.panes.get_mut(&pane).unwrap().command = Some("pi".into());
        assert_eq!(app.unhooked_agents(), 0);
    }

    /// Hand-typed agents without hooks trigger the one-time offer for agents other than Claude, never for Claude,
    /// and never when the agent already reports state via OSC 7501.
    #[test]
    fn hand_typed_agent_triggers_one_time_offer_for_non_claude_only() {
        use crate::hooks::Agent;
        let (services, _git, _pr, _keep) = Services::stub();
        let (mut app, pane) = app_with_pane();
        app.services = Some(services);
        app.agents_found = vec![Agent::Claude, Agent::Codex];
        if Agent::Codex.settings_path().is_none() {
            // Isolated environment (NOBLE_NO_SYSTEM_INTEGRATIONS): missing_hooks is empty.
            return;
        }
        // Hand-typed `claude` (title "claude"): Claude is excluded from the one-time offer.
        feed_pane(&app, pane, b"\x1b]0;claude\x07");
        app.note_typed_agent_offer(pane);
        assert!(!app.hooks_offer && !app.ui_state.data.hooks_offered);

        // Hand-typed `codex` that already reports via OSC 7501: no offer needed.
        feed_pane(&app, pane, b"\x1b]0;codex\x07\x1b]7501;state=idle:app=codex\x1b\\");
        app.note_typed_agent_offer(pane);
        assert!(!app.hooks_offer && !app.ui_state.data.hooks_offered);

        // Hand-typed `codex` without OSC 7501: triggers the one-time offer once.
        feed_pane(&app, pane, b"\x1b]7501;state=clear\x1b\\");
        app.note_typed_agent_offer(pane);
        assert!(app.hooks_offer && app.ui_state.data.hooks_offered);
        assert!(app.hooks_offer_notice());
    }
}
