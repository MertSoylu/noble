//! Notifications: toasts and their history, the update notice, the pane output that raises them, and the outer
//! terminal's status (the progress pause and the window title while agents wait for you).

use super::*;

impl App {
    pub fn toast(&mut self, level: ToastLevel, text: impl Into<String>) {
        self.toast_target(level, text, None);
    }

    /// Appends a notification to the history (`App::notices`, capped at `NOTICE_HISTORY`).
    fn record_notice(&mut self, level: ToastLevel, text: String, target: Option<ToastTarget>) {
        self.notices.push_back(Notice { text, level, at: jiff::ZonedDateTime::now(), target });
        while self.notices.len() > NOTICE_HISTORY {
            self.notices.pop_front();
        }
    }

    /// A notification whose click does more than dismiss it (see `ToastTarget`).
    pub fn toast_target(&mut self, level: ToastLevel, text: impl Into<String>, target: Option<ToastTarget>) {
        let text = text.into();
        self.toast_serial += 1;
        self.dirty = true;
        // Errors stay until they are clicked away; the others leave after a few seconds.
        let life = match level {
            ToastLevel::Error => None,
            ToastLevel::Warn => Some(Duration::from_secs(4)),
            _ => Some(Duration::from_secs(3)),
        };
        self.record_notice(level, text.clone(), target.clone());
        self.toasts.retain(|t| t.text != text);
        self.toasts.push(Toast {
            id: self.toast_serial,
            text,
            level,
            born: Instant::now(),
            life,
            held: Duration::ZERO,
            hover_from: None,
            target,
        });
        // At most four on screen: the oldest earlier one that leaves by itself goes first (a sticky error only
        // when nothing else is left). The new one is never the one dropped: it has not been seen yet.
        if self.toasts.len() > 4 {
            let earlier = &self.toasts[..self.toasts.len() - 1];
            let oldest = earlier.iter().position(|t| t.life.is_some()).unwrap_or(0);
            self.toasts.remove(oldest);
        }
    }

    /// A notification sliding in or out.
    pub(super) fn toast_moving(&self) -> bool {
        self.anim_on()
            && self.toasts.iter().any(|t| {
                t.born.elapsed() < fx::TOAST_IN + fx::GRACE || t.expires_at().is_some_and(|u| Instant::now() >= u)
            })
    }

    /// How long notifications stay on screen after their time is up (they slide out meanwhile).
    pub fn toast_linger(&self) -> Duration {
        if self.anim_on() { fx::TOAST_OUT } else { Duration::ZERO }
    }

    pub(super) fn on_pty_output(&mut self) -> bool {
        let visible = self.visible_panes();
        let mut clip: Option<String> = None;
        let mut signals = Vec::new();
        let mut report_changes = Vec::new();
        // A changed progress report redraws too, also in a background tab: its busy marker is on the tab strip.
        let mut progress = false;
        for (id, pane) in &self.panes {
            if pane.dirty.swap(false, std::sync::atomic::Ordering::AcqRel) {
                // Taken either way (the request is spent); ignored when the setting is off.
                if let Some(c) = pane.take_clipboard().filter(|_| self.cfg.terminal.osc52_write) {
                    clip = Some(c);
                }
                progress |= pane.take_progress_changed();
                // An agent's own state report (OSC 7501) shows on the tab strip too and can notify from a background tab.
                if pane.take_agent_report_changed() {
                    progress = true;
                    report_changes.push((*id, visible.contains(id)));
                }
                let started = pane.take_started();
                let prompt = pane.take_prompt();
                signals.push(PaneSignal {
                    id: *id,
                    visible: visible.contains(id),
                    bell: pane.take_bell(),
                    notice: pane.take_notice(),
                    // A program's own notification (OSC 9 / 777) asks for the user.
                    notice_mark: TabAlert::Notice,
                    started,
                    finished: prompt.and_then(|_| started.or(pane.command_started).map(|t| t.elapsed())),
                    cwd: prompt.map(|_| pane.cwd()),
                    exit: prompt.flatten(),
                    failed: false,
                });
            }
        }
        // The Agent Inbox previews the screens of waiting agents, which are mostly in tabs that are not shown.
        let inbox = matches!(self.overlay, Some(Overlay::Inbox(_)));
        let mut shown = progress || signals.iter().any(|s| s.visible || inbox);
        for mut sig in signals {
            if let Some(p) = self.panes.get_mut(&sig.id) {
                p.last_output = Some(Instant::now());
                p.drop_stale_selection();
                // The shell marks command starts: from now on only that mark starts the clock.
                if let Some(t) = sig.started {
                    p.start_marks = true;
                    p.ran = true;
                    p.command_started = Some(t);
                }
            }
            if let Some(cwd) = &sig.cwd {
                // Command finished: the repo may have changed.
                self.refresh_git_at(cwd);
                // An agent there has exited; the tab title in the top bar may change too.
                shown |= self.agent_state(sig.id).is_some();
                self.clear_agent(sig.id);
                if let Some(p) = self.panes.get_mut(&sig.id) {
                    // Only a command typed at a prompt counts (`Pane::command_ran`): the shell's first
                    // prompt (after it starts, or after a launcher command, whose code the shell does
                    // not know) and an Enter on an empty line leave the last result in place.
                    if let Some(took) = sig.finished.filter(|_| p.command_ran()) {
                        p.last_result = Some(CommandResult { code: sig.exit, took, at: Instant::now() });
                        sig.failed = sig.exit.is_some_and(|code| code != 0);
                    }
                    p.command_started = None;
                    p.edited = false;
                    p.ran = false;
                    p.draft = false;
                    p.entered.set(false);
                    p.prompted = true;
                    p.session_hooks = false;
                }
            }
            self.search_output(sig.id);
            self.notify(&sig);
            if sig.cwd.is_none() {
                self.note_typed_agent_offer(sig.id);
            }
        }
        for (id, is_visible) in report_changes {
            self.on_agent_report(id, is_visible);
        }
        // The output may have moved the link under the pointer (its highlight and ctrl+click target follow).
        self.refresh_link_hover();
        if let Some(text) = clip {
            self.set_clipboard(&text, false);
        }
        shown
    }

    /// A folder check came back (`Pane::cwd`). While it was pending the prompt's git refresh ran on the start
    /// folder, so the folder the pane shows now is refreshed here. `true` when the answer was stored.
    pub(super) fn on_pane_cwd(&mut self, id: PaneId, reported: &str, usable: bool) -> bool {
        let Some(pane) = self.panes.get(&id) else { return false };
        if !pane.set_cwd_usable(reported, usable) {
            return false;
        }
        let cwd = pane.cwd();
        if cwd != pane.start_cwd {
            self.refresh_git_at(&cwd);
        }
        true
    }

    /// Turns signals from background tabs into tab markers and notifications.
    pub(super) fn notify(&mut self, sig: &PaneSignal) {
        let Some(ti) = self.tabs.iter().position(|t| t.root.contains(sig.id)) else { return };
        let target = Some(ToastTarget::Pane { tab: self.tabs[ti].id, pane: sig.id });
        let title = self.tab_title(ti);
        let long = sig
            .finished
            .filter(|d| self.cfg.terminal.notify_after > 0 && d.as_secs() >= self.cfg.terminal.notify_after);
        let took = long.map(crate::util::fmt_duration);
        let message = if let Some(n) = &sig.notice {
            Some(format!("{title} · {n}"))
        } else if let Some(took) = took {
            Some(match sig.exit.filter(|_| sig.failed) {
                Some(code) => format!("{title} · failed (exit {code}) after {took}"),
                None => format!("{title} · done in {took}"),
            })
        } else if sig.bell {
            Some(format!("{title} · needs attention"))
        } else {
            None
        };
        // The marker on the tab strip: the most urgent thing that happened. A short command that
        // fails leaves a marker only (no toast, no bell): failures of quick commands are routine.
        let kind = [
            (sig.notice.is_some(), sig.notice_mark),
            (sig.bell, TabAlert::Notice),
            (sig.failed, TabAlert::Failed),
            (long.is_some(), TabAlert::Done),
        ]
        .into_iter()
        .filter_map(|(on, kind)| on.then_some(kind))
        .max();
        let tab = &mut self.tabs[ti];
        // A pane is "seen" only when it is actually drawn (zoom counts) and the window is not known to have lost focus.
        let seen = sig.visible && self.window_focused != Some(false);
        if seen {
            // On a seen pane only the app's own notice is shown.
            if let Some(n) = &sig.notice {
                self.toast_target(ToastLevel::Info, n.clone(), target);
            }
            return;
        }
        // Only window focus is missing: ring, send the desktop notification and list it, without piling toasts on the
        // visible tab.
        if sig.visible {
            let Some(message) = message else { return };
            if self.cfg.terminal.notify {
                self.record_notice(ToastLevel::Info, message.clone(), target);
                self.outer_notice = Some(message);
                self.outer_bell = true;
                self.dirty = true;
            }
            return;
        }
        tab.activity = true;
        match kind {
            Some(TabAlert::Notice) => tab.raise_notice(sig.id),
            Some(kind) => tab.raise(kind),
            None => {}
        }
        let Some(message) = message else { return };
        if self.cfg.terminal.notify {
            self.outer_notice = Some(message.clone());
            self.toast_target(ToastLevel::Info, message, target);
            // Like the desktop notification: no bell while the window is known to be in front.
            self.outer_bell = self.window_focused != Some(true);
        }
    }

    /// The sequences that bring the outer terminal's progress pause and window title up to date with the agents
    /// waiting for the user (`outer::changes`), `None` when nothing changed since the last call. `progress`: the
    /// outer terminal shows the progress report (`outer::progress_supported`).
    pub fn outer_sequences(&mut self, progress: bool) -> Option<String> {
        let next = crate::outer::Status::new(self.dev, self.agents_waiting());
        if next == self.outer_shown {
            return None;
        }
        let seq = crate::outer::changes(&self.outer_shown, &next, progress);
        self.outer_shown = next;
        (!seq.is_empty()).then_some(seq)
    }

    /// Sets up the update check: the previous check's result shows right away,
    /// and if it is older than a day the first `tick` performs a new one.
    pub(super) fn init_updates(&mut self) {
        if !crate::update::check_allowed() {
            return;
        }
        let latest = self.ui_state.data.update_latest.clone();
        self.set_latest_version(&latest);
        let age = crate::util::unix_now().saturating_sub(self.ui_state.data.update_checked);
        let wait = (crate::update::CHECK_INTERVAL - age).clamp(0, crate::update::CHECK_INTERVAL);
        self.next_update_check = Some(Instant::now() + Duration::from_secs(wait as u64));
    }

    /// Latest known release: announced when newer than this one and not dismissed.
    pub fn set_latest_version(&mut self, version: &str) {
        let newer = crate::update::is_newer(version, crate::update::current());
        let skipped = self.ui_state.data.update_skipped == version;
        self.update_available = (newer && !skipped).then(|| version.to_string());
    }

    /// New version to show bottom right (none when the setting is off).
    pub fn update_notice(&self) -> Option<&str> {
        self.update_available.as_deref().filter(|_| self.cfg.general.check_updates)
    }

    /// Runs `noble update` in a new tab; the progress shows there.
    pub fn start_update(&mut self) {
        let Ok(exe) = std::env::current_exe() else { return };
        let command = match update_command(&self.shell, &exe) {
            Ok(command) => command,
            Err(text) => {
                // The notice stays: nothing ran, and the update can still be started from a terminal.
                self.toast(ToastLevel::Warn, text);
                return;
            }
        };
        let cwd = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        // A tab that did not open already said why (its spawn error): the notice stays and nothing runs.
        if !self.new_tab(cwd, Some(&command), Some("NOBLE update".into())) {
            return;
        }
        self.update_available = None;
    }

    /// Dismisses the notice: never shown again for the same version.
    pub fn dismiss_update(&mut self) {
        if let Some(v) = self.update_available.take() {
            self.edit_ui_state(|d| d.update_skipped = v);
        }
    }
}

/// The command line the update notice's tab runs (`noble update` through the running binary), or the toast text when
/// cmd.exe cannot take the path. The shell quotes the program's path (`invocation_of`).
fn update_command(shell: &ShellSpec, exe: &Path) -> Result<String, String> {
    shell
        .invocation_of(exe, "update")
        .ok_or_else(|| "cmd.exe cannot take this program's path: run `noble update` in a terminal".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Four sticky errors on screen: a new notification still shows, and the oldest error makes room for it.
    #[test]
    fn a_new_toast_shows_over_four_sticky_errors() {
        let mut app = App::headless(Config::default(), (120, 30));
        for i in 0..4 {
            app.toast(ToastLevel::Error, format!("error {i}"));
        }
        app.toast(ToastLevel::Info, "agent done");
        let texts: Vec<_> = app.toasts.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["error 1", "error 2", "error 3", "agent done"]);
        // With one that leaves by itself among them, that one goes rather than an error.
        app.toast(ToastLevel::Error, "error 4");
        let texts: Vec<_> = app.toasts.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(texts, ["error 1", "error 2", "error 3", "error 4"]);
    }

    /// A headless app with two tabs of one shell pane each; the second tab's pane is returned too.
    fn app_with_two_tabs() -> (App, PaneId) {
        let mut app = App::headless(Config::default(), (120, 30));
        app.new_tab(std::env::temp_dir(), None, Some("first".into()));
        app.new_tab(std::env::temp_dir(), None, Some("second".into()));
        let pane = app.tabs[1].focus;
        (app, pane)
    }

    fn signal(id: PaneId, visible: bool) -> PaneSignal {
        PaneSignal {
            id,
            visible,
            bell: false,
            notice: None,
            notice_mark: TabAlert::Notice,
            started: None,
            finished: None,
            cwd: None,
            exit: None,
            failed: false,
        }
    }

    /// Every kind of pane notification (a notice, a bell, a long command) carries the pane's tab and pane ids,
    /// on a background tab and on the visible one.
    #[test]
    fn pane_notifications_point_at_their_tab_and_pane() {
        let (mut app, pane) = app_with_two_tabs();
        app.cfg.terminal.notify = true;
        app.cfg.terminal.notify_after = 10;
        let want = Some(ToastTarget::Pane { tab: app.tabs[1].id, pane });
        app.view = View::Term(0);
        let notice = PaneSignal { notice: Some("agent says hi".into()), ..signal(pane, false) };
        let bell = PaneSignal { bell: true, ..signal(pane, false) };
        let long = PaneSignal { finished: Some(Duration::from_secs(30)), exit: Some(0), ..signal(pane, false) };
        for (kind, sig) in [("notice", notice), ("bell", bell), ("long command", long)] {
            app.toasts.clear();
            app.notify(&sig);
            assert_eq!(app.toasts.last().map(|t| t.target.clone()), Some(want.clone()), "{kind}");
            assert_eq!(app.notices.back().map(|n| n.target.clone()), Some(want.clone()));
        }
        // The visible tab shows the app's own notices, and they lead to the pane too.
        app.view = View::Term(1);
        app.toasts.clear();
        app.notify(&PaneSignal { notice: Some("visible note".into()), ..signal(pane, true) });
        assert_eq!(app.toasts.last().map(|t| t.target.clone()), Some(want));
    }

    /// A background tab's notification rings the outer terminal's bell unless the window is known to be in front,
    /// like the desktop notification (`outer_notice`, which the frame loop skips while focused).
    #[test]
    fn no_outer_bell_while_the_window_is_focused() {
        let (mut app, pane) = app_with_two_tabs();
        app.cfg.terminal.notify = true;
        app.view = View::Term(0);
        let notice = || PaneSignal { notice: Some("agent says hi".into()), ..signal(pane, false) };
        for (focused, bell) in [(Some(true), false), (Some(false), true), (None, true)] {
            app.window_focused = focused;
            app.outer_bell = false;
            app.notify(&notice());
            assert_eq!(app.outer_bell, bell, "focused: {focused:?}");
        }
    }

    /// A pane that is not in any tab (closed) raises nothing.
    #[test]
    fn a_closed_pane_raises_no_notification() {
        let (mut app, _) = app_with_two_tabs();
        app.toasts.clear();
        app.notify(&PaneSignal { bell: true, ..signal(PaneId::MAX, false) });
        assert!(app.toasts.is_empty());
    }

    /// The update notice's tab runs `noble update` through the running binary, quoted per shell. For a path the shell
    /// cannot take (`%` in cmd.exe) the result is the toast text and nothing runs. Pure: no tab is opened.
    #[test]
    fn update_tab_runs_noble_update() {
        let exe = Path::new(r"C:\Tools\noble.exe");
        let cmd = ShellSpec::new("cmd.exe", vec![]);
        let pwsh = ShellSpec::new("pwsh", vec![]);
        assert_eq!(update_command(&cmd, exe), Ok(r#""C:\Tools\noble.exe" update"#.into()));
        assert_eq!(update_command(&pwsh, exe), Ok(r"& 'C:\Tools\noble.exe' update".into()));
        let refused = update_command(&cmd, Path::new(r"C:\50%\noble.exe")).unwrap_err();
        assert!(refused.contains("cmd.exe cannot take this program's path"), "{refused}");
    }

    /// A visible pane in the current tab whose window lost focus rings, sends a desktop notification and
    /// records the notice without piling up toasts; quick commands stay silent.
    #[test]
    fn unfocused_window_alerts_visible_pane_without_toast_and_keeps_thresholds() {
        let (mut app, pane) = app_with_two_tabs();
        app.cfg.terminal.notify = true;
        app.cfg.terminal.notify_after = 10;
        app.view = View::Term(1);
        app.window_focused = Some(false);
        app.toasts.clear();
        app.notices.clear();

        // A quick command (< notify_after) must not notify.
        app.notify(&PaneSignal { finished: Some(Duration::from_secs(2)), exit: Some(0), ..signal(pane, true) });
        assert!(!app.outer_bell && app.outer_notice.is_none() && app.notices.is_empty() && app.toasts.is_empty());

        // A long command notifies via bell + outer_notice + notice list, with no toast piled up.
        app.notify(&PaneSignal { finished: Some(Duration::from_secs(15)), exit: Some(0), ..signal(pane, true) });
        assert!(app.outer_bell);
        assert!(app.outer_notice.as_deref().is_some_and(|s| s.contains("done in 15s")));
        assert_eq!(app.notices.len(), 1);
        assert!(app.toasts.is_empty(), "no toast piles up when only window focus is missing");

        // An agent hook stop/permission on the visible tab while unfocused does the same.
        app.outer_bell = false;
        app.outer_notice = None;
        let now = crate::util::unix_now();
        app.apply_hook_records(std::collections::HashMap::from([(
            pane,
            crate::hooks::HookRecord {
                event: crate::hooks::STOP.into(),
                message: None,
                ts: now,
                agent: Some(crate::hooks::Agent::Claude),
                session: None,
                subagents: 0,
            },
        )]));
        assert!(app.outer_bell);
        assert!(app.outer_notice.as_deref().is_some_and(|s| s.contains("Claude finished")));
        assert_eq!(app.notices.len(), 2);
        assert!(app.toasts.is_empty());
    }

    /// A pane hidden behind another zoomed pane in the active tab is not seen, so its agent hooks and alerts
    /// raise the normal notification (toast + list + outer notice).
    #[test]
    fn zoomed_out_pane_in_active_tab_notifies() {
        let mut cfg = Config::default();
        cfg.terminal.project_picker = false;
        cfg.terminal.notify = true;
        let mut app = App::headless(cfg, (120, 30));
        app.new_tab(std::env::temp_dir(), None, Some("split".into()));
        let a = app.tabs[0].focus;
        app.run(crate::keys::Action::SplitRight);
        let b = app.tabs[0].focus;
        app.toggle_zoom(0, b);
        assert_eq!(app.visible_panes(), vec![b]);
        app.window_focused = Some(true);
        app.toasts.clear();
        app.notices.clear();

        let now = crate::util::unix_now();
        app.apply_hook_records(std::collections::HashMap::from([(
            a,
            crate::hooks::HookRecord {
                event: crate::hooks::PERMISSION_REQUEST.into(),
                message: Some("Claude asks to run Bash".into()),
                ts: now,
                agent: Some(crate::hooks::Agent::Claude),
                session: None,
                subagents: 0,
            },
        )]));
        assert_eq!(app.toasts.len(), 1, "hidden pane raises a toast");
        assert!(app.toasts[0].text.contains("Claude asks to run Bash"));
        assert_eq!(app.notices.len(), 1);
    }
}
