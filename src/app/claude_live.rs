//! The state of a Claude session typed by hand, read from `claude agents --json` (`bg::read_panes`): the fallback for
//! a pane whose Claude has no hooks and does not report its state with OSC 7501. Claude reports only when the terminal
//! answers its query, and Windows' console host does not pass that answer on.
//!
//! Each reading starts a process, so it follows the pane's output instead of a timer: once after the output went
//! quiet, and again while output keeps coming from a session last read as not working. A pane without new output is
//! never read again. The reading is stored as an `AgentReport`, so states, inbox and notifications treat it like a
//! report of the program itself.

use std::time::{Duration, Instant};

use super::App;
use crate::bg::{BgRequest, LiveState};
use crate::hooks::Agent;
use crate::term::layout::PaneId;
use crate::term::pane::{AgentReport, Pane, ReportKind, ReportState};

/// Output that stopped this long ago: a working Claude animates its spinner all the time, so the turn is over or it
/// asks something.
const QUIET: Duration = Duration::from_millis(1500);
/// Shortest time between two readings.
const GAP: Duration = Duration::from_secs(5);
const GAP_ON_BATTERY: Duration = Duration::from_secs(15);
/// A session read as working whose output never pauses is still read again after this time.
const RECHECK: Duration = Duration::from_secs(60);

/// What was read for a pane.
#[derive(Clone, Debug)]
pub(super) struct ClaudeReading {
    /// When it was asked for: output that came later may have changed the state.
    asked: Instant,
    /// `None`: `claude agents` lists no session of this pane.
    report: Option<AgentReport>,
}

/// When a pane needs its next reading; `None` while nothing new came from it.
fn due_at(last_output: Instant, reading: Option<(Instant, bool)>, gap: Duration) -> Option<Instant> {
    let quiet = last_output + QUIET;
    match reading {
        None => Some(quiet),
        Some((asked, _)) if last_output <= asked => None,
        Some((asked, true)) => Some(quiet.min(asked + RECHECK).max(asked + gap)),
        Some((asked, false)) => Some(asked + gap),
    }
}

impl App {
    /// The state the agent in a pane reports: its own report (OSC 7501), else what was read for a typed `claude`.
    pub fn pane_report(&self, pane: PaneId) -> Option<AgentReport> {
        let p = self.panes.get(&pane)?;
        p.agent_report().or_else(|| {
            let report = self.claude_readings.get(&pane)?.report.clone();
            report.filter(|_| p.runs_claude())
        })
    }

    /// Panes that run a Claude nothing else tells about, with their shell's process.
    fn unreported_claudes(&self) -> impl Iterator<Item = (PaneId, u32, &Pane)> {
        let hooks = self.hooks_on(Agent::Claude);
        self.panes.iter().filter(move |_| !hooks).filter_map(|(id, p)| {
            let known = p.session_hooks || p.is_exited() || self.agent_hooks.contains_key(id);
            let pid = p.pid.filter(|_| !known && p.runs_claude() && p.agent_report().is_none())?;
            Some((*id, pid, p))
        })
    }

    /// When the next reading is due (`redraw_after`, `request_claude_readings`). One runs at a time.
    pub(super) fn claude_reading_due(&self) -> Option<Instant> {
        if self.services.is_none() || self.claude_in_flight {
            return None;
        }
        let gap = if self.on_battery() { GAP_ON_BATTERY } else { GAP };
        let next = self
            .unreported_claudes()
            .filter_map(|(id, _, p)| {
                let reading = self.claude_readings.get(&id).map(|r| {
                    let working = r.report.as_ref().is_some_and(|r| r.state == ReportState::Working);
                    (r.asked, working)
                });
                due_at(p.last_output?, reading, gap)
            })
            .min()?;
        Some(self.claude_asked.map_or(next, |t| next.max(t + gap)))
    }

    /// Asks for the states of all such panes when one is due. Called from `tick`.
    pub(super) fn request_claude_readings(&mut self) {
        let now = Instant::now();
        if self.claude_reading_due().is_none_or(|at| at > now) {
            return;
        }
        let panes: Vec<(PaneId, u32)> = self.unreported_claudes().map(|(id, pid, _)| (id, pid)).collect();
        if self.services.as_ref().is_some_and(|s| s.bg_req.send(BgRequest::Panes(panes)).is_ok()) {
            self.claude_in_flight = true;
            self.claude_asked = Some(now);
        }
    }

    /// Stores the states read for `panes` (`None`: no session there). `true` when something shown changed.
    pub fn set_claude_readings(&mut self, panes: Vec<(PaneId, Option<LiveState>)>) -> bool {
        self.claude_in_flight = false;
        let asked = self.claude_asked.unwrap_or_else(Instant::now);
        let visible = self.visible_panes();
        let mut changed = false;
        for (id, live) in panes {
            // The program may have ended meanwhile.
            if !self.panes.get(&id).is_some_and(Pane::runs_claude) {
                continue;
            }
            let old = self.claude_readings.get(&id).and_then(|r| r.report.clone());
            let report = live.map(|live| next_report(old.as_ref(), live));
            changed |= report != old;
            self.claude_readings.insert(id, ClaudeReading { asked, report });
            self.on_agent_report(id, visible.contains(&id));
        }
        changed
    }

    /// A key answered the prompt a pane was read to wait on: it works until the next reading.
    pub(super) fn claude_reading_answered(&mut self, pane: PaneId) {
        if let Some(report) = self.claude_readings.get_mut(&pane).and_then(|r| r.report.as_mut())
            && report.state == ReportState::Blocked
        {
            *report = next_report(None, LiveState::Working);
            self.agent_reports.insert(pane, report.clone());
            self.dirty = true;
        }
    }
}

/// The reading `live` as a report. An idle session that worked at the reading before has finished its turn; one that
/// is idle at the first reading, or after a prompt was dismissed, is only idle.
fn next_report(old: Option<&AgentReport>, live: LiveState) -> AgentReport {
    let (state, kind, msg) = match live {
        LiveState::Working => (ReportState::Working, None, None),
        LiveState::Idle => match old.map(|o| o.state) {
            Some(ReportState::Working | ReportState::Done) => (ReportState::Done, None, None),
            _ => (ReportState::Idle, None, None),
        },
        LiveState::Waiting(what) => match what.as_str() {
            "permission prompt" => (ReportState::Blocked, Some(ReportKind::Permission), None),
            "input needed" => (ReportState::Blocked, Some(ReportKind::Question), None),
            _ => (ReportState::Blocked, None, (!what.is_empty()).then_some(what)),
        },
    };
    let same = old.filter(|o| o.state == state && o.kind == kind && o.msg == msg);
    let ts = same.map_or_else(crate::util::unix_now, |o| o.ts);
    AgentReport { state, kind, app: Some(Agent::Claude), msg, ts }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{AgentState, Services};
    use crate::config::Config;

    /// An app with one tab whose shell runs `claude` as typed: its title named Claude, then became the task's.
    fn app_with_claude() -> (App, PaneId) {
        let mut app = App::headless(Config::default(), (100, 30));
        app.open_project_shell(std::env::temp_dir());
        let id = app.tabs[0].focus;
        app.panes[&id].parser().process(b"\x1b]0;Claude Code\x07\x1b]0;Fix the parser\x07");
        (app, id)
    }

    fn permission() -> LiveState {
        LiveState::Waiting("permission prompt".into())
    }

    #[test]
    fn a_reading_is_due_only_after_new_output() {
        let start = Instant::now();
        let at = |secs: f32| start + Duration::from_secs_f32(secs);
        assert_eq!(due_at(at(1.0), None, GAP), Some(at(2.5)), "first: once the output is quiet");
        assert_eq!(due_at(at(1.0), Some((at(2.5), false)), GAP), None, "nothing new since");
        assert_eq!(due_at(at(1.0), Some((at(2.5), true)), GAP), None);
        // Working: read again when its spinner stops, not while it turns, but never forgotten.
        assert_eq!(due_at(at(20.0), Some((at(2.5), true)), GAP), Some(at(21.5)));
        assert_eq!(due_at(at(3.0), Some((at(2.5), true)), GAP), Some(at(7.5)), "the gap holds");
        assert_eq!(due_at(at(90.0), Some((at(2.5), true)), GAP), Some(at(62.5)));
        // Not working: new output may mean that it started.
        assert_eq!(due_at(at(20.0), Some((at(2.5), false)), GAP), Some(at(7.5)));
    }

    #[test]
    fn only_a_claude_nothing_else_reports_is_read() {
        let (mut app, id) = app_with_claude();
        let (mut services, _git, _pr, _rest) = Services::stub();
        let (bg_req, requests) = std::sync::mpsc::channel();
        services.bg_req = bg_req;
        app.services = Some(services);
        app.hooks_on.clear();
        let long_ago = Instant::now().checked_sub(Duration::from_secs(9)).expect("uptime");
        app.panes.get_mut(&id).unwrap().last_output = Some(long_ago);
        let pid = app.panes[&id].pid.expect("pid");

        app.panes.get_mut(&id).unwrap().session_hooks = true;
        assert!(app.claude_reading_due().is_none(), "its hooks tell");
        app.panes.get_mut(&id).unwrap().session_hooks = false;
        app.hooks_on = vec![Agent::Claude];
        assert!(app.claude_reading_due().is_none(), "the global hooks tell");
        app.hooks_on.clear();
        app.panes[&id].parser().process(b"\x1b]7501;state=idle:app=claude-code\x07");
        assert!(app.claude_reading_due().is_none(), "it reports itself");
        app.panes[&id].parser().process(b"\x1b]7501;state=clear\x07");

        app.request_claude_readings();
        app.request_claude_readings();
        let asked: Vec<BgRequest> = requests.try_iter().collect();
        assert_eq!(asked, [BgRequest::Panes(vec![(id, pid)])], "asked once, one at a time");
        app.set_claude_readings(vec![(id, Some(LiveState::Idle))]);
        assert!(app.claude_reading_due().is_none(), "no output since: nothing to read");
        app.panes.get_mut(&id).unwrap().last_output = Some(Instant::now());
        let due = app.claude_reading_due().expect("new output");
        assert!(due > Instant::now() + Duration::from_secs(3), "not before the gap is over");
        // Back at the prompt nothing runs.
        app.panes[&id].parser().process(b"\x1b]133;A\x07");
        app.panes.get_mut(&id).unwrap().prompted = true;
        app.panes.get_mut(&id).unwrap().command_started = None;
        assert!(app.claude_reading_due().is_none());
    }

    #[test]
    fn readings_give_the_state_and_notify_like_reports() {
        let (mut app, id) = app_with_claude();
        app.view = crate::app::View::Bridge;
        app.cfg.terminal.notify = true;
        let read = |app: &mut App, live| app.set_claude_readings(vec![(id, Some(live))]);
        assert!(read(&mut app, LiveState::Idle));
        assert_eq!(app.agent_state(id), Some(("claude", AgentState::Idle)), "whatever its title says");
        assert!(!read(&mut app, LiveState::Idle), "nothing changed");
        assert!(app.toasts.is_empty(), "idle at the first reading is no finished turn");
        assert_eq!(app.unhooked_agents(), 0);

        read(&mut app, LiveState::Working);
        assert_eq!(app.agent_state(id), Some(("claude", AgentState::Working)));
        read(&mut app, permission());
        assert_eq!(app.agent_state(id), Some(("claude", AgentState::NeedsYou)));
        assert!(app.toasts.iter().any(|t| t.text.contains("Claude asks for permission")));
        let items = app.inbox_items();
        assert!(items.len() == 1 && items[0].permission);

        app.answer_prompt(id);
        assert_eq!(app.agent_state(id), Some(("claude", AgentState::Working)), "answered");
        app.toasts.clear();
        read(&mut app, LiveState::Idle);
        assert!(app.toasts.iter().any(|t| t.text.contains("Claude finished")));

        // Its own report and a hook record win over the reading.
        app.panes[&id].parser().process(b"\x1b]7501;state=working:app=claude-code\x07");
        assert_eq!(app.agent_state(id), Some(("claude", AgentState::Working)));
        app.panes[&id].parser().process(b"\x1b]7501;state=clear\x07");
        // No session in the pane: unknown again.
        app.set_claude_readings(vec![(id, None)]);
        assert!(app.pane_report(id).is_none());
        read(&mut app, permission());
        app.clear_agent(id);
        assert!(app.pane_report(id).is_none(), "gone with the program");
    }

    #[test]
    fn a_dismissed_prompt_is_not_a_finished_turn() {
        let blocked = next_report(None, permission());
        assert_eq!(next_report(Some(&blocked), LiveState::Idle).state, ReportState::Idle);
        let other = next_report(None, LiveState::Waiting("dialog open".into()));
        assert_eq!((other.kind, other.msg.as_deref()), (None, Some("dialog open")));
        let again = next_report(Some(&AgentReport { ts: 5, ..blocked }), permission());
        assert_eq!(again.ts, 5, "still the same wait");
    }
}
