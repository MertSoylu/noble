//! Home: project cards, launchers, AI quota, the project list and adding folders.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use noble::ai::{Presence, ProviderState, Status, Usage, Window};
use noble::app::App;
use noble::event::AppEvent;
use noble::keys::Action;
use noble::pr::{Checks, PrInfo, PrState};
use noble::projects::Project;
use std::time::{Duration, Instant, SystemTime};

use super::common::*;

#[test]
fn home_shortcuts_only_appear_beside_the_large_clock() {
    use noble::app::{Hit, Overlay};
    let mut app = demo_app(110, 30);
    for action in [Action::Help, Action::AgentInbox] {
        let text = render(&mut app, 110, 30);
        let link = find_hit(&app, |h| *h == Hit::HomeAction(action)).expect(&text);
        assert!(link.y < 6);
        click(&mut app, link.x + 5, link.y);
        assert!(matches!(
            (action, app.overlay.take()),
            (Action::Help, Some(Overlay::Help(_))) | (Action::AgentInbox, Some(Overlay::Inbox(_)))
        ));
    }
    render(&mut app, 76, 24);
    assert!(find_hit(&app, |h| matches!(h, Hit::HomeAction(_))).is_none());
}

/// The selected project's card shows its quick tasks as TASKS chips at 160x45, the hint bar gets `g run
/// task`, and a project without tasks shows neither.
#[test]
fn bridge_card_shows_task_chips() {
    let tasks = ["npm run dev", "npm run build", "cargo test"];
    let mut app = demo_app(160, 45);
    let mut projects = app.projects.clone();
    for p in &mut projects {
        p.tasks = tasks.iter().map(|t| t.to_string()).collect();
    }
    app.handle(AppEvent::Projects(projects));
    let text = render(&mut app, 160, 45);
    save("bridge-tasks-160x45", &text);
    assert!(text.contains("TASKS") && text.contains("▸ npm run dev"), "{text}");
    // Narrower and shorter screens: the chips wrap or are left out, never drawn past the card.
    for (w, h) in SIZES {
        let text = render(&mut app, w, h);
        save(&format!("bridge-tasks-{w}x{h}"), &text);
    }
    assert!(text.contains("▸ cargo test") && text.contains("T run task"), "{text}");
    // Home's `T` lists the same tasks in the palette, in the TASK group.
    app.on_key(KeyEvent::new(KeyCode::Char('T'), KeyModifiers::SHIFT));
    let Some(noble::app::Overlay::Palette(st)) = &app.overlay else { panic!("g opens the task list") };
    let titles: Vec<&str> = st.matches.iter().map(|i| st.all[*i].title.as_str()).collect();
    assert_eq!(titles, ["Run: npm run dev", "Run: npm run build", "Run: cargo test"]);
    app.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    // Without tasks: no section, no hint.
    let mut app = demo_app(160, 45);
    let text = render(&mut app, 160, 45);
    assert!(!text.contains("TASKS") && !text.contains("T run task"), "{text}");
    app.on_key(KeyEvent::new(KeyCode::Char('T'), KeyModifiers::SHIFT));
    assert!(app.overlay.is_none(), "T does nothing without tasks");
}

/// A launcher on `T` keeps the key: it runs, the task list does not open and the hint is left out.
#[test]
fn launcher_on_t_keeps_the_key() {
    let mut app = demo_app(160, 45);
    let mut projects = app.projects.clone();
    for p in &mut projects {
        p.tasks = vec!["cargo test".to_string()];
    }
    app.handle(AppEvent::Projects(projects));
    app.launchers = vec![(
        noble::config::Launcher { key: "T".into(), name: "tool".into(), command: "echo tool".into(), show: true },
        true,
    )];
    let tabs = app.tabs.len();
    let text = render(&mut app, 160, 45);
    assert!(!text.contains("T run task"), "{text}");
    app.on_key(KeyEvent::new(KeyCode::Char('T'), KeyModifiers::SHIFT));
    assert!(app.overlay.is_none(), "the launcher runs instead of the task list");
    assert_eq!(app.tabs.len(), tabs + 1, "the launcher opened its tab");
}

#[test]
fn bridge_shows_the_version() {
    let version = format!("v{}", env!("CARGO_PKG_VERSION"));
    // Big hero (160x45) and compact hero (90x28) both show it; small sizes must not overflow.
    for (w, h) in [(160, 45), (110, 30), (90, 28)] {
        let mut app = demo_app(w, h);
        let text = render(&mut app, w, h);
        assert!(
            text.contains(&version),
            "{w}x{h}
{text}"
        );
    }
    for (w, h) in SIZES {
        let mut app = demo_app(w, h);
        let text = render(&mut app, w, h);
        assert!(text.lines().count() <= h as usize, "{w}x{h}");
        assert!(text.lines().all(|l| l.chars().count() <= w as usize), "{w}x{h}");
    }
}

#[test]
fn bridge_renders_at_all_sizes() {
    for (w, h) in SIZES {
        let mut app = demo_app(w, h);
        let text = render(&mut app, w, h);
        save(&format!("bridge-{w}x{h}"), &text);
        if w >= 56 {
            assert!(text.contains("Projects"), "{w}x{h}\n{text}");
            assert!(text.contains("noble-rs"), "{w}x{h}");
        }
        if w >= 92 && h >= 16 {
            assert!(text.contains("AI usage"), "{w}x{h}\n{text}");
            assert!(text.contains("System"));
            assert!(text.contains("Claude Code"));
            assert!(
                text.contains("PROJECT") && text.contains("STATUS"),
                "{w}x{h}
{text}"
            );
            // With the card open the git summary is not repeated on the footer row: the card's title has the folder
            // and its STATUS column has the counts.
            assert!(!text.contains("uncommitted"), "{w}x{h}\n{text}");
            assert!(text.contains("● 3"), "{w}x{h}\n{text}");
            // The old process list was removed.
            assert!(!text.contains("code.exe"));
        }
    }
    let wide = render(&mut demo_app(160, 45), 160, 45);
    assert!(wide.contains("● 3 changed ↑1") && wide.contains("✓ clean") && wide.contains("● 1 changed ↓2"), "{wide}");
    // The list is short: below it the selected project's card (commits + changed files).
    assert!(wide.contains("RECENT COMMITS") && wide.contains("9f8e7d6 fix: hover buttons"), "{wide}");
    assert!(wide.contains("M src/ui/bridge.rs") && wide.contains("? tests/new.rs"), "{wide}");
    // With room to spare the System CPU graph grows (at least 4 rows of braille).
    let braille_rows = wide.lines().filter(|l| l.chars().any(|c| ('\u{2801}'..='\u{28ff}').contains(&c))).count();
    assert!(braille_rows >= 5, "{wide}");
    // No room for the card = not shown; a dirty project with no file list still does not say "clean".
    let small = render(&mut demo_app(56, 18), 56, 18);
    assert!(!small.contains("RECENT COMMITS"), "{small}");
    let mut app = demo_app(160, 45);
    app.bridge.proj_sel = app.visible_projects().iter().position(|i| app.projects[*i].name == "Noble").unwrap();
    let text = render(&mut app, 160, 45);
    assert!(text.contains("+54 more") && !text.contains("working tree clean"), "{text}");
    // Files that do not fit spread across columns, the rest become "+N more"; no overflow at any size.
    let idx = app.visible_projects()[app.bridge.proj_sel];
    if let Some(g) = app.projects[idx].git.as_mut() {
        g.changes = (0..40).map(|i| (" M".to_string(), format!("src/module_{i}.rs"))).collect();
    }
    let text = render(&mut app, 160, 45);
    save("bridge-card-many-160x45", &text);
    assert!(text.contains("src/module_0.rs") && text.contains(" more"), "{text}");
    for (w, h) in SIZES {
        render(&mut app, w, h);
    }
    app.bridge.proj_sel = 1;
    let text = render(&mut app, 160, 45);
    assert!(text.contains("✓ working tree clean"), "{text}");
    // Screen overflows: no panic even at very small sizes.
    for (w, h) in [(1, 1), (5, 3), (20, 4), (200, 3), (3, 60)] {
        let mut app = demo_app(w, h);
        render(&mut app, w, h);
    }
}

#[test]
fn bridge_keyboard_flow() {
    let mut app = demo_app(120, 34);
    let key = |app: &mut App, c: KeyCode| app.on_key(KeyEvent::new(c, KeyModifiers::NONE));
    key(&mut app, KeyCode::Down);
    assert_eq!(app.bridge.proj_sel, 1);
    key(&mut app, KeyCode::Char('/'));
    for c in "dot".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    assert_eq!(app.visible_projects().len(), 1);
    assert_eq!(app.selected_project().unwrap().name, "dotfiles");
    save("bridge-filter-120x34", &render(&mut app, 120, 34));
    // AltGr (Ctrl+Alt on Windows) symbols are typed as text, not dropped as shortcuts. Elsewhere Ctrl+Alt is a
    // chord, which the filter does not take as text.
    let altgr = KeyModifiers::CONTROL | KeyModifiers::ALT;
    for c in ['\\', '@'] {
        app.on_key(KeyEvent::new(KeyCode::Char(c), altgr));
    }
    assert!(app.bridge.filtering);
    assert_eq!(app.bridge.filter, if cfg!(windows) { "dot\\@" } else { "dot" });
    key(&mut app, KeyCode::Esc);
    assert!(app.bridge.filter.is_empty());
    // Prefix + unknown key: a warning, no crash.
    app.on_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
    assert!(app.prefix_armed);
    let text = render(&mut app, 120, 34);
    save("bridge-prefix-120x34", &text);
    // Terminal-only hints (split, zoom) are not shown on Home.
    let bar = text.lines().last().unwrap_or_default();
    assert!(bar.contains("new tab") && bar.contains("commands"), "{bar}");
    assert!(!bar.contains("split") && !bar.contains("zoom"), "{bar}");
    key(&mut app, KeyCode::Char('y'));
    assert!(!app.prefix_armed);
    // Theme cycling.
    let before = app.theme.name;
    app.run(Action::CycleTheme);
    assert_ne!(before, app.theme.name);
    for t in noble::theme::theme_names() {
        app.set_theme(t);
        save(&format!("theme-{t}-110x30"), &render(&mut app, 110, 30));
    }
}

/// Launcher: the command runs in a new tab in the selected directory, the shell stays open.
#[test]
fn launcher_runs_command_in_directory() {
    let mut app = demo_app(110, 30);
    let probe = if cfg!(windows) { "cmd /c echo LAUNCH_PROBE_OK" } else { "echo LAUNCH_PROBE_OK" };
    app.launchers = vec![(
        noble::config::Launcher { key: "z".into(), name: "probe".into(), command: probe.into(), show: true },
        true,
    )];
    app.launch(0, Some(std::env::temp_dir()));
    assert_eq!(app.tabs.len(), 1);
    assert!(app.tab_title(0).ends_with("· probe"), "{}", app.tab_title(0));
    let id = app.tabs[0].focus;
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    loop {
        app.pump();
        let text = app.panes[&id].parser().screen().contents();
        if text.lines().any(|l| l.trim() == "LAUNCH_PROBE_OK") {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "launcher output never arrived:\n{text}");
        std::thread::sleep(Duration::from_millis(100));
    }
    save("launcher-110x30", &render(&mut app, 110, 30));
    // The shell is still open after the command ends (the pane did not close).
    std::thread::sleep(Duration::from_millis(500));
    app.pump();
    assert_eq!(app.pane_count(), 1);
    app.run(Action::CloseTab);
}

/// Home's project card: the selected project's pull request, its CI and its listening ports sit on the
/// card's spacer row and are clickable (hit targets only: a click would open a browser). Changing the
/// checks changes the CI part; a small terminal moves the same parts to the footer summary, and a
/// tiny one drops them without overflow.
#[test]
fn project_card_shows_pull_request_and_ports() {
    use noble::app::{Hit, PrEntry};
    let mut app = demo_app(160, 45);
    let project = app.selected_project().expect("a selected project").clone();
    let pr = |checks: Checks| PrInfo {
        number: 42,
        title: "Show pull requests and ports on the project card".into(),
        state: PrState::Open,
        url: "https://github.com/MertSoylu/noble/pull/42".into(),
        branch: project.branch.clone().unwrap_or_default(),
        checks,
    };
    let answer = |app: &mut App, info: Option<PrInfo>| {
        let (asked, branch) = (project.branch.clone().unwrap_or_default(), project.branch.clone());
        app.prs
            .insert(project.path.clone(), PrEntry { asked, branch, confirmed: false, info, fetched: Instant::now() });
    };
    answer(&mut app, Some(pr(Checks { passed: 12, failed: 0, pending: 0 })));
    app.ports.insert(project.path.clone(), vec![3000, 5173]);

    let text = render(&mut app, 160, 45);
    save("home-project-live-160x45", &text);
    assert!(text.contains("PR #42 open · ✓ CI 12/12"), "{text}");
    assert!(text.contains("⇄ :3000 :5173"), "{text}");
    assert!(find_hit(&app, |h| *h == Hit::ProjectPr).is_some(), "PR hit");
    assert!(find_hit(&app, |h| *h == Hit::Port(3000)).is_some(), "port hit");
    assert!(find_hit(&app, |h| *h == Hit::Port(5173)).is_some(), "second port hit");

    answer(&mut app, Some(pr(Checks { passed: 10, failed: 2, pending: 0 })));
    assert!(render(&mut app, 160, 45).contains("✗ CI 2 failing"));
    answer(&mut app, Some(pr(Checks { passed: 9, failed: 0, pending: 3 })));
    assert!(render(&mut app, 160, 45).contains("● CI 3 running"));
    // A pull request answer for another branch is not shown.
    app.prs.get_mut(&project.path).unwrap().branch = Some("old-branch".into());
    assert!(!render(&mut app, 160, 45).contains("PR #42"));
    answer(&mut app, None);
    let text = render(&mut app, 160, 45);
    assert!(text.contains("⇄ :3000 :5173") && !text.contains("PR #42"), "{text}");

    // 80x24: the card may be shown or hidden; either way the PR and the port are on screen and clickable.
    answer(&mut app, Some(pr(Checks { passed: 12, failed: 0, pending: 0 })));
    for size in [(80, 24), (40, 12)] {
        let text = render(&mut app, size.0, size.1);
        save(&format!("home-project-live-{}x{}", size.0, size.1), &text);
        assert!(text.lines().all(|l| l.chars().count() <= size.0 as usize), "overflow at {size:?}");
    }
    let text = render(&mut app, 80, 24);
    assert!(text.contains("PR #42") && text.contains(":3000"), "{text}");
    assert!(find_hit(&app, |h| *h == Hit::ProjectPr).is_some());
    assert!(find_hit(&app, |h| *h == Hit::Port(3000)).is_some());
}

/// Without the card (a narrow window) the Home footer carries the pull request and the ports: each is
/// drawn whole or left out, never cut to a clickable stub such as `PR #4…`, at any width.
#[test]
fn footer_pull_request_is_drawn_whole_or_not_at_all() {
    use noble::app::{Hit, PrEntry};
    let mut app = demo_app(110, 30);
    let project = app.selected_project().expect("a selected project").clone();
    let info = PrInfo {
        number: 42,
        title: "Show pull requests and ports on the project card".into(),
        state: PrState::Open,
        url: "https://github.com/MertSoylu/noble/pull/42".into(),
        branch: project.branch.clone().unwrap_or_default(),
        checks: Checks { passed: 12, failed: 0, pending: 0 },
    };
    let (asked, branch) = (project.branch.clone().unwrap_or_default(), project.branch.clone());
    app.prs.insert(
        project.path.clone(),
        PrEntry { asked, branch, confirmed: false, info: Some(info), fetched: Instant::now() },
    );
    app.ports.insert(project.path.clone(), vec![3000, 5173]);
    let mut footer_pr = false;
    for w in 24..=110u16 {
        let text = render(&mut app, w, 24);
        assert!(text.lines().all(|l| l.chars().count() <= w as usize), "overflow at {w}:\n{text}");
        for (at, _) in text.match_indices("PR #") {
            // The card's row says `PR #42 open`; the footer `PR #42 ✓`. Anything else is a cut part.
            let whole = text[at..].starts_with("PR #42 open") || text[at..].starts_with("PR #42 ✓");
            assert!(whole, "a cut pull request at {w} columns:\n{text}");
        }
        footer_pr |= text.contains("PR #42 ✓");
        if text.contains("PR #42 ✓") {
            assert!(find_hit(&app, |h| *h == Hit::ProjectPr).is_some(), "footer PR is clickable at {w}");
        }
    }
    assert!(footer_pr, "the footer never showed the pull request");
}

/// A launcher that is not installed stays hidden and does nothing on Home; an
/// installed one can be hidden from Settings and given a different shortcut.
#[test]
fn launchers_only_installed_and_configurable() {
    use noble::app::{Hit, Overlay, SettingItem, SettingKey};
    use noble::config::Launcher;
    let mut app = demo_app(110, 30);
    let present = if cfg!(windows) { "cmd" } else { "sh" };
    let mut cfg = app.cfg.clone();
    cfg.launchers = vec![
        Launcher { key: "c".into(), name: "claude".into(), command: present.into(), show: true },
        Launcher { key: "x".into(), name: "codex".into(), command: "noble-missing-tool-xyz".into(), show: true },
    ];
    app.apply_config(cfg);
    let text = render(&mut app, 110, 30);
    save("bridge-launchers-110x30", &text);
    assert!(text.contains("c Claude") && !text.contains("x Codex"), "{text}");
    assert!(find_hit(&app, |h| *h == Hit::Launcher(1)).is_none());
    // The key of a missing launcher opens nothing.
    app.on_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
    assert_eq!(app.tabs.len(), 0);

    // Settings: a single row ("1 of 1 shown"), settings in a popup.
    let items = app.settings_items();
    let ql = items.iter().position(|i| *i == SettingItem::Setting(SettingKey::QuickLaunch)).unwrap();
    app.run(Action::Settings);
    app.settings_sel = ql;
    let text = render(&mut app, 110, 30);
    assert!(text.contains("Quick launch") && text.contains("1 of 1 shown"), "{text}");
    let row = find_hit(&app, |h| *h == Hit::Setting(ql)).expect("quick launch row");
    click(&mut app, row.x + 3, row.y);
    assert!(matches!(app.overlay, Some(Overlay::Launchers { .. })));
    let text = render(&mut app, 110, 30);
    save("settings-launchers-110x30", &text);
    // Only the installed one is listed.
    assert!(text.contains("QUICK LAUNCH") && text.contains("Claude") && !text.contains("Codex"), "{text}");
    assert!(find_hit(&app, |h| *h == Hit::LaunchShow(1)).is_none());
    // Shortcut: "x" is skipped because another launcher already has it.
    app.on_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
    assert_eq!(app.cfg.launchers[0].key, "l");
    app.on_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
    assert_eq!(app.cfg.launchers[0].key, "c");
    // Clicking the key chip changes it too; the window stays open.
    render(&mut app, 110, 30);
    let chip = find_hit(&app, |h| *h == Hit::LaunchKey(0)).expect("key chip");
    click(&mut app, chip.x + 1, chip.y);
    assert_eq!(app.cfg.launchers[0].key, "l");
    assert!(app.overlay.is_some());
    // Clicking the row hides it.
    render(&mut app, 110, 30);
    let row = find_hit(&app, |h| *h == Hit::LaunchShow(0)).expect("launcher row");
    click(&mut app, row.x + 3, row.y);
    assert!(!app.cfg.launchers[0].show);
    for (w, h) in SIZES {
        render(&mut app, w, h);
    }
    app.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(app.overlay.is_none());
    app.run(Action::Bridge);
    let text = render(&mut app, 110, 30);
    assert!(!text.contains("l Claude") && !text.contains("c Claude"), "{text}");
    // A provider that is not installed has no setting.
    app.ai_installed = vec!["claude"];
    let items = app.settings_items();
    assert!(items.contains(&SettingItem::Setting(SettingKey::Claude)));
    assert!(!items.contains(&SettingItem::Setting(SettingKey::Codex)));
    app.run(Action::Settings);
    let text = render(&mut app, 110, 60);
    assert!(text.contains("Claude Code") && !text.contains("OpenCode Go"), "{text}");
    for (w, h) in SIZES {
        render(&mut app, w, h);
    }
}

/// Home: an open AI session shows on the project, the usage history is drawn as a graph.
#[test]
fn bridge_shows_agent_sessions_and_usage_graph() {
    let mut app = demo_app(160, 45);
    let now = noble::util::unix_now();
    app.usage_history = noble::store::UsageHistory::memory();
    for i in 0..30 {
        let key = noble::store::UsageHistory::key("claude", "5H");
        app.usage_history.record(&key, now - 23 * 3600 + i * 2700, (i * 3 % 100) as u8);
    }
    let dir = std::env::temp_dir();
    let mut projects = app.projects.clone();
    projects.push(Project {
        name: "agentdemo".into(),
        path: dir.clone(),
        branch: Some("main".into()),
        last_active: Some(SystemTime::now()),
        git: None,
        repo: true,
        tasks: Vec::new(),
        claude: None,
    });
    app.handle(AppEvent::Projects(projects));
    let probe = if cfg!(windows) { "cmd /c echo claude-probe" } else { "echo claude-probe" };
    app.launchers = vec![(
        noble::config::Launcher { key: "z".into(), name: "claude".into(), command: probe.into(), show: true },
        true,
    )];
    app.launch(0, Some(dir.clone()));
    assert_eq!(app.agent_sessions(&dir), vec![("claude", noble::app::AgentState::Running)]);
    app.run(Action::Bridge);
    app.on_key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE));
    for c in "agentdemo".chars() {
        app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    let text = render(&mut app, 160, 45);
    save("bridge-agents-160x45", &text);
    assert!(text.contains("claude running"), "{text}");
    // The same mark as its tab and pane title: ○ for an agent known by name only.
    assert!(text.contains("agentdemo ○") && text.contains("○ claude"), "{text}");
    assert!(!text.contains("24h"), "{text}");
    for (w, h) in SIZES {
        render(&mut app, w, h);
    }
    app.tabs.clear();
    app.panes.clear();
}

/// Warns once when a quota threshold is crossed; never again for the same window.
#[test]
fn quota_warning_fires_once() {
    let mut app = demo_app(110, 30);
    app.toasts.clear();
    let state = |used: u8| ProviderState {
        id: "claude",
        name: "Claude Code",
        login_hint: "claude",
        presence: Presence::Ready,
        status: Status::Ok,
        usage: Some(Usage {
            windows: vec![Window { label: "5H".into(), used, resets_at: Some(4_000_000_000) }],
            plan: None,
            note: None,
        }),
        fetched_at: Some(noble::util::unix_now()),
    };
    app.handle(AppEvent::Ai(Box::new(state(50))));
    assert!(app.toasts.is_empty());
    app.handle(AppEvent::Ai(Box::new(state(93))));
    assert_eq!(app.toasts.len(), 1);
    assert!(app.toasts[0].text.contains("Claude Code 5h usage at 93%"), "{}", app.toasts[0].text);
    app.toasts.clear();
    app.handle(AppEvent::Ai(Box::new(state(95))));
    assert!(app.toasts.is_empty());
}

/// Home's AI panel forecasts the 5-hour and the weekly window that would fill before they reset: when on the clock,
/// in how long, and the reset; the line shortens with the panel and the panel's height follows the line count.
#[test]
fn pace_forecast_lines_on_home() {
    let mut app = demo_app(160, 45);
    let now = noble::util::unix_now();
    let state = |week: Option<u8>| ProviderState {
        id: "claude",
        name: "Claude Code",
        login_hint: "claude",
        presence: Presence::Ready,
        status: Status::Ok,
        usage: Some(Usage {
            windows: [("5H", 70, now + 4 * 3600)]
                .into_iter()
                .chain(week.map(|u| ("WEEK", u, now + 6 * 86_400)))
                .map(|(label, used, reset)| Window { label: label.into(), used, resets_at: Some(reset) })
                .collect(),
            plan: None,
            note: None,
        }),
        fetched_at: Some(now),
    };
    // 5h: 20% in the last hour, 30% left: full in 1h30m, the window resets in 4h. Week: 1% an hour over a day,
    // 46% left: full in 1d21h (the first sample is a few seconds short of a day), the week resets in 6 days.
    app.usage_history.series.clear(); // the demo's own samples are newer than these
    app.usage_history.record("claude/5H", now - 3600, 50);
    app.usage_history.record("claude/WEEK", now - 24 * 3600 + 5, 30);
    app.handle(AppEvent::Ai(Box::new(state(None))));
    let text = render(&mut app, 160, 45);
    save("bridge-pace-forecast-5h-160x45", &text);
    let line = text.lines().find(|l| l.contains("▲ 5h full ~")).unwrap_or_else(|| panic!("{text}"));
    // The reset four hours ahead is "HH:MM" today; from about 20:00 local time it is tomorrow, "Fri 01:04", and that
    // longer shape does not fit the panel, so the line drops the reset (as `pace::line` shortens any line).
    let reset = noble::pace::clock(now + 4 * 3600, now, &jiff::tz::TimeZone::system());
    if reset.len() == 5 {
        assert!(line.contains(&format!("(in 1h30m) · resets {reset}")), "{line}");
    } else {
        assert!(line.contains("(in 1h30m)"), "{line}");
    }
    assert!(!text.contains("▲ week"), "no weekly window yet");

    app.handle(AppEvent::Ai(Box::new(state(Some(54)))));
    let text = render(&mut app, 160, 45);
    save("bridge-pace-forecast-week-160x45", &text);
    let week = text.lines().find(|l| l.contains("▲ week full ~")).unwrap_or_else(|| panic!("{text}"));
    assert!(week.contains("(in 1d21h)"), "{week}");
    assert_eq!(text.lines().filter(|l| l.contains("▲")).count(), 2, "{text}");

    // Narrower panels drop the reset, then the duration; every size is drawn (the dumps are reviewed for overflow).
    let mut seen = Vec::new();
    for (w, h) in SIZES {
        let text = render(&mut app, w, h);
        save(&format!("bridge-pace-forecast-{w}x{h}"), &text);
        seen.extend(text.lines().filter(|l| l.contains("▲ 5h")).map(|l| l.trim().to_string()));
    }
    assert!(seen.iter().any(|l| !l.contains("resets")), "a size shortens the line: {seen:?}");
}

/// A full quota marks its launcher on Home with ⚠, and launching it says when it resets. A window past `warn_at`
/// shows in the agent pane's title ("⚠ 5h 92%"); when such a window resets, NOBLE says so at its reset time.
#[test]
fn quota_warnings_on_launcher_pane_and_reset() {
    use noble::app::View;
    use noble::hooks::HookRecord;
    let mut app = demo_app(160, 45);
    let claude =
        noble::config::Launcher { key: "c".into(), name: "claude".into(), command: "echo claude".into(), show: true };
    app.launchers = vec![(claude, true)];
    let now = noble::util::unix_now();
    let state = |id: &'static str, name: &'static str, used: u8, resets_at: i64| ProviderState {
        id,
        name,
        login_hint: "login",
        presence: Presence::Ready,
        status: Status::Ok,
        usage: Some(Usage {
            windows: vec![Window { label: "5H".into(), used, resets_at: Some(resets_at) }],
            plan: None,
            note: None,
        }),
        fetched_at: Some(now),
    };
    // Full: the chip is marked. Launching it says when the quota resets (1h12m, a few seconds of slack).
    app.handle(AppEvent::Ai(Box::new(state("claude", "Claude Code", 100, now + 4350))));
    let text = render(&mut app, 160, 45);
    save("bridge-quota-full-160x45", &text);
    assert!(text.contains("Claude ⚠"), "{text}");
    // Narrow sizes: the chip is reviewed for overflow in these dumps.
    for (w, h) in [(80, 24), (40, 14)] {
        save(&format!("bridge-quota-full-{w}x{h}"), &render(&mut app, w, h));
    }
    app.toasts.clear();
    app.launch(0, Some(std::env::temp_dir()));
    let texts: Vec<&str> = app.toasts.iter().map(|t| t.text.as_str()).collect();
    assert!(texts.contains(&"Claude Code 5h quota is full · resets in 1h12m"), "{texts:?}");

    // 92%: the chip is not full any more, and the agent's pane title names the window.
    app.handle(AppEvent::Ai(Box::new(state("claude", "Claude Code", 92, now + 3600))));
    assert!(!render(&mut app, 160, 45).contains("Claude ⚠"));
    app.new_tab(std::env::temp_dir(), None, Some("agent".into()));
    let pane = app.tabs.last().expect("agent tab").focus;
    let record =
        HookRecord { event: "prompt".into(), message: None, ts: now, agent: None, session: None, subagents: 0 };
    app.apply_hook_records([(pane, record)].into());
    app.view = View::Term(app.tabs.len() - 1);
    let text = render(&mut app, 160, 45);
    save("pane-quota-warning-160x45", &text);
    assert!(text.contains("claude") && text.contains("⚠ 5h 92%"), "{text}");
    // A narrow pane: the full title drops the window when it does not fit, and the dump shows it.
    save("pane-quota-warning-60x20", &render(&mut app, 60, 20));

    // A window past `warn_at` that resets: the notice comes at its reset time (the tick checks it).
    app.toasts.clear();
    let soon = noble::util::unix_now() + 2;
    app.handle(AppEvent::Ai(Box::new(state("codex", "Codex", 93, soon))));
    assert!(app.toasts.iter().any(|t| t.text.starts_with("Codex 5h usage at 93%")), "{:?}", app.toasts.len());
    app.toasts.clear();
    std::thread::sleep(Duration::from_millis(2100));
    app.tick();
    let texts: Vec<&str> = app.toasts.iter().map(|t| t.text.as_str()).collect();
    assert!(texts.contains(&"Codex 5h quota reset"), "{texts:?}");
}

/// Adding a project folder: a prompt opens, an invalid path is rejected and a
/// valid one joins the list along with the default roots.
#[test]
fn add_project_folder_flow() {
    use noble::app::Overlay;
    let mut app = demo_app(110, 30);
    app.on_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));
    assert!(matches!(app.overlay, Some(Overlay::Prompt(_))));
    save("add-folder-110x30", &render(&mut app, 110, 30));
    app.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    app.add_project_root("Z:/definitely/not/here");
    assert!(app.cfg.projects.roots.is_empty());
    let dir = std::env::temp_dir();
    app.add_project_root(&dir.display().to_string());
    assert!(app.cfg.projects.roots.iter().any(|r| std::path::Path::new(r) == dir.as_path()));
    let defaults = noble::projects::default_roots().len();
    assert_eq!(app.cfg.projects.roots.len(), defaults + 1);
    // The same folder is not added twice.
    app.add_project_root(&dir.display().to_string());
    assert_eq!(app.cfg.projects.roots.len(), defaults + 1);
}

/// With no project yet, Home says how to add one (`a`) and its only button adds one: a click runs what the `a` key
/// runs (the add dialog). Nothing else is drawn on the action bar: the launchers and "Open" have no project to act on.
#[test]
fn empty_home_says_how_to_add_a_project() {
    use noble::app::{Hit, Overlay};
    let mut app = demo_app(110, 30);
    app.projects.clear();
    app.projects_loaded = true;
    let text = render(&mut app, 110, 30);
    save("bridge-empty-110x30", &text);
    assert!(
        text.contains("No git repositories found.") && text.contains("Press a to add a project or folder"),
        "{text}"
    );
    assert!(!text.contains(" A "), "no `A` hint left: {text}");
    assert!(!text.contains("press a"), "the second line is capitalized: {text}");
    assert!(text.contains("Add project"), "{text}");
    assert!(!text.contains("Open") && !text.contains("Folder"), "no action buttons without a project: {text}");
    assert!(find_hit(&app, |h| *h == Hit::OpenSelected).is_none());
    assert!(find_hit(&app, |h| matches!(h, Hit::Launcher(_))).is_none());
    let button = find_hit(&app, |h| *h == Hit::AddProject).expect("the add project button");
    assert_eq!(cells_text(&render_cells(&mut app, 110, 30), button), " a Add project ", "{text}");
    // The button runs what the `a` key runs: the add dialog opens.
    click(&mut app, button.x + 1, button.y);
    assert!(matches!(app.overlay, Some(Overlay::Prompt(_))), "the add dialog opens");
    app.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    for (w, h) in [(60, 12), (30, 8)] {
        let text = render(&mut app, w, h);
        save(&format!("bridge-empty-{w}x{h}"), &text);
        assert!(text.lines().all(|l| l.chars().count() <= w as usize), "overflow at {w}x{h}:\n{text}");
    }
}

/// Auto mode (`a`) decides on Enter: a git repository or a folder with no repository inside is
/// added as a project, a folder with a repository two levels down is scanned.
#[test]
fn auto_add_decides_between_project_and_scan() {
    use noble::app::AddMode;
    let base = std::env::temp_dir().join(format!("noble-auto-add-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (repo, group, notes) = (base.join("repo"), base.join("group"), base.join("notes"));
    std::fs::create_dir_all(repo.join(".git")).unwrap();
    std::fs::create_dir_all(group.join("inner").join(".git")).unwrap();
    std::fs::create_dir_all(&notes).unwrap();
    let mut app = demo_app(110, 30);
    let defaults = noble::projects::default_roots().len();
    app.add_by_mode(AddMode::Auto, &repo.display().to_string());
    // Even the git check runs on the helper thread now (a stalled share must not freeze the UI).
    pump_until(&mut app, "repo answer", |a| a.toasts.iter().any(|t| t.text == "added project repo"));
    assert!(
        app.toasts.iter().any(|t| t.text == "added project repo"),
        "{:?}",
        app.toasts.iter().map(|t| &t.text).collect::<Vec<_>>()
    );
    assert!(app.cfg.projects.roots.is_empty(), "a repository is not a scan root");
    // The folder walk answers on a helper thread: the toast comes once it is pumped.
    app.add_by_mode(AddMode::Auto, &group.display().to_string());
    pump_until(&mut app, "scan answer", |a| a.toasts.iter().any(|t| t.text.starts_with("scanning ")));
    assert!(app.toasts.iter().any(|t| t.text.starts_with("scanning ") && t.text.ends_with("group for projects")));
    assert_eq!(app.cfg.projects.roots.len(), defaults + 1, "the folder is a scan root");
    app.add_by_mode(AddMode::Auto, &notes.display().to_string());
    pump_until(&mut app, "notes answer", |a| a.toasts.iter().any(|t| t.text == "added project notes"));
    assert!(app.toasts.iter().any(|t| t.text == "added project notes"));
    assert!(app.projects.iter().any(|p| p.path == notes && !p.repo), "a folder with no repository is a plain project");
    // Folder mode scans even a folder that holds no repository yet.
    app.add_by_mode(AddMode::Folder, &notes.display().to_string());
    assert_eq!(app.cfg.projects.roots.len(), defaults + 2);
    // Project mode (the prompt's forced mode) adds a folder as a project even when it only holds repositories.
    app.add_by_mode(AddMode::Project, &group.display().to_string());
    assert!(app.projects.iter().any(|p| p.path == group && !p.repo));
    let _ = std::fs::remove_dir_all(&base);
}

/// A folder whose repository check does not answer in time is added as a project, not scanned.
#[test]
fn auto_add_treats_a_silent_folder_as_a_project() {
    use noble::app::AddMode;
    let base = std::env::temp_dir().join(format!("noble-auto-add-slow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let folder = base.join("share");
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = demo_app(110, 30);
    app.repo_probe = |_, _| {
        std::thread::sleep(std::time::Duration::from_secs(4));
        true
    };
    let started = std::time::Instant::now();
    app.add_by_mode(AddMode::Auto, &folder.display().to_string());
    assert!(started.elapsed() < std::time::Duration::from_secs(1), "the prompt does not wait for the check");
    pump_until(&mut app, "share answer", |a| a.toasts.iter().any(|t| t.text == "added project share"));
    assert!(
        app.toasts.iter().any(|t| t.text == "added project share"),
        "{:?}",
        app.toasts.iter().map(|t| &t.text).collect::<Vec<_>>()
    );
    assert!(app.cfg.projects.roots.is_empty(), "not scanned");
    let _ = std::fs::remove_dir_all(&base);
}

/// The project list's name column keeps only what the names need: the long git status and the whole branch name get
/// the rest, so neither is cut while the name column has room to spare.
#[test]
fn project_columns_follow_their_content() {
    let mut app = demo_app(160, 45);
    for (w, h) in [(160, 45), (110, 30)] {
        let text = render(&mut app, w, h);
        assert!(text.contains("feature/auth-refresh") && text.contains("✓ clean"), "{w}x{h}:\n{text}");
    }
}

/// Cached quota numbers ("~") carry the error that kept them and their age on the provider's name row, so the error
/// does not read as a row of its own; fresh ones carry neither.
#[test]
fn stale_quota_shows_its_age() {
    let mut app = demo_app(160, 45);
    let text = render(&mut app, 160, 45);
    assert!(text.contains("Codex · offline · 1h ago"), "{text}");
    assert!(!text.lines().any(|l| l.trim_matches(|c: char| c == '│' || c.is_whitespace()) == "offline"), "{text}");
    assert!(text.contains("~18%") && !text.contains("from 1h ago"), "{text}");
    assert!(!text.contains("Claude Code ~"), "{text}");
    for (w, h) in SIZES {
        render(&mut app, w, h);
    }
}

/// Project row: quick actions on hover; a pinned project moves to the top.
#[test]
fn project_row_actions_and_pins() {
    use crossterm::event::{MouseButton, MouseEventKind};
    use noble::app::{Hit, Overlay, ProjectAct};
    let mut app = demo_app(110, 30);
    render(&mut app, 110, 30);
    let row = find_hit(&app, |h| *h == Hit::Project(3)).unwrap();
    mouse(&mut app, MouseEventKind::Moved, row.x + 5, row.y);
    let text = render(&mut app, 110, 30);
    save("project-hover-110x30", &text);
    assert!(text.contains(" ☆  ⋯ ") && !text.contains(" code ") && !text.contains(" pull "), "{text}");
    let pin = find_hit(&app, |h| *h == Hit::ProjectAct(3, ProjectAct::Pin)).expect("pin button");
    let name = app.projects[app.visible_projects()[3]].name.clone();
    click(&mut app, pin.x + 1, pin.y);
    assert_eq!(app.projects[0].name, name, "pinned project moves to the top");
    assert_eq!(app.selected_project().unwrap().name, name, "selection follows");
    let text = render(&mut app, 110, 30);
    assert!(text.contains(&format!("★ {name}")), "{text}");
    // Right-click project menu.
    let first = find_hit(&app, |h| *h == Hit::Project(0)).unwrap();
    mouse(&mut app, MouseEventKind::Down(MouseButton::Right), first.x + 4, first.y);
    let text = render(&mut app, 110, 30);
    save("menu-project-110x30", &text);
    assert!(matches!(app.overlay, Some(Overlay::Menu(_))) && text.contains("Unpin"), "{text}");
}

/// Project row from the keyboard: the selected row shows ★ ⋯ without the mouse, → focuses
/// them, ⏎ pins the project or opens its menu, any other key leaves them.
#[test]
fn project_actions_from_keyboard() {
    use noble::app::{Overlay, ProjectAct};
    let mut app = demo_app(110, 30);
    let key = |app: &mut App, c: KeyCode| app.on_key(KeyEvent::new(c, KeyModifiers::NONE));
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Down);
    let text = render(&mut app, 110, 30);
    assert!(text.contains(" ☆  ⋯ "), "buttons visible on the selected row without hover: {text}");
    let name = app.selected_project().unwrap().name.clone();
    key(&mut app, KeyCode::Right);
    assert_eq!(app.bridge.proj_act, Some(ProjectAct::Pin));
    save("project-keys-110x30", &render(&mut app, 110, 30));
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.projects[0].name, name, "pinned project moves to the top");
    assert_eq!(app.selected_project().unwrap().name, name, "selection follows");
    assert_eq!(app.bridge.proj_act, Some(ProjectAct::Pin), "focus stays on the star");
    assert!(app.tabs.is_empty(), "⏎ on the star does not open a terminal");
    // ⏎ again unpins.
    key(&mut app, KeyCode::Enter);
    assert!(!app.ui_state.is_pinned(&app.selected_project().unwrap().path));
    // → ⋯ ⏎ opens the project menu; ← goes back; esc leaves the buttons.
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Left);
    assert_eq!(app.bridge.proj_act, Some(ProjectAct::Pin));
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.bridge.proj_act, None);
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Right);
    render(&mut app, 110, 30);
    key(&mut app, KeyCode::Enter);
    let text = render(&mut app, 110, 30);
    assert!(matches!(app.overlay, Some(Overlay::Menu(_))) && text.contains("Pin to top"), "{text}");
    // Moving the selection leaves the buttons.
    app.overlay = None;
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Down);
    assert_eq!(app.bridge.proj_act, None);
}

/// The project menu's rows: a right click on the first project, with `launchers` in the app.
fn open_first_project_menu(app: &mut App) -> Vec<noble::app::MenuItem> {
    use crossterm::event::{MouseButton, MouseEventKind};
    use noble::app::{Hit, Overlay};
    app.overlay = None;
    render(app, 110, 30);
    let first = find_hit(app, |h| *h == Hit::Project(0)).unwrap();
    mouse(app, MouseEventKind::Down(MouseButton::Right), first.x + 4, first.y);
    match &app.overlay {
        Some(Overlay::Menu(m)) => m.items.clone(),
        _ => panic!("project menu not open"),
    }
}

/// A quick launcher for the project menu tests: shown on Home, found on PATH (as the headless app is told).
fn quick_launcher(key: &str, name: &str, show: bool) -> (noble::config::Launcher, bool) {
    (noble::config::Launcher { key: key.into(), name: name.into(), command: name.into(), show }, true)
}

/// More than three quick launchers: the project menu gives one "Start agent ›" row, whose list opens where the menu
/// was (the same as the pane menu's launch list). The rules set apart the folder actions, Git pull and the pin, and
/// the removal is drawn in the critical color. Keys step over the items only.
#[test]
fn project_menu_groups_launchers_and_rules() {
    use noble::app::{Hit, MenuCmd, Overlay};
    let mut app = demo_app(110, 30);
    app.launchers = vec![
        quick_launcher("a", "alpha", true),
        quick_launcher("b", "beta", true),
        quick_launcher("g", "gamma", true),
        quick_launcher("d", "delta", true),
    ];
    let path = app.projects[0].path.clone();
    let items = open_first_project_menu(&mut app);
    let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Open terminal",
            "Start agent ›",
            "Open in VS Code",
            "Open folder",
            "Copy path",
            "Git pull",
            "Start agent duel…",
            "Pin to top",
            "Remove from list"
        ]
    );
    let seps: Vec<bool> = items.iter().map(|i| i.sep).collect();
    assert_eq!(seps, [false, false, true, false, false, true, false, true, false]);
    assert_eq!(items[1].cmd, MenuCmd::StartMenu(path.clone()));
    let dangers: Vec<&str> = items.iter().filter(|i| i.danger).map(|i| i.label.as_str()).collect();
    assert_eq!(dangers, ["Remove from list"]);
    let Some(Overlay::Menu(m)) = &app.overlay else { panic!("project menu not open") };
    let (menu_x, menu_y) = (m.x, m.y);

    // Every row is drawn where its hit is, and a rule sits above each item marked `sep` (never above the first).
    save("menu-project-groups-110x30", &render(&mut app, 110, 30));
    let buf = render_cells(&mut app, 110, 30);
    for (i, it) in items.iter().enumerate() {
        let row = find_hit(&app, |h| *h == Hit::MenuItem(i)).expect("item row");
        assert!(cells_text(&buf, row).contains(&it.label), "row {i} draws {}", it.label);
        if i > 0 {
            let above = &buf[(row.x, row.y - 1)];
            assert_eq!(above.symbol() == "─", it.sep, "rule above {}", it.label);
            if it.sep {
                assert_eq!(above.fg, app.theme.line, "the rule is in the line color");
            }
        }
    }
    let remove = find_hit(&app, |h| *h == Hit::MenuItem(8)).unwrap();
    assert_eq!(buf[(remove.x + 2, remove.y)].fg, app.theme.crit, "the removal is in the critical color");
    let copy = find_hit(&app, |h| *h == Hit::MenuItem(4)).unwrap();
    assert_ne!(buf[(copy.x + 2, copy.y)].fg, app.theme.crit, "a plain item keeps the text color");

    // Eight steps from the first item reach the last one (the rules are no steps), and one more wraps round.
    let key = |app: &mut App, c: KeyCode| app.on_key(KeyEvent::new(c, KeyModifiers::NONE));
    for _ in 0..8 {
        key(&mut app, KeyCode::Down);
    }
    let Some(Overlay::Menu(m)) = &app.overlay else { panic!("menu closed") };
    assert_eq!(m.selected, 8);
    key(&mut app, KeyCode::Down);
    let Some(Overlay::Menu(m)) = &app.overlay else { panic!("menu closed") };
    assert_eq!(m.selected, 0);

    // Clicking "Start agent ›" opens the four launchers, in the folder of the project, where the menu was.
    let start = find_hit(&app, |h| *h == Hit::MenuItem(1)).unwrap();
    click(&mut app, start.x + 1, start.y);
    let Some(Overlay::Menu(sub)) = &app.overlay else { panic!("start agent list not open") };
    assert_eq!(sub.title, "Start agent");
    assert_eq!((sub.x, sub.y), (menu_x, menu_y), "the list opens where the menu was");
    let rows: Vec<(&str, &str, MenuCmd)> =
        sub.items.iter().map(|i| (i.label.as_str(), i.hint.as_str(), i.cmd.clone())).collect();
    assert_eq!(
        rows,
        [
            ("alpha", "a", MenuCmd::Launch(0, path.clone())),
            ("beta", "b", MenuCmd::Launch(1, path.clone())),
            ("gamma", "g", MenuCmd::Launch(2, path.clone())),
            ("delta", "d", MenuCmd::Launch(3, path.clone())),
        ]
    );
    let text = render(&mut app, 110, 30);
    save("menu-start-agent-110x30", &text);
    assert!(text.contains("Start agent") && text.contains("alpha"), "{text}");
}

/// Up to three quick launchers stay inline in the project menu as "Start <name>" rows, the key as the hint; the
/// launchers that are hidden on Home do not count.
#[test]
fn project_menu_keeps_few_launchers_inline() {
    use noble::app::{Hit, MenuCmd};
    let mut app = demo_app(110, 30);
    app.launchers = vec![quick_launcher("c", "claude", true), quick_launcher("x", "codex", true)];
    app.launchers.push(quick_launcher("e", "opencode", false));
    app.launchers.push(quick_launcher("i", "copilot", false));
    let items = open_first_project_menu(&mut app);
    // (The agent duel row is no launcher: it has its own test.)
    let launchers = |items: &[noble::app::MenuItem]| -> Vec<(String, String)> {
        let plain = items.iter().filter(|i| !matches!(i.cmd, MenuCmd::StartDuel(_)));
        plain.filter(|i| i.label.starts_with("Start")).map(|i| (i.label.clone(), i.hint.clone())).collect()
    };
    assert_eq!(
        launchers(&items),
        [("Start claude".to_string(), "c".to_string()), ("Start codex".to_string(), "x".to_string())]
    );
    assert!(!items.iter().any(|i| i.label.contains("agent ›")), "no list row for two launchers");
    // Three shown is still inline (the list starts above three).
    app.launchers.push(quick_launcher("o", "pi", true));
    let items = open_first_project_menu(&mut app);
    assert_eq!(launchers(&items).len(), 3);
    assert!(!items.iter().any(|i| i.label.contains("agent ›")));
    // The menu's rows still hit their items.
    render(&mut app, 110, 30);
    assert!(find_hit(&app, |h| *h == Hit::MenuItem(items.len() - 1)).is_some());
}

/// Near the bottom edge the menu slides up and stays on the screen with its rules: every row is drawn, the
/// removal is the last inner row, and the frame closes below it.
#[test]
fn project_menu_near_the_bottom_fits_with_its_rules() {
    use noble::app::Hit;
    let mut app = demo_app(110, 30);
    app.launchers = (0..4).map(|i| quick_launcher(&format!("{i}"), &format!("agent{i}"), true)).collect();
    render(&mut app, 110, 30);
    let path = app.projects[0].path.clone();
    app.open_project_menu(path, 20, 28);
    let buf = render_cells(&mut app, 110, 30);
    let frame = find_hit(&app, |h| *h == Hit::Inert).expect("menu frame");
    assert!(frame.bottom() <= 30, "the frame stays on the screen: {frame:?}");
    let rules = (frame.y + 1..frame.bottom() - 1).filter(|&y| buf[(frame.x + 1, y)].symbol() == "─").count();
    assert_eq!(rules, 3, "one rule above each of the three groups' first items");
    for i in 0..9 {
        let row = find_hit(&app, |h| *h == Hit::MenuItem(i)).unwrap_or_else(|| panic!("row {i} is drawn"));
        assert!(row.y > frame.y && row.bottom() < frame.bottom(), "row {i} sits inside the frame");
    }
    let last = find_hit(&app, |h| *h == Hit::MenuItem(8)).unwrap();
    assert_eq!(last.y + 1, frame.bottom() - 1, "the removal is the last row, above the bottom border");
    for (w, h) in SIZES {
        save(&format!("menu-project-rules-{w}x{h}"), &render(&mut app, w, h));
    }
}

/// Removing a project from the ⋯ menu hides it for good (a rescan does not bring it back, a
/// pin goes with it); `A` adds any folder as a project — a plain folder too — and brings a
/// removed one back. The state stays in memory (`UiState::memory` in headless mode).
#[test]
fn remove_and_add_projects() {
    use noble::app::{Hit, Overlay};
    let base = std::env::temp_dir().join(format!("noble-add-remove-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let (demo, plain) = (base.join("demo"), base.join("plain notes"));
    std::fs::create_dir_all(&demo).unwrap();
    std::fs::create_dir_all(&plain).unwrap();
    let mut app = demo_app(110, 30);
    let key = |app: &mut App, c: KeyCode| app.on_key(KeyEvent::new(c, KeyModifiers::NONE));
    let mut scanned = app.projects.clone();
    scanned.push(Project {
        name: "demo".into(),
        path: demo.clone(),
        branch: Some("main".into()),
        last_active: Some(SystemTime::now()),
        git: None,
        repo: true,
        tasks: Vec::new(),
        claude: None,
    });
    app.handle(AppEvent::Projects(scanned.clone()));
    // Pin it, then remove it with → → ⏎ and the last menu item.
    app.toggle_pin(&demo);
    app.bridge.proj_sel = 0;
    assert_eq!(app.selected_project().unwrap().path, demo, "pinned projects come first");
    key(&mut app, KeyCode::Right);
    key(&mut app, KeyCode::Right);
    render(&mut app, 110, 30);
    key(&mut app, KeyCode::Enter);
    let text = render(&mut app, 110, 30);
    save("menu-project-remove-110x30", &text);
    let Some(Overlay::Menu(menu)) = &app.overlay else { panic!("menu: {text}") };
    let remove = menu.items.iter().position(|i| i.label == "Remove from list").expect("remove item");
    assert!(text.contains("Remove from list"), "{text}");
    let row = find_hit(&app, |h| *h == Hit::MenuItem(remove)).unwrap();
    click(&mut app, row.x + 1, row.y);
    // Removing asks first and names the project; nothing changes until Yes.
    let text = render(&mut app, 110, 30);
    assert!(text.contains("REMOVE PROJECT") && text.contains("“demo”") && text.contains("a on Home adds it back"));
    assert!(app.projects.iter().any(|p| p.path == demo), "still listed before the confirm");
    key(&mut app, KeyCode::Char('y'));
    assert!(app.overlay.is_none());
    assert!(!app.projects.iter().any(|p| p.path == demo), "gone from the list");
    assert!(!app.ui_state.is_pinned(&demo), "removing unpins");
    assert!(app.toasts.iter().any(|t| t.text.contains("removed demo from Projects")));
    // A rescan finds it again: it stays hidden.
    app.handle(AppEvent::Projects(scanned.clone()));
    assert!(!app.projects.iter().any(|p| p.path == demo), "hidden after a rescan");
    // `A` opens the add prompt in project mode; tab cycles auto, folder to scan and one project.
    key(&mut app, KeyCode::Char('A'));
    let text = render(&mut app, 110, 30);
    save("add-project-110x30", &text);
    assert!(text.contains("ADD PROJECT") && text.contains("● one project"), "{text}");
    key(&mut app, KeyCode::Tab);
    let text = render(&mut app, 110, 30);
    assert!(text.contains("ADD PROJECT OR FOLDER") && text.contains("● auto"), "{text}");
    key(&mut app, KeyCode::Tab);
    let text = render(&mut app, 110, 30);
    assert!(text.contains("ADD FOLDER TO SCAN") && text.contains("● folder to scan"), "{text}");
    let project_mode = find_hit(&app, |h| *h == Hit::PromptMode(noble::app::AddMode::Project)).expect("mode choice");
    click(&mut app, project_mode.x + 1, project_mode.y);
    let Some(Overlay::Prompt(p)) = &app.overlay else { panic!("prompt closed by the click") };
    assert_eq!(p.title, "ADD PROJECT");
    for size in [(60, 12), (30, 8)] {
        save(&format!("add-project-{}x{}", size.0, size.1), &render(&mut app, size.0, size.1));
    }
    assert_no_doubled_frame(&render(&mut app, 30, 8));
    // A plain folder (no git) is added and selected; a missing one is refused.
    for c in plain.display().to_string().chars() {
        app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    key(&mut app, KeyCode::Enter);
    let sel = app.selected_project().expect("added project selected");
    assert_eq!(sel.path, plain);
    assert!(!sel.repo && sel.git.is_none());
    let text = render(&mut app, 160, 45);
    save("project-plain-folder-160x45", &text);
    assert!(text.contains("plain notes") && text.contains("not a git repository"), "{text}");
    let before = app.projects.len();
    app.add_project(&base.join("gone").display().to_string());
    assert_eq!(app.projects.len(), before);
    assert!(app.toasts.iter().any(|t| t.text.starts_with("not a folder")));
    app.add_project(&plain.display().to_string());
    assert_eq!(app.projects.len(), before, "not listed twice");
    // A scan that started before the add returns without the folder: it stays listed.
    app.handle(AppEvent::Projects(scanned.clone()));
    assert!(app.projects.iter().any(|p| p.path == plain), "a stale scan keeps the hand-added folder");
    assert!(!app.projects.iter().any(|p| p.path == demo), "hidden ones stay hidden");
    // The scan thread merges added folders into every scan (simulated here).
    app.handle(AppEvent::Projects(app.ui_state.manual_projects().apply(scanned.clone())));
    assert!(app.projects.iter().any(|p| p.path == plain), "added folder survives a rescan");
    // Adding the removed project brings it back for good.
    app.add_project(&demo.display().to_string());
    app.handle(AppEvent::Projects(app.ui_state.manual_projects().apply(scanned)));
    assert!(app.projects.iter().any(|p| p.path == demo), "shown again");
    // The palette's remove acts on the selected project.
    let sel = app.selected_project().unwrap().path.clone();
    app.run(Action::RemoveProject);
    assert!(matches!(app.overlay, Some(Overlay::Confirm(_))), "the palette's remove asks first");
    key(&mut app, KeyCode::Char('y'));
    assert!(!app.projects.iter().any(|p| p.path == sel));
    let _ = std::fs::remove_dir_all(&base);
}

/// A warning row appears in the AI panel when the quota would fill before it resets.
#[test]
fn quota_pace_warning_line() {
    let mut app = demo_app(160, 45);
    let now = noble::util::unix_now();
    let key = noble::store::UsageHistory::key("claude", "5H");
    app.usage_history = noble::store::UsageHistory::memory();
    app.usage_history.record(&key, now - 40 * 60, 40);
    app.usage_history.record(&key, now, 71);
    let text = render(&mut app, 160, 45);
    save("bridge-pace-160x45", &text);
    assert!(text.contains("▲ 5h full ~"), "{text}");
    assert!(text.contains("(in 37m)"), "{text}");
    // The weekly window needs at least 3 hours of samples: an hour of fast use is no forecast yet.
    let week = noble::store::UsageHistory::key("codex", "WEEK");
    app.usage_history = noble::store::UsageHistory::memory();
    app.usage_history.record(&week, now - 3600, 80);
    app.usage_history.record(&week, now, 92);
    let text = render(&mut app, 160, 45);
    assert!(!text.contains("▲ week"), "{text}");
}

/// New release: a notice appears bottom right on the status bar's row, on every page and not only in a terminal,
/// and, once dismissed, is never shown again for the same version.
#[test]
fn update_notice_bottom_right() {
    let mut app = demo_app(120, 32);
    app.handle(AppEvent::Update(Ok(noble::update::current().into())));
    assert!(app.update_notice().is_none(), "same version must not be announced");
    app.handle(AppEvent::Update(Ok("99.0.0".into())));
    assert_eq!(app.update_notice(), Some("99.0.0"));
    let text = render(&mut app, 120, 32);
    save("update-notice-120x32", &text);
    // On Home the notice takes the status bar's row (H-1). The panels' bottom border (H-2) and the action buttons
    // (H-3) keep their cells: apart from that status row the screen is the same as without the notice.
    let row = text.lines().nth(31).unwrap();
    assert!(row.contains("NOBLE 99.0.0 is available") && row.trim_end().ends_with("update  ×"), "{text}");
    let border = text.lines().nth(30).unwrap();
    assert!(!border.contains("99.0.0") && !border.contains("update") && border.contains('╯'), "{text}");
    let buttons = text.lines().nth(29).unwrap();
    // "Open" is on the button row on every machine (the launcher chips depend on the CLIs installed).
    assert!(buttons.contains("⏎ Open") && !buttons.contains("99.0.0"), "{text}");
    app.cfg.general.check_updates = false;
    let plain = render(&mut app, 120, 32);
    app.cfg.general.check_updates = true;
    // Only the rows next to the notice are compared: the demo's quota countdowns follow the wall clock, so two renders
    // a second boundary apart can differ higher up.
    let (with, without): (Vec<&str>, Vec<&str>) = (text.lines().collect(), plain.lines().collect());
    assert!(with[27..31] == without[27..31], "the notice changes only the status bar row:\n{text}");
    render(&mut app, 120, 32);
    let hit = find_hit(&app, |h| *h == noble::app::Hit::Update).expect("update hit");
    assert_eq!((hit.y, hit.x + hit.width + 4), (31, 120));
    for (w, h) in [(160, 45), (80, 24), (40, 12), (30, 8)] {
        save(&format!("update-notice-{w}x{h}"), &render(&mut app, w, h));
    }
    // Not shown when the setting is off.
    app.cfg.general.check_updates = false;
    assert!(!render(&mut app, 120, 32).contains("99.0.0"));
    app.cfg.general.check_updates = true;

    // On a terminal tab the shell's last line stays clear: the notice sits in the status bar.
    app.new_tab(std::env::temp_dir(), None, Some("shell".into()));
    let text = render(&mut app, 120, 32);
    save("update-notice-terminal-120x32", &text);
    let last = text.lines().last().unwrap();
    assert!(last.contains("↑ 99.0.0") && !text.lines().nth(30).unwrap().contains("99.0.0"), "{text}");
    app.run(Action::CloseTab);

    render(&mut app, 120, 32);
    let close = find_hit(&app, |h| *h == noble::app::Hit::UpdateDismiss).expect("dismiss hit");
    click(&mut app, close.x, close.y);
    assert!(app.update_notice().is_none());
    assert!(!render(&mut app, 120, 32).contains("99.0.0"));
    app.handle(AppEvent::Update(Ok("99.0.0".into())));
    assert!(app.update_notice().is_none(), "dismissed version stays hidden");
    app.handle(AppEvent::Update(Ok("99.0.1".into())));
    assert_eq!(app.update_notice(), Some("99.0.1"));
}

/// Home, System and Settings all keep the notice on the status bar's row: the last content row above it (H-2) never
/// carries the notice's text, at a wide and a narrow size.
#[test]
fn update_notice_on_every_page() {
    let mut app = demo_app(120, 32);
    app.handle(AppEvent::Update(Ok("99.0.0".into())));
    for (w, h) in [(120, 32), (80, 24)] {
        for (page, action) in [("home", Action::Bridge), ("system", Action::System), ("settings", Action::Settings)] {
            app.run(action);
            let text = render(&mut app, w, h);
            save(&format!("update-notice-{page}-{w}x{h}"), &text);
            let (status, above) = (text.lines().last().unwrap(), text.lines().nth(h as usize - 2).unwrap());
            assert!(status.contains("NOBLE 99.0.0 is available"), "{page} {w}x{h}\n{text}");
            assert!(!above.contains("99.0.0"), "{page} {w}x{h}\n{text}");
        }
    }
}

/// The row of the first line of `text` that contains `needle`.
fn row_with(text: &str, needle: &str) -> usize {
    text.lines().position(|l| l.contains(needle)).unwrap_or_else(|| panic!("no {needle:?} on screen:\n{text}"))
}

/// A notification never shares a row with the update notice: the notice is on the status bar (H-1) and the
/// notifications stack from H-3 on Home as on a terminal tab.
#[test]
fn toast_stacks_above_the_update_notice() {
    use noble::app::ToastLevel;
    let mut app = demo_app(120, 32);
    app.handle(AppEvent::Update(Ok("99.0.0".into())));
    app.toasts.clear();
    app.toast(ToastLevel::Info, "a note beside the notice");
    let text = render(&mut app, 120, 32);
    save("update-notice-toast-120x32", &text);
    assert_eq!(row_with(&text, "NOBLE 99.0.0 is available"), 31, "{text}");
    assert_eq!(row_with(&text, "a note beside the notice"), 29, "{text}");

    app.new_tab(std::env::temp_dir(), None, Some("shell".into()));
    app.toasts.clear();
    app.toast(ToastLevel::Info, "a note in a terminal");
    let text = render(&mut app, 120, 32);
    save("update-notice-toast-terminal-120x32", &text);
    assert_eq!(row_with(&text, "↑ 99.0.0"), 31, "{text}");
    assert_eq!(row_with(&text, "a note in a terminal"), 29, "{text}");
    app.run(Action::CloseTab);
}

/// Test provider state that reports a session (login) that has expired, with cached numbers.
fn expired_state(id: &'static str, name: &'static str, hint: &'static str, used: u8) -> AppEvent {
    AppEvent::Ai(Box::new(ProviderState {
        id,
        name,
        login_hint: hint,
        presence: Presence::Ready,
        status: Status::Expired,
        usage: Some(Usage {
            windows: vec![Window { label: "5H".into(), used, resets_at: None }],
            plan: None,
            note: None,
        }),
        fetched_at: Some(noble::util::unix_now() - 3600),
    }))
}

/// An expired login stays on Home: cached bars dimmed with "~" and a one-line hint (not hidden like "no plan").
#[test]
fn expired_login_stays_on_home_with_a_hint() {
    let mut app = demo_app(160, 45);
    app.handle(expired_state("codex", "Codex", "codex login", 18));
    let text = render(&mut app, 160, 45);
    save("bridge-expired-160x45", &text);
    assert!(text.contains("Codex · 1h ago"), "{text}");
    assert!(text.contains("~18%"), "{text}");
    assert!(text.contains("expired · run codex login to refresh"), "{text}");
    for (w, h) in SIZES {
        save(&format!("bridge-expired-{w}x{h}"), &render(&mut app, w, h));
    }
    // Without cached numbers the hint replaces the bars.
    app.handle(AppEvent::Ai(Box::new(ProviderState {
        id: "codex",
        name: "Codex",
        login_hint: "codex login",
        presence: Presence::Ready,
        status: Status::Expired,
        usage: None,
        fetched_at: None,
    })));
    let text = render(&mut app, 160, 45);
    assert!(text.contains("Codex") && text.contains("run codex login to refresh"), "{text}");
}

/// One-column Home (80-91 columns) has no AI panel: a compact strip carries the quota instead.
#[test]
fn narrow_home_shows_a_quota_strip() {
    let mut app = demo_app(80, 24);
    let text = render(&mut app, 80, 24);
    save("bridge-strip-80x24", &text);
    assert!(text.contains("claude 71%") && text.contains("codex ~92%"), "{text}");
    app.handle(expired_state("kilo", "Kilo", "kilo auth login", 40));
    let text = render(&mut app, 80, 24);
    assert!(text.contains("kilo expired"), "{text}");
    for (w, h) in [(91, 24), (80, 24), (60, 20), (56, 18), (40, 14), (30, 8)] {
        save(&format!("bridge-strip-{w}x{h}"), &render(&mut app, w, h));
    }
    // Wide Home has the panel, so no strip (the summary would repeat it).
    let wide = render(&mut app, 160, 45);
    assert!(!wide.contains("claude 71%"), "{wide}");
}

/// A filter kept after Enter with no match still shows how to clear it.
#[test]
fn home_filter_keeps_esc_clear_when_nothing_matches() {
    let mut app = demo_app(120, 34);
    let key = |app: &mut App, c: KeyCode| app.on_key(KeyEvent::new(c, KeyModifiers::NONE));
    key(&mut app, KeyCode::Char('/'));
    for c in "zzqx".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    key(&mut app, KeyCode::Enter);
    assert!(!app.bridge.filtering);
    assert_eq!(app.bridge.filter, "zzqx");
    let text = render(&mut app, 120, 34);
    save("bridge-nomatch-120x34", &text);
    assert!(text.contains("Nothing matches"), "{text}");
    assert!(text.lines().last().unwrap().contains("esc clear"), "{text}");
    key(&mut app, KeyCode::Esc);
    assert!(app.bridge.filter.is_empty());
    let text = render(&mut app, 120, 34);
    assert!(!text.lines().last().unwrap().contains("esc clear"), "{text}");
}

/// Home's "/ search" label sits on the Projects panel's top border, left of the count, and is a
/// button: a click starts the project filter, as "/" does.
#[test]
fn home_search_label_starts_the_filter() {
    use noble::app::Hit;
    let mut app = demo_app(120, 34);
    let (text, buf) = render_buf(&mut app, 120, 34);
    let lines: Vec<&str> = text.lines().collect();
    let top = lines.iter().position(|l| l.contains("╭") && l.contains("Projects")).expect("projects title");
    assert!(lines[top].contains("/ search ·"), "label on the top border: {text}");
    assert_eq!(lines.iter().filter(|l| l.contains("/ search")).count(), 1, "one label: {text}");
    let label = find_hit(&app, |h| *h == Hit::HomeSearch).expect("search label");
    assert_eq!(label.y as usize, top, "hit on the top border");
    assert_eq!(cells_text(&buf, label), "/ search");
    assert!(!app.bridge.filtering);
    click(&mut app, label.x + 2, label.y);
    assert!(app.bridge.filtering && app.bridge.filter.is_empty());
    app.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(!app.bridge.filtering);
}

/// `o` with no project selected says why, instead of doing nothing. Without a project the action bar has no
/// "Folder" button (the one button adds a project), and a filter that matches no project draws no buttons at all.
#[test]
fn open_folder_without_a_project_says_so() {
    use noble::app::Hit;
    let mut app = demo_app(110, 30);
    app.launchers.clear();
    app.handle(AppEvent::Projects(Vec::new()));
    assert!(app.selected_project().is_none());
    app.on_key(KeyEvent::new(KeyCode::Char('o'), KeyModifiers::NONE));
    assert!(toast_texts(&app).last().is_some_and(|t| t == "select a project first"), "{:?}", toast_texts(&app));
    let text = render(&mut app, 110, 30);
    assert!(find_hit(&app, |h| *h == Hit::OpenFiles).is_none(), "no folder button without a project");
    assert!(!text.contains("Folder"), "{text}");

    // With projects, the folder button is there (the launchers are cleared, so it fits on the row) and says the folder.
    let mut app = demo_app(110, 30);
    app.launchers.clear();
    let text = render(&mut app, 110, 30);
    let folder = find_hit(&app, |h| *h == Hit::OpenFiles).expect("folder button");
    assert!(text.contains("Folder"), "{text}");
    click(&mut app, folder.x + 1, folder.y);
    assert!(!toast_texts(&app).iter().any(|t| t == "select a project first"), "{:?}", toast_texts(&app));

    // A filter that matches no project: nothing to act on, so no buttons.
    let mut app = demo_app(110, 30);
    app.bridge.filter = "zzqx".into();
    let text = render(&mut app, 110, 30);
    assert!(text.contains("Nothing matches"), "{text}");
    assert!(!text.contains("Folder") && !text.contains("Open") && !text.contains("Add project"), "{text}");
    for hit in [Hit::OpenSelected, Hit::OpenFiles, Hit::AddProject] {
        assert!(find_hit(&app, |h| *h == hit).is_none(), "{hit:?} has nothing to act on");
    }
}

/// The selected project's card shows the chip `↻ Continue claude · 2h ago` when the project has a Claude conversation
/// folder and a `claude` launcher is installed; the chip is a `ClaudeContinue` hit over its whole width. Without
/// either, the chip is left out.
#[test]
fn project_card_shows_the_claude_line() {
    use noble::app::Hit;
    let mut app = demo_app(160, 45);
    let path = app.selected_project().expect("a selected project").path.clone();
    let two_hours = SystemTime::now() - Duration::from_secs(2 * 3600 + 30);
    for p in &mut app.projects {
        p.claude = Some(two_hours);
    }
    let claude =
        noble::config::Launcher { key: "c".into(), name: "claude".into(), command: "claude".into(), show: true };
    app.launchers = vec![(claude.clone(), true)];

    let text = render(&mut app, 160, 45);
    save("home-claude-line-160x45", &text);
    assert!(text.contains("↻ Continue claude · 2h ago"), "{text}");
    // The chip is one button: its hit is the chip's cells, from the glyph to the closing space.
    let chip = find_hit(&app, |h| *h == Hit::ClaudeContinue).expect("the line is clickable");
    assert_eq!(cells_text(&render_cells(&mut app, 160, 45), chip), " ↻ Continue claude · 2h ago ", "{text}");
    // Every size: the line is drawn whole or left out, never past the card.
    for (w, h) in SIZES {
        let text = render(&mut app, w, h);
        save(&format!("home-claude-line-{w}x{h}"), &text);
        assert!(text.lines().all(|l| l.chars().count() <= w as usize), "overflow at {w}x{h}");
    }

    // No `claude` launcher installed: no line and no hit.
    app.launchers = vec![(claude.clone(), false)];
    assert!(!render(&mut app, 160, 45).contains("Continue claude"));
    assert!(find_hit(&app, |h| *h == Hit::ClaudeContinue).is_none());
    app.launchers = Vec::new();
    assert!(!render(&mut app, 160, 45).contains("Continue claude"));
    // The launcher is there, but the project has no conversation folder.
    app.launchers = vec![(claude.clone(), true)];
    for p in &mut app.projects {
        p.claude = None;
    }
    assert!(!render(&mut app, 160, 45).contains("Continue claude"));
    // Other projects keep their own times: only the selected one is on the card.
    for p in &mut app.projects {
        p.claude = (p.path == path).then_some(two_hours);
    }
    assert!(render(&mut app, 160, 45).contains("↻ Continue claude · 2h ago"));
    // Just started: the label says so.
    for p in &mut app.projects {
        p.claude = (p.path == path).then_some(SystemTime::now());
    }
    assert!(render(&mut app, 160, 45).contains("↻ Continue claude · just now"));
}

/// Without a `claude` launcher the continue action says so instead of opening a tab.
#[test]
fn continue_claude_without_a_launcher_says_so() {
    let mut app = demo_app(160, 45);
    app.launchers = Vec::new();
    let tabs = app.tabs.len();
    app.continue_claude();
    assert_eq!(app.tabs.len(), tabs, "no tab without the launcher");
    assert!(app.toasts.iter().any(|t| t.text.contains("claude is not installed")), "a toast says why");
}

/// A tall card shows more of the history: the first 8 commits come first, more only fill rows the changed files
/// leave free, and the files keep their rows.
#[test]
fn project_card_commits_follow_the_height() {
    let commits = |n: usize| -> Vec<noble::projects::Commit> {
        (0..n)
            .map(|i| noble::projects::Commit {
                hash: format!("c{i:06}"),
                time: noble::util::unix_now() - 3600 * (i as i64 + 1),
                author: "Mert".into(),
                subject: format!("commit number {i}"),
            })
            .collect()
    };
    let shown = |text: &str| text.lines().filter(|l| l.contains("commit number")).count();
    let mut app = demo_app(160, 45);
    // Set on the app directly: a scan result keeps the git state it already has.
    let git = app.projects[0].git.as_mut().expect("demo repo");
    git.commits = commits(noble::projects::MAX_COMMITS);
    let tall = render(&mut app, 160, 60);
    save("bridge-commits-160x60", &tall);
    let normal = render(&mut app, 160, 45);
    save("bridge-commits-160x45", &normal);
    assert!(shown(&tall) > 8 && shown(&tall) > shown(&normal), "tall {} vs {}\n{tall}", shown(&tall), shown(&normal));
    assert!(shown(&normal) >= 8, "the first 8 always fit at 160x45: {normal}");
    // The demo's changed files are still listed on the tall card.
    assert!(tall.contains("src/ui/bridge.rs") && tall.contains("tests/new.rs"), "{tall}");
    // Many changed files: the extra commits give their rows back to the files.
    let git = app.projects[0].git.as_mut().unwrap();
    git.changes = (0..30).map(|i| (" M".to_string(), format!("src/file{i:02}.rs"))).collect();
    git.dirty = 30;
    let busy = render(&mut app, 160, 60);
    save("bridge-commits-busy-160x60", &busy);
    assert!(shown(&busy) <= shown(&tall), "{busy}");
    for (w, h) in SIZES {
        render(&mut app, w, h);
    }
}

/// Claude Code's background sessions (`claude --bg`) are listed in the AI panel under the agent sessions: running
/// and failed ones show, a finished one from two days ago does not. Each shown row has a hit that attaches to it
/// (`bg_attach` gives the folder, the command and the tab title). The click itself is not sent here: it would run
/// `claude attach` on this machine.
#[test]
fn bridge_lists_background_claude_sessions() {
    use noble::app::Hit;
    use noble::bg::BgSession;
    let mut app = demo_app(160, 45);
    let now = noble::util::unix_now();
    let dir = std::env::temp_dir();
    let session = |id: &str, name: &str, state: &str, started: i64| BgSession {
        id: id.into(),
        cwd: Some(dir.clone()),
        name: name.into(),
        state: state.into(),
        started,
    };
    app.bg_sessions = vec![
        session("run1a2b", "Fix the build", "running", now - 600),
        session("old3c4d", "Stale task", "done", now - 2 * 86_400),
        session("bad5e6f", "Broken migration", "failed", now - 3600),
    ];
    let text = render(&mut app, 160, 45);
    save("bridge-bg-160x45", &text);
    // One "BACKGROUND" header above the rows; each row is glyph, title and state (no repeated "claude bg").
    assert!(text.contains("BACKGROUND"), "{text}");
    assert!(!text.contains("claude bg"), "the rows do not repeat the label: {text}");
    let row = |name: &str| text.lines().find(|l| l.contains(name)).unwrap_or_default().to_string();
    assert!(row("Fix the build").contains("… Fix the build") && row("Fix the build").contains("working"), "{text}");
    assert!(row("Broken migration").contains("✗ Broken migration") && row("Broken migration").contains("failed"));
    let header = text.lines().position(|l| l.contains("BACKGROUND")).expect("header row");
    let first = text.lines().position(|l| l.contains("Fix the build")).expect("first row");
    assert_eq!(first, header + 1, "the header sits right above the rows: {text}");
    assert!(!text.contains("Stale task"), "a finished session from two days ago is not listed: {text}");
    assert!(find_hit(&app, |h| *h == Hit::BgSession(0)).is_some(), "running row hit");
    assert!(find_hit(&app, |h| *h == Hit::BgSession(2)).is_some(), "failed row hit");
    assert!(find_hit(&app, |h| *h == Hit::BgSession(1)).is_none(), "the old one has no row");

    let (cwd, line, origin) = app.bg_attach(0).expect("attach info for the running session");
    assert_eq!(cwd, dir);
    assert_eq!(line, "claude attach run1a2b");
    assert!(origin.ends_with("· claude bg"), "{origin}");

    // The same list is no change; a changed state is (then the first list goes back for the dumps).
    let same_as_first = app.bg_sessions.clone();
    assert!(!app.set_bg_sessions(same_as_first.clone()), "the same list changes nothing");
    let mut changed = app.bg_sessions.clone();
    changed[0].state = "done".into();
    assert!(app.set_bg_sessions(changed), "a new state is a change");
    app.set_bg_sessions(same_as_first);

    for (w, h) in SIZES {
        let text = render(&mut app, w, h);
        save(&format!("bridge-bg-{w}x{h}"), &text);
    }
}

/// The card's separator names the selected project's folder, dim after the name, and the folder is said once: the
/// footer row does not repeat the git summary while the card is open. A long folder is cut from the left; too
/// little room for it leaves the name alone.
#[test]
fn project_card_title_names_the_folder() {
    let mut app = demo_app(160, 45);
    let idx = app.visible_projects()[app.bridge.proj_sel];
    let folder = noble::util::tilde(&app.projects[idx].path);
    let text = render(&mut app, 160, 45);
    save("home-card-title-160x45", &text);
    assert!(text.lines().any(|l| l.contains(&format!("noble-rs · {folder} ")) && l.contains("──")), "{text}");
    assert_eq!(text.matches(folder.as_str()).count(), 1, "the folder is on the card title only: {text}");
    assert!(!text.contains("uncommitted"), "the card shows the git status: {text}");

    // A deep folder at 110x30 does not fit: its end stays, the start is cut to "…".
    let deep = "C:\\Users\\Mert\\Desktop\\archive\\2026\\old-builds\\client-work\\noble-rs-fork\\noble-rs";
    app.projects[idx].path = std::path::PathBuf::from(deep);
    let text = render(&mut app, 110, 30);
    save("home-card-title-cut-110x30", &text);
    let row = text.lines().find(|l| l.contains("noble-rs · …")).unwrap_or_default();
    assert!(row.contains("noble-rs ─"), "the end of the folder stays: {text}");
    assert!(text.lines().all(|l| l.chars().count() <= 110), "overflow:\n{text}");

    // Too little room for the folder: the name alone.
    let name = "n".repeat(60);
    app.projects[idx].name = name.clone();
    let text = render(&mut app, 110, 30);
    save("home-card-title-name-only-110x30", &text);
    assert!(!text.lines().any(|l| l.contains(&name[..10]) && l.contains(" · ")), "{text}");
    assert!(text.lines().all(|l| l.chars().count() <= 110), "overflow:\n{text}");
}

/// Without the card (a small window) the footer row keeps the git status sentence, which the card would otherwise show.
#[test]
fn footer_keeps_the_git_summary_without_the_card() {
    for (w, h) in [(76, 24), (56, 18)] {
        let mut app = demo_app(w, h);
        let text = render(&mut app, w, h);
        save(&format!("home-footer-{w}x{h}"), &text);
        assert!(!text.contains("RECENT COMMITS"), "no card at {w}x{h}: {text}");
        assert!(text.contains("3 uncommitted changes"), "the summary is the footer's at {w}x{h}: {text}");
    }
}

/// Home's CPU graph scales to its highest sample, 25, 50 or 100 percent, and names a scale below 100 at its top right.
/// RAM has no graph of its own: its line is the only RAM row.
#[test]
fn home_cpu_graph_scales_to_its_peak() {
    let mut app = demo_app(160, 45);
    let row_under_cpu = |text: &str| -> String {
        let lines: Vec<&str> = text.lines().collect();
        let cpu = lines.iter().position(|l| l.contains("CPU")).expect("the CPU line");
        lines[cpu + 1].to_string()
    };
    // A quiet history (highest sample 40%): the scale is 50% and labelled on the graph's top row.
    for v in app.sensors.cpu_hist.iter_mut() {
        *v = 40.0;
    }
    let text = render(&mut app, 160, 45);
    save("home-cpu-scale-160x45", &text);
    assert!(row_under_cpu(&text).contains("50%"), "{text}");
    // The peak alone sets the scale: 20% is 25%, 90% has no label.
    for v in app.sensors.cpu_hist.iter_mut() {
        *v = 20.0;
    }
    assert!(row_under_cpu(&render(&mut app, 160, 45)).contains("25%"));
    for v in app.sensors.cpu_hist.iter_mut() {
        *v = 90.0;
    }
    let text = render(&mut app, 160, 45);
    assert!(!text.contains("25%") && !text.contains("50%"), "a full scale is not labelled: {text}");
    // The RAM line is one row: the label reads the memory percentage and no graph follows it.
    let lines: Vec<&str> = text.lines().collect();
    let ram = lines.iter().position(|l| l.contains("RAM")).expect("the RAM line");
    assert!(lines[ram + 1].contains("11.8G of 32.0G"), "{text}");
}

/// With one row left under the agent sessions the "BACKGROUND" header is left out, and the background session
/// still shows on that row.
#[test]
fn background_header_gives_way_to_a_single_row() {
    use noble::bg::BgSession;
    // 160x18: the AI panel is 6 rows high, so three agent rows leave the last one for the background session.
    let mut app = demo_app(160, 18);
    let now = noble::util::unix_now();
    let dir = std::env::temp_dir();
    let mut records = Vec::new();
    for _ in 0..3 {
        app.new_tab(dir.clone(), None, Some("agent".into()));
        records.push((app.tabs.last().expect("a tab").focus, hook_rec("prompt", now, 0)));
    }
    // One list of every pane's record: the records apply as the whole set.
    app.apply_hook_records(records.into_iter().collect());
    app.run(Action::Bridge);
    app.bg_sessions = vec![BgSession {
        id: "run1a2b".into(),
        cwd: Some(dir.clone()),
        name: "Fix the build".into(),
        state: "running".into(),
        started: now - 600,
    }];
    let text = render(&mut app, 160, 18);
    save("bridge-bg-one-row-160x18", &text);
    assert!(text.contains("Fix the build"), "the session is not hidden: {text}");
    assert!(!text.contains("BACKGROUND"), "no header for one row: {text}");
    app.tabs.clear();
    app.panes.clear();
}

/// While filtering projects on Home, letter chips omit their keys and the status bar hints `tab actions`.
/// Tab (or Right) ends typing keeping the filter and selection so launcher keys act on it; Esc clears the filter
/// while keeping the found project selected in the full list.
#[test]
fn home_filter_tab_enables_actions_and_esc_keeps_selected_project() {
    let mut app = demo_app(120, 34);
    let key = |app: &mut App, code: KeyCode| app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
    // Ensure a launcher is installed and shown on `c`.
    app.launchers = vec![quick_launcher("c", "claude", true)];
    let dot_idx = app.projects.iter().position(|p| p.name == "dotfiles").expect("dotfiles in demo_app");
    assert_ne!(dot_idx, 0);

    // Type `/dot`: dotfiles is selected, letter chips omit their keys, and status bar hints `tab actions`.
    key(&mut app, KeyCode::Char('/'));
    for c in "dot".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    assert!(app.bridge.filtering);
    assert_eq!(app.selected_project().map(|p| p.name.as_str()), Some("dotfiles"));
    let text = render(&mut app, 120, 34);
    save("home-filtering-120x34", &text);
    assert!(text.lines().last().unwrap().contains("tab actions"), "{text}");
    assert!(text.contains("⏎ Open") && !text.contains(" c Claude ") && text.contains(" Claude "), "{text}");
    assert!(!text.contains(" o Folder ") && text.contains(" Folder "), "{text}");

    // Tab ends typing while keeping the filter and selection; chip keys come back and `o` acts on dotfiles.
    key(&mut app, KeyCode::Tab);
    assert!(!app.bridge.filtering && app.bridge.filter == "dot");
    assert_eq!(app.selected_project().map(|p| p.name.as_str()), Some("dotfiles"));
    let text = render(&mut app, 120, 34);
    assert!(text.contains(" c Claude ") && text.contains(" o Folder "), "{text}");
    key(&mut app, KeyCode::Char('o'));
    assert!(toast_texts(&app).last().is_some_and(|t| t.contains("dotfiles")), "{:?}", toast_texts(&app));

    // Esc clears the kept filter and keeps dotfiles selected in the full list.
    key(&mut app, KeyCode::Esc);
    assert!(app.bridge.filter.is_empty());
    assert_eq!(app.selected_project().map(|p| p.name.as_str()), Some("dotfiles"));
    assert_eq!(app.bridge.proj_sel, dot_idx);

    // Right while typing also ends typing keeping filter and selection; Esc while typing keeps selection too.
    app.bridge.proj_sel = 0;
    key(&mut app, KeyCode::Char('/'));
    for c in "dot".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    key(&mut app, KeyCode::Right);
    assert!(!app.bridge.filtering && app.bridge.filter == "dot");
    assert_eq!(app.selected_project().map(|p| p.name.as_str()), Some("dotfiles"));

    key(&mut app, KeyCode::Char('/'));
    for c in "dot".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    key(&mut app, KeyCode::Esc);
    assert!(!app.bridge.filtering && app.bridge.filter.is_empty());
    assert_eq!(app.selected_project().map(|p| p.name.as_str()), Some("dotfiles"));
}

/// Double-clicking a middle row in a scrolled project list does not jump the list on the first click
/// and opens the clicked project on the second click (tested at 110x30 and 80x24).
#[test]
fn double_clicking_scrolled_project_list_opens_the_clicked_project() {
    use noble::app::Hit;
    use std::path::PathBuf;
    let dir = TempDir::new("noble-scroll-dblclick");
    let projects: Vec<Project> = (0..40)
        .map(|i| {
            let path = dir.path().join(format!("proj-{i:02}"));
            std::fs::create_dir_all(&path).unwrap();
            Project {
                name: format!("proj-{i:02}"),
                path,
                branch: Some("main".into()),
                last_active: None,
                git: None,
                repo: true,
                tasks: Vec::new(),
                claude: None,
            }
        })
        .collect();
    for (w, h) in [(110u16, 30u16), (80, 24)] {
        let mut app = demo_app(w, h);
        app.handle(AppEvent::Projects(projects.clone()));
        app.bridge.proj_sel = 30;
        render(&mut app, w, h);
        let visible: Vec<(usize, ratatui::layout::Rect)> = app
            .hits
            .iter()
            .filter_map(|(r, h)| match h {
                Hit::Project(i) => Some((*i, *r)),
                _ => None,
            })
            .collect();
        assert!(visible.len() >= 5, "{w}x{h}: visible {visible:?}");
        let (target_idx, target_rect) = visible[visible.len() / 2];
        assert!(target_idx < 30, "picked a row above the bottom of the window");
        click(&mut app, target_rect.x + 4, target_rect.y);
        assert_eq!(app.bridge.proj_sel, target_idx);
        render(&mut app, w, h);
        let after_first = find_hit(&app, |h| *h == Hit::Project(target_idx)).expect("row stays visible");
        assert_eq!(after_first.y, target_rect.y, "{w}x{h}: list jumped after click 1");
        click(&mut app, target_rect.x + 4, target_rect.y);
        assert_eq!(app.tabs.len(), 1, "{w}x{h}: double-click opened the tab");
        assert_eq!(app.tabs[0].origin, format!("proj-{target_idx:02}"), "{w}x{h}: opened the exact clicked project");
        app.run(Action::CloseTab);
    }
    // Keyboard Up from the bottom keeps the row after selection visible; wheel scrolls the view.
    let mut app = demo_app(110, 30);
    app.handle(AppEvent::Projects(projects));
    app.bridge.proj_sel = 30;
    render(&mut app, 110, 30);
    let off = app.bridge.scroll.offset;
    app.on_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
    let text = render(&mut app, 110, 30);
    assert_eq!(app.bridge.scroll.offset, off, "Up inside window does not slide the list");
    assert!(text.contains("proj-30"), "row after selection stays visible:\n{text}");
    let row = find_hit(&app, |h| matches!(h, Hit::Project(_))).expect("project row");
    mouse(&mut app, crossterm::event::MouseEventKind::ScrollUp, row.x + 4, row.y);
    render(&mut app, 110, 30);
    assert_eq!(app.bridge.proj_sel, 29, "wheel scrolls the view without moving selection");
    assert!(app.bridge.scroll.offset < off, "wheel scrolled view upward");
    let _ = PathBuf::from(dir.path());
}

/// A long project list keeps the project card (at least its minimum height) while the list scrolls
/// with a `↓ N more` count below; on really small screens the list wins. `Continue claude` is also
/// available in the project's `⋯` menu and in the command palette.
#[test]
fn long_project_list_keeps_card_and_continue_claude_is_in_menu_and_palette() {
    use noble::app::{MenuCmd, Overlay, PaletteCmd};
    let mut app = demo_app(110, 30);
    let base_git = app.projects[0].git.clone();
    let two_hours = SystemTime::now() - Duration::from_secs(2 * 3600);
    let projects: Vec<Project> = (0..40)
        .map(|i| Project {
            name: format!("proj-{i:02}"),
            path: std::path::PathBuf::from(format!("D:\\work\\proj-{i:02}")),
            branch: Some("main".into()),
            last_active: Some(two_hours),
            git: base_git.clone(),
            repo: true,
            tasks: vec!["cargo test".into()],
            claude: Some(two_hours),
        })
        .collect();
    app.handle(AppEvent::Projects(projects));
    app.launchers = vec![(
        noble::config::Launcher { key: "c".into(), name: "claude".into(), command: "claude".into(), show: true },
        true,
    )];
    for (w, h) in [(110u16, 30u16), (120, 34), (160, 45)] {
        let text = render(&mut app, w, h);
        save(&format!("bridge-long-list-{w}x{h}"), &text);
        assert!(text.contains("↓ ") && text.contains(" more"), "{w}x{h}: missing scroll count:\n{text}");
        assert!(text.contains("Continue claude"), "{w}x{h}: card missing on long list:\n{text}");
        assert!(text.contains("CHANGES"), "{w}x{h}: card changes missing:\n{text}");
    }
    // Really small screens: the list wins (no card) and still shows the count below.
    for (w, h) in [(76u16, 24u16), (56, 18)] {
        let text = render(&mut app, w, h);
        assert!(!text.contains("RECENT COMMITS"), "{w}x{h}: list wins on small screen:\n{text}");
        assert!(text.contains("↓ ") && text.contains(" more"), "{w}x{h}: count below:\n{text}");
    }
    // Project menu includes "Continue claude".
    let path = app.selected_project().unwrap().path.clone();
    app.open_project_menu(path.clone(), 10, 10);
    let Some(Overlay::Menu(m)) = &app.overlay else { panic!("project menu not open") };
    assert!(
        m.items.iter().any(|it| it.label == "Continue claude" && it.cmd == MenuCmd::ContinueClaude(path.clone())),
        "Continue claude missing from project menu: {:?}",
        m.items.iter().map(|i| &i.label).collect::<Vec<_>>()
    );
    app.overlay = None;
    // Command palette includes "Continue claude in proj-00".
    let pal = app.palette_items();
    assert!(
        pal.iter()
            .any(|it| it.title == "Continue claude in proj-00" && it.cmd == PaletteCmd::ContinueClaude(path.clone())),
        "Continue claude missing from palette"
    );
    // Without a claude conversation, neither menu nor palette offers it.
    app.projects[0].claude = None;
    app.open_project_menu(path.clone(), 10, 10);
    let Some(Overlay::Menu(m)) = &app.overlay else { panic!("project menu not open") };
    assert!(!m.items.iter().any(|it| it.label == "Continue claude"));
    app.overlay = None;
    assert!(!app.palette_items().iter().any(|it| it.title.starts_with("Continue claude")));
}

/// Neither the AI usage panel nor the narrow quota strip hides a provider silently, and the provider
/// closest to its limit (e.g. 97%) is always visible.
#[test]
fn ai_panel_and_quota_strip_never_hide_a_provider_silently() {
    use noble::bg::BgSession;
    let mut app = demo_app(110, 30);
    let now = noble::util::unix_now();
    let mk = |id: &'static str, name: &'static str, pct: u8, ok: bool| ProviderState {
        id,
        name,
        login_hint: id,
        presence: Presence::Ready,
        status: if ok { Status::Ok } else { Status::Error("offline".into()) },
        usage: Some(Usage {
            windows: vec![
                Window { label: "5H".into(), used: pct, resets_at: Some(now + 3600) },
                Window { label: "WEEK".into(), used: pct / 2, resets_at: Some(now + 86_400) },
            ],
            plan: Some("Pro".into()),
            note: None,
        }),
        fetched_at: Some(now - 60),
    };
    app.ai = vec![
        mk("claude", "Claude Code", 71, true),
        mk("codex", "Codex", 92, false),
        mk("antigravity", "Antigravity", 40, true),
        mk("opencode-go", "OpenCode Go", 15, true),
        mk("kilo", "Kilo Code", 30, true),
        mk("command-code", "Command Code", 97, true),
    ];
    // 110x30 and 120x34: compact 1-row mode shows all 6 providers including Command Code at 97%.
    for (w, h) in [(110u16, 30u16), (120, 34)] {
        let text = render(&mut app, w, h);
        save(&format!("bridge-ai-six-{w}x{h}"), &text);
        assert!(text.contains("Command Code") && text.contains("97%"), "{w}x{h}: 97% hidden:\n{text}");
        assert!(text.contains("Kilo Code"), "{w}x{h}: Kilo Code hidden:\n{text}");
    }
    // Narrow 80x24 quota strip: 97% comes first and hidden providers are counted with `+N`.
    let strip = render(&mut app, 80, 24);
    save("bridge-strip-six-80x24", &strip);
    assert!(strip.contains("command-code 97%"), "97% must be visible on narrow strip:\n{strip}");
    assert!(strip.contains("+1") || strip.contains("+2") || strip.contains("+3"), "hidden count missing:\n{strip}");

    // Even when sessions + background sessions crowd the AI panel at 110x30 so not all 6 fit in 1-row mode,
    // Command Code (97%) stays visible and the remaining providers are counted with `+N more`.
    app.bg_sessions = (0..4)
        .map(|i| BgSession {
            id: format!("bg{i}"),
            cwd: Some(std::env::temp_dir()),
            name: format!("Task {i}"),
            state: "running".into(),
            started: now - 60,
        })
        .collect();
    for i in 0..4 {
        app.new_tab(std::env::temp_dir(), None, Some(format!("ag{i}")));
    }
    let recs: std::collections::HashMap<_, _> =
        app.tabs.iter().map(|t| (t.focus, hook_rec("prompt", now, 0))).collect();
    app.apply_hook_records(recs);
    app.run(Action::Bridge);
    let crowded = render(&mut app, 110, 30);
    save("bridge-ai-crowded-110x30", &crowded);
    assert!(crowded.contains("Command Code") && crowded.contains("97%"), "crowded panel hid 97%:\n{crowded}");
    assert!(crowded.contains("more") || crowded.contains("+"), "crowded panel hid providers silently:\n{crowded}");
    app.tabs.clear();
    app.panes.clear();
}

/// Home's launcher bar fills strictly in order (never skipping a wide launcher for a shorter later
/// one) and ends in a clickable `+N ›` button that opens the Start agent menu listing every launcher.
#[test]
fn home_launcher_bar_stays_in_order_and_opens_start_menu() {
    use noble::app::{Hit, Overlay};
    let mut app = demo_app(110, 30);
    app.launchers = [
        ("c", "claude"),
        ("x", "codex"),
        ("e", "opencode"),
        ("i", "copilot"),
        ("g", "antigravity"),
        ("f", "freebuff"),
        ("z", "grok"),
        ("d", "command-code"),
        ("l", "cline"),
        ("v", "pi"),
        ("k", "kilo"),
        ("a", "aider"),
        ("q", "qwen"),
    ]
    .into_iter()
    .map(|(k, n)| (noble::config::Launcher { key: k.into(), name: n.into(), command: n.into(), show: true }, true))
    .collect();
    let text = render(&mut app, 110, 30);
    save("bridge-launchers-overflow-110x30", &text);
    let shown: Vec<usize> = app
        .hits
        .iter()
        .filter_map(|(_, h)| match h {
            Hit::Launcher(i) => Some(*i),
            _ => None,
        })
        .collect();
    assert!(!shown.is_empty() && shown.len() < 13, "some launchers hidden: {shown:?}");
    assert_eq!(shown, (0..shown.len()).collect::<Vec<_>>(), "launchers are strictly in order without skipping");
    let more = find_hit(&app, |h| *h == Hit::MoreLaunchers).expect("+N › button");
    let expected = format!("+{} ›", 13 - shown.len());
    assert!(text.contains(&expected), "missing {expected}:\n{text}");
    click(&mut app, more.x + 1, more.y);
    let Some(Overlay::Menu(m)) = &app.overlay else { panic!("Start agent menu did not open") };
    assert_eq!(m.title, "Start agent");
    assert_eq!(m.items.len(), 13, "Start agent menu lists all 13 launchers");
}

/// On the project card, uncommitted change counts use the text color and `M` uses `accent2`
/// (not the warning color), while `D` and `U` keep the critical color.
#[test]
fn project_card_changes_avoid_warning_color() {
    let mut app = demo_app(160, 45);
    let git = app.projects[0].git.as_mut().expect("demo git");
    git.dirty = 4;
    git.changes = vec![
        (" M".into(), "src/modified.rs".into()),
        (" D".into(), "src/deleted.rs".into()),
        ("UU".into(), "src/conflict.rs".into()),
        ("??".into(), "src/new.rs".into()),
    ];
    let buf = render_cells(&mut app, 160, 45);
    let (cx, cy) = find_text(&buf, "CHANGES 4", 0).expect("CHANGES 4 header");
    assert_eq!(buf[(cx + 8, cy)].fg, app.theme.fg, "change count uses text color, not warn");
    let (mx, my) = find_text(&buf, "M src/modified.rs", 0).expect("M file");
    assert_eq!(buf[(mx, my)].fg, app.theme.accent2, "M uses accent2, not warn");
    let (dx, dy) = find_text(&buf, "D src/deleted.rs", 0).expect("D file");
    assert_eq!(buf[(dx, dy)].fg, app.theme.crit, "D keeps critical color");
    let (ux, uy) = find_text(&buf, "U src/conflict.rs", 0).expect("U file");
    assert_eq!(buf[(ux, uy)].fg, app.theme.crit, "U keeps critical color");
}

/// Warning lines on Home color only the glyph (`◆`, `▲`) in `th.warn` and keep the words in
/// `th.fg`; background Claude sessions use NOBLE's mapped state words (`working`, `needs you`, `done`,
/// `failed`) and fall back to the raw word only for unknown states.
#[test]
fn home_warnings_color_only_glyph_and_bg_sessions_use_mapped_labels() {
    use noble::bg::BgSession;
    let mut app = demo_app(160, 45);
    app.set_theme("latte");
    let now = noble::util::unix_now();
    // Quota pace forecast line.
    let key = noble::store::UsageHistory::key("claude", "5H");
    app.usage_history = noble::store::UsageHistory::memory();
    app.usage_history.record(&key, now - 40 * 60, 40);
    app.usage_history.record(&key, now, 71);
    // Background sessions covering all mapped states plus an unknown state.
    let dir = std::env::temp_dir();
    let mk = |id: &str, name: &str, state: &str| BgSession {
        id: id.into(),
        cwd: Some(dir.clone()),
        name: name.into(),
        state: state.into(),
        started: now - 60,
    };
    app.bg_sessions = vec![mk("s1", "Alpha", "running"), mk("s2", "Beta", "waiting"), mk("s3", "Gamma", "queued")];
    let (text, buf) = render_buf(&mut app, 160, 45);
    assert!(text.contains("… Alpha") && text.lines().any(|l| l.contains("Alpha") && l.contains("working")), "{text}");
    assert!(text.contains("◆ Beta") && text.lines().any(|l| l.contains("Beta") && l.contains("needs you")), "{text}");
    assert!(text.lines().any(|l| l.contains("Gamma") && l.contains("queued")), "{text}");
    // Pace forecast: ▲ is warn, words are text color.
    let (px, py) = find_text(&buf, "▲ 5h full", 0).expect("pace line");
    assert_eq!(buf[(px, py)].fg, app.theme.warn);
    assert_eq!(buf[(px + 2, py)].fg, app.theme.fg);
    // Waiting background session: ◆ is warn, "needs you" is text color.
    let (bx, by) = find_text(&buf, "needs you", 0).expect("needs you label");
    assert_eq!(buf[(bx, by)].fg, app.theme.fg);
}
