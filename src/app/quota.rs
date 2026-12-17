//! Quota warnings beyond Home's panel. All of them use the cached numbers: nothing here makes a request.
//! A full quota marks its launcher chip and says when it resets at launch; an agent pane's title shows the fullest
//! window past `warn_at`; a window that passed `warn_at` is noticed when its cached reset time comes.

use super::*;

/// The notice for a window whose reset time came: "Claude Code 5h quota reset".
fn reset_text(name: &str, label: &str) -> String {
    format!("{name} {} quota reset", crate::ai::window_name(label))
}

impl App {
    pub(super) fn tracks_quota(&self, id: &str) -> bool {
        self.cfg.ai.enabled && self.cfg.ai.providers.iter().any(|p| p.eq_ignore_ascii_case(id))
    }

    /// The full window of the quota that the launcher `command`'s agent runs on, with its provider's state.
    fn full_quota(&self, command: &str, now: i64) -> Option<(&ProviderState, &crate::ai::Window)> {
        let kind = crate::ai::agent_kind(Some(command), "")?;
        let state = self.quota_providers().find(|p| Some(p.id) == crate::ai::quota_provider(kind))?;
        Some((state, crate::ai::full_window(state, now)?))
    }

    /// Does the launcher's agent have a full quota now? Its chip shows ⚠ (`ui::bridge`).
    pub fn launcher_quota_full(&self, command: &str) -> bool {
        self.full_quota(command, crate::util::unix_now()).is_some()
    }

    /// Launching an agent whose quota is full says when it resets ("Claude Code 5h quota is full · resets in 1h12m").
    /// The launch itself goes on.
    pub(super) fn warn_full_quota(&mut self, command: &str) {
        let now = crate::util::unix_now();
        let text = match self.full_quota(command, now) {
            Some((state, window)) => {
                let name = crate::ai::window_name(&window.label);
                let reset = window
                    .resets_at
                    .map(|t| format!(" · resets in {}", crate::ai::reset_in(t, now)))
                    .unwrap_or_default();
                format!("{} {name} quota is full{reset}", state.name)
            }
            None => return,
        };
        self.toast(ToastLevel::Warn, text);
    }

    /// The agent pane's title warning ("5h 92%"): the fullest window of its quota at or past `warn_at` that has not
    /// reset yet. `None` while none is, or when `warn_at` is 0.
    pub fn agent_quota_warning(&self, kind: &str) -> Option<String> {
        let state = self.quota_providers().find(|p| Some(p.id) == crate::ai::quota_provider(kind))?;
        let w = crate::ai::warned_window(state, self.cfg.ai.warn_at, crate::util::unix_now())?;
        Some(format!("{} {}%", crate::ai::window_name(&w.label), w.used))
    }

    /// Arms the windows at or past `warn_at` until they reset (`check_quota_resets` notices that). A window whose reset
    /// time moved on to a later one has ended already (a reset gives a later window), so it is noticed at once; a reset
    /// time that only moved within `pace::SAME_WINDOW_SLACK` is the same window, rounded differently by the provider.
    pub(super) fn arm_quota_resets(&mut self, state: &ProviderState, windows: &[crate::ai::Window], now: i64) {
        let limit = self.cfg.ai.warn_at;
        for w in windows {
            let key = (state.id, w.label.clone());
            if let Some(&(name, t)) = self.quota_armed.get(&key)
                && w.resets_at.is_some_and(|r| crate::pace::warn_due(Some(t), r))
            {
                self.quota_armed.remove(&key);
                self.toast(ToastLevel::Ok, reset_text(name, &w.label));
            }
            if let Some(t) = w.resets_at
                && w.used >= limit
                && t > now
            {
                self.quota_armed.insert(key, (state.name, t));
            }
        }
    }

    /// One Warn notification when a fresh fetch makes a window's pace forecast say it fills before its reset
    /// ("Claude Code 5h quota will run out ~14:20 at this pace"), at most once per window: `quota_paced` holds the reset
    /// time each warning was raised for, and a later reset time (`pace::warn_due`) is a new window. It runs only when
    /// quota data arrives (no timer, no request) and is off with `warn_at = 0`, like the other quota warnings. The
    /// gate lives in memory: after a restart inside the same window the first fetch warns once more, which is cheaper
    /// and safer than persisting it (a stored gate could silence a warning that was never seen).
    pub(super) fn warn_pace(&mut self, state: &ProviderState, now: i64) {
        if self.cfg.ai.warn_at == 0 || !self.cfg.ai.enabled {
            return;
        }
        for f in crate::pace::forecasts(&self.usage_history, state, now) {
            let key = (state.id, f.label.clone());
            if !crate::pace::warn_due(self.quota_paced.get(&key).copied(), f.resets_at) {
                continue;
            }
            self.quota_paced.insert(key, f.resets_at);
            self.toast(ToastLevel::Warn, crate::pace::warning_text(state.name, &f, now, &jiff::tz::TimeZone::system()));
        }
    }

    /// Notices the armed windows whose cached reset time has come ("Claude Code 5h quota reset"). Runs on every tick;
    /// `quota_reset_wake` wakes the loop for the next one. Off while `warn_at` is 0 or AI is disabled.
    pub(super) fn check_quota_resets(&mut self, now: i64) {
        if self.cfg.ai.warn_at == 0 || !self.cfg.ai.enabled {
            self.quota_armed.clear();
            return;
        }
        let mut notes = Vec::new();
        let providers = &self.cfg.ai.providers;
        self.quota_armed.retain(|(id, label), (name, t)| {
            if !providers.iter().any(|p| p.eq_ignore_ascii_case(id)) {
                return false;
            }
            let due = *t <= now;
            if due {
                notes.push(reset_text(name, label));
            }
            !due
        });
        for text in notes {
            self.toast(ToastLevel::Ok, text);
        }
    }

    /// When the next armed reset comes, for `redraw_after`: only times still ahead, so a due one never spins the loop.
    pub(super) fn quota_reset_wake(&self) -> Option<Duration> {
        let now_ms = crate::util::unix_now_ms();
        self.quota_armed
            .values()
            .map(|&(_, t)| t.saturating_mul(1000) - now_ms)
            .filter(|ms| *ms > 0)
            .min()
            // A few milliseconds past the second, so the check sees the reset time as reached.
            .map(|ms| Duration::from_millis(ms as u64 + 5))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::{Presence, Status, Usage, Window};

    fn state(id: &'static str, name: &'static str, windows: Vec<Window>) -> ProviderState {
        ProviderState {
            id,
            name,
            login_hint: "login",
            presence: Presence::Ready,
            status: Status::Ok,
            usage: Some(Usage { windows, plan: None, note: None }),
            fetched_at: Some(1),
        }
    }

    fn win(label: &str, used: u8, resets_at: Option<i64>) -> Window {
        Window { label: label.into(), used, resets_at }
    }

    fn now() -> i64 {
        crate::util::unix_now()
    }

    fn texts(app: &App) -> Vec<String> {
        app.toasts.iter().map(|t| t.text.clone()).collect()
    }

    #[test]
    fn reset_notice_comes_at_the_cached_reset_time() {
        let mut app = App::headless(Config::default(), (100, 30));
        let t = now() + 600;
        app.handle(AppEvent::Ai(Box::new(state("claude", "Claude Code", vec![win("5H", 92, Some(t))]))));
        // The crossing raises the usual warning; only the reset notice is checked here.
        app.toasts.clear();
        // The loop wakes once for it, about when the reset time comes.
        let wake = app.quota_reset_wake().expect("armed");
        assert!(wake > Duration::from_secs(590) && wake <= Duration::from_secs(601), "{wake:?}");
        app.check_quota_resets(t - 1);
        assert!(app.toasts.is_empty(), "not before the reset time");
        app.check_quota_resets(t);
        assert_eq!(texts(&app), vec!["Claude Code 5h quota reset".to_string()]);
        app.check_quota_resets(t + 60);
        assert_eq!(app.toasts.len(), 1, "notified once per window");
        assert_eq!(app.quota_reset_wake(), None);
    }

    #[test]
    fn a_window_below_warn_at_is_not_armed() {
        let mut app = App::headless(Config::default(), (100, 30));
        let t = now() + 600;
        app.handle(AppEvent::Ai(Box::new(state("claude", "Claude Code", vec![win("5H", 50, Some(t))]))));
        assert_eq!(app.quota_reset_wake(), None);
        app.check_quota_resets(t + 1);
        assert!(app.toasts.is_empty());
    }

    #[test]
    fn a_changed_reset_time_ends_the_armed_window_at_once() {
        let mut app = App::headless(Config::default(), (100, 30));
        let t = now() + 600;
        app.handle(AppEvent::Ai(Box::new(state("codex", "Codex", vec![win("WEEK", 95, Some(t))]))));
        app.toasts.clear();
        // The provider reports a new window (a later reset time): the old one reset early.
        app.handle(AppEvent::Ai(Box::new(state("codex", "Codex", vec![win("WEEK", 10, Some(t + 5000))]))));
        assert_eq!(texts(&app), vec!["Codex week quota reset".to_string()]);
    }

    #[test]
    fn a_reset_time_that_moves_back_is_not_a_reset() {
        let mut app = App::headless(Config::default(), (100, 30));
        let t = now() + 4000;
        app.handle(AppEvent::Ai(Box::new(state("claude", "Claude Code", vec![win("5H", 100, Some(t))]))));
        app.toasts.clear();
        // An earlier reset time with the window still high: the window has not ended, so no reset is noticed now.
        app.handle(AppEvent::Ai(Box::new(state("claude", "Claude Code", vec![win("5H", 92, Some(t - 400))]))));
        assert!(!texts(&app).iter().any(|s| s.ends_with("quota reset")), "{:?}", texts(&app));
        // The reset is noticed at the reset time the provider gives now.
        app.toasts.clear();
        app.check_quota_resets(t - 400);
        assert_eq!(texts(&app), vec!["Claude Code 5h quota reset".to_string()]);
    }

    #[test]
    fn turning_warnings_off_drops_the_armed_resets() {
        let mut app = App::headless(Config::default(), (100, 30));
        let t = now() + 600;
        app.handle(AppEvent::Ai(Box::new(state("claude", "Claude Code", vec![win("5H", 92, Some(t))]))));
        assert!(app.quota_reset_wake().is_some());
        app.toasts.clear();
        app.cfg.ai.warn_at = 0;
        app.check_quota_resets(t + 1);
        assert!(app.toasts.is_empty() && app.quota_reset_wake().is_none());
    }

    #[test]
    fn full_quota_marks_the_launcher_and_says_when_it_resets() {
        let mut app = App::headless(Config::default(), (100, 30));
        // 1h12m ahead: the reset text rounds down, so a few seconds of test time do not change it.
        let t = now() + 4320 + 30;
        app.handle(AppEvent::Ai(Box::new(state("claude", "Claude Code", vec![win("5H", 100, Some(t))]))));
        assert!(app.launcher_quota_full("claude"));
        assert!(!app.launcher_quota_full("codex"), "no codex state here");
        app.toasts.clear();
        app.warn_full_quota("claude");
        assert_eq!(texts(&app), vec!["Claude Code 5h quota is full · resets in 1h12m".to_string()]);
        // Its reset passed: the cached 100% says nothing about the quota now.
        app.handle(AppEvent::Ai(Box::new(state("claude", "Claude Code", vec![win("5H", 100, Some(now() - 5))]))));
        assert!(!app.launcher_quota_full("claude"));
    }

    #[test]
    fn agent_title_warning_only_past_warn_at() {
        let mut app = App::headless(Config::default(), (100, 30));
        let t = now() + 3600;
        app.handle(AppEvent::Ai(Box::new(state("claude", "Claude Code", vec![win("5H", 92, Some(t))]))));
        assert_eq!(app.agent_quota_warning("claude").as_deref(), Some("5h 92%"));
        assert_eq!(app.agent_quota_warning("codex"), None, "no codex quota");
        app.handle(AppEvent::Ai(Box::new(state("claude", "Claude Code", vec![win("5H", 85, Some(t))]))));
        assert_eq!(app.agent_quota_warning("claude"), None, "below warn_at");
        app.handle(AppEvent::Ai(Box::new(state("claude", "Claude Code", vec![win("5H", 97, Some(t))]))));
        app.cfg.ai.warn_at = 0;
        assert_eq!(app.agent_quota_warning("claude"), None, "warn_at 0 is off");
    }

    /// A fetch at `now` with `used` percent, after history that rose 10% an hour.
    fn paced_fetch(app: &mut App, id: &'static str, name: &'static str, label: &str, used: u8, reset: i64) {
        let mut s = state(id, name, vec![win(label, used, Some(reset))]);
        s.fetched_at = Some(now());
        app.handle(AppEvent::Ai(Box::new(s)));
    }

    #[test]
    fn pace_warning_comes_once_per_window_and_again_for_the_next() {
        let mut app = App::headless(Config::default(), (100, 30));
        let t = now();
        app.usage_history.record(&UsageHistory::key("claude", "5H"), t - 3600, 40);
        // 20% an hour, 40% left: full in 2 hours; the window resets in 3h20m.
        let r1 = t + 12_000;
        paced_fetch(&mut app, "claude", "Claude Code", "5H", 60, r1);
        let got = texts(&app);
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(
            got[0].starts_with("Claude Code 5h quota will run out ~") && got[0].ends_with(" at this pace"),
            "{got:?}"
        );
        assert_eq!(app.toasts[0].level, ToastLevel::Warn);
        // The next fetches of the same window (its reset time rounded differently) say nothing.
        app.toasts.clear();
        paced_fetch(&mut app, "claude", "Claude Code", "5H", 61, r1 + 59);
        assert!(app.toasts.is_empty(), "{:?}", texts(&app));
        // Another provider's window has its own gate.
        app.usage_history.record(&UsageHistory::key("codex", "5H"), t - 3600, 40);
        paced_fetch(&mut app, "codex", "Codex", "5H", 60, r1);
        assert_eq!(texts(&app).len(), 1, "{:?}", texts(&app));
        // The window ended and the next one is forecast to fill too (its reset time is later): one more warning.
        app.toasts.clear();
        paced_fetch(&mut app, "claude", "Claude Code", "5H", 61, r1 + 1860);
        assert_eq!(texts(&app).len(), 1, "{:?}", texts(&app));
    }

    #[test]
    fn pace_warning_covers_the_weekly_window_and_respects_warn_at() {
        let mut app = App::headless(Config::default(), (100, 30));
        let t = now();
        // The weekly rule looks back 24 hours: the first sample is the oldest it takes (the window began before it).
        app.usage_history.record(&UsageHistory::key("codex", "WEEK"), t - 24 * 3600 + 5, 20);
        app.cfg.ai.warn_at = 0;
        paced_fetch(&mut app, "codex", "Codex", "WEEK", 40, t + 5 * 86_400);
        assert!(app.toasts.is_empty(), "warn_at 0 turns the pace warning off too");
        app.cfg.ai.warn_at = 90;
        // 20% a day, 60% left: 3 days, and the week resets in 5.
        paced_fetch(&mut app, "codex", "Codex", "WEEK", 40, t + 5 * 86_400);
        let got = texts(&app);
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(got[0].starts_with("Codex week quota will run out ~"), "{got:?}");
        assert!(got[0].contains(" at this pace"), "{got:?}");
    }

    #[test]
    fn no_pace_warning_when_the_window_resets_first() {
        let mut app = App::headless(Config::default(), (100, 30));
        let t = now();
        app.usage_history.record(&UsageHistory::key("claude", "5H"), t - 3600, 50);
        // 10% an hour, 40% left: 4 hours, and the window resets in 3.
        paced_fetch(&mut app, "claude", "Claude Code", "5H", 60, t + 3 * 3600);
        assert!(app.toasts.is_empty(), "{:?}", texts(&app));
    }

    /// Providers round a window's reset time differently from one fetch to the next: a reset time that moved by a
    /// second is the same window, so neither a "quota reset" notice nor a second usage warning comes. A reset time a
    /// window's length later is a new window: both come.
    #[test]
    fn a_jittered_reset_time_is_the_same_window() {
        let mut app = App::headless(Config::default(), (100, 30));
        let t = now() + 3000;
        app.handle(AppEvent::Ai(Box::new(state("claude", "Claude Code", vec![win("5H", 92, Some(t))]))));
        assert!(texts(&app).iter().any(|s| s.contains("5h usage at 92%")), "{:?}", texts(&app));
        app.toasts.clear();
        for jitter in [1, -1, 59] {
            app.handle(AppEvent::Ai(Box::new(state("claude", "Claude Code", vec![win("5H", 93, Some(t + jitter))]))));
            assert!(texts(&app).is_empty(), "jitter {jitter}: {:?}", texts(&app));
        }
        let next = t + 5 * 3600;
        app.handle(AppEvent::Ai(Box::new(state("claude", "Claude Code", vec![win("5H", 95, Some(next))]))));
        let got = texts(&app);
        assert!(got.iter().any(|s| s.ends_with("5h quota reset")), "{got:?}");
        assert!(got.iter().any(|s| s.contains("5h usage at 95%")), "{got:?}");
    }
    #[test]
    fn a_late_fetch_cannot_restore_a_disabled_provider() {
        let mut app = App::headless(Config::default(), (100, 30));
        let t = now() + 600;
        app.handle(AppEvent::Ai(Box::new(state("codex", "Codex", vec![win("WEEK", 92, Some(t))]))));
        let key = UsageHistory::key("codex", "WEEK");
        let history = app.usage_history.series[&key].clone();
        let mut cfg = app.cfg.clone();
        cfg.ai.providers.retain(|p| p != "codex");
        app.apply_config(cfg);
        app.toasts.clear();

        app.handle(AppEvent::Ai(Box::new(state("codex", "Codex", vec![win("WEEK", 100, Some(t))]))));
        assert!(app.quota_providers().all(|p| p.id != "codex"));
        assert!(!app.launcher_quota_full("codex"));
        assert_eq!(app.usage_history.series[&key], history);
        app.check_quota_resets(t);
        assert!(app.toasts.is_empty());
    }
}
