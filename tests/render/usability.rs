//! What a user reads and types: palette search, list titles, notifications, confirmations, menus in small windows,
//! text fields and hints.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEventKind};
use noble::app::{App, Hit, Overlay, PaletteCmd, SettingItem, SettingKey, View};
use noble::config::Launcher;
use noble::event::AppEvent;
use noble::keys::Action;
use noble::projects::Project;
use noble::term::TabAlert;

use super::common::*;

fn press(app: &mut App, code: KeyCode) {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
}

/// The title of the palette's selected row after `query` is typed into a freshly opened palette.
fn first_match(app: &mut App, query: &str) -> String {
    app.overlay = None;
    app.open_palette();
    typed(app, query);
    let Some(Overlay::Palette(p)) = &app.overlay else { panic!("no palette") };
    p.current().map(|i| i.title.clone()).unwrap_or_default()
}

#[test]
fn palette_finds_commands_by_the_words_people_type() {
    let mut app = demo_app(110, 30);
    app.launchers = ["claude", "codex"]
        .into_iter()
        .map(|n| (Launcher { key: n[..1].into(), name: n.into(), command: n.into(), show: true }, true))
        .collect();
    app.ai_installed = vec!["claude", "codex"];
    for (query, want) in [
        ("claude", "Launch claude in noble-rs"),
        ("settings", "Open Settings"),
        ("system", "Open System Monitor"),
        ("tips", "Setting: Show tips (On)"),
        ("workspace", "Restore Workspace: daily"),
        ("help", "Keyboard Reference"),
        ("shortcuts", "Keyboard Reference"),
        ("exit", "Quit NOBLE"),
    ] {
        assert_eq!(first_match(&mut app, query), want, "{query}");
    }
    app.overlay = None;
    app.new_tab(std::env::temp_dir(), None, Some("work".into()));
    let split = first_match(&mut app, "split");
    assert!(split.starts_with("Split Pane"), "{split}");
    assert_eq!(first_match(&mut app, "find"), "Search Scrollback");
}

/// A provider's row says it belongs to "Show AI usage", and a saved workspace with one tab says "1 tab".
#[test]
fn palette_rows_say_what_they_are() {
    let mut app = demo_app(110, 30);
    app.ai_installed = vec!["claude"];
    let items = app.palette_items();
    let title_of = |key| {
        let cmd = PaletteCmd::Setting(SettingItem::Setting(key));
        items.iter().find(|i| i.cmd == cmd).unwrap_or_else(|| panic!("{key:?}")).title.clone()
    };
    assert_eq!(title_of(SettingKey::Claude), "Setting: AI usage · Claude Code (On)");
    assert!(title_of(SettingKey::AiRefresh).starts_with("Setting: AI usage · Refresh every ("));
    let workspace = items.iter().find(|i| i.title == "Restore Workspace: daily").expect("workspace row");
    assert_eq!(workspace.hint, "1 tab");
}

#[test]
fn a_switch_flipped_from_the_palette_says_what_it_is_now() {
    let mut app = demo_app(110, 30);
    app.toasts.clear();
    app.run_palette(PaletteCmd::Setting(SettingItem::Setting(SettingKey::Tips)));
    assert_eq!(toast_texts(&app), ["Show tips: off"]);
}

#[test]
fn each_list_has_its_own_title() {
    let mut app = demo_app(110, 30);
    let shows = |app: &mut App, title: &str, prompt: &str| {
        let text = render(app, 110, 30);
        assert!(text.contains(title) && text.contains(prompt), "{title}: {text}");
        assert_eq!(text.contains("type a command"), title == "COMMAND", "{title}: {text}");
        app.overlay = None;
    };
    app.open_palette();
    shows(&mut app, "COMMAND", "type a command, project, tab or theme");
    app.toast(noble::app::ToastLevel::Info, "a note");
    app.run(Action::Notifications);
    shows(&mut app, "NOTIFICATIONS", "filter notifications");
    let projects: Vec<Project> =
        app.projects.iter().cloned().map(|p| Project { tasks: vec!["cargo test".into()], ..p }).collect();
    app.handle(AppEvent::Projects(projects));
    press(&mut app, KeyCode::Char('T'));
    shows(&mut app, "TASKS", "filter tasks");
    app.new_tab(std::env::temp_dir(), None, Some("one".into()));
    app.open_tab_list();
    shows(&mut app, "TABS", "filter tabs");
}

/// Home, the tab strip and the tab's marker agree on each of an agent's states, and only a question is a ◆.
#[test]
fn home_and_the_tab_mark_an_agent_alike() {
    use noble::hooks::{PERMISSION_REQUEST, PROMPT, STOP, STOP_FAILURE};
    let mut app = demo_app(160, 45);
    let dir = TempDir::new("usability-agent-mark");
    let mut projects = app.projects.clone();
    projects.push(Project {
        name: "agentdemo".into(),
        path: dir.path().to_path_buf(),
        branch: Some("main".into()),
        last_active: Some(std::time::SystemTime::now()),
        git: None,
        repo: true,
        tasks: Vec::new(),
        claude: None,
    });
    app.handle(AppEvent::Projects(projects));
    app.new_tab(dir.path().to_path_buf(), None, None);
    let pane = app.tabs[0].focus;
    app.run(Action::Bridge);
    press(&mut app, KeyCode::Char('/'));
    typed(&mut app, "agentdemo");
    let now = noble::util::unix_now();
    // The demo app is on battery: a working agent's mark stands still.
    let states = [
        (PROMPT, "…", None),
        (STOP, "●", Some(TabAlert::Done)),
        (PERMISSION_REQUEST, "◆", Some(TabAlert::Notice)),
        (STOP_FAILURE, "✗", Some(TabAlert::Failed)),
    ];
    for (i, (event, glyph, mark)) in states.into_iter().enumerate() {
        app.tabs[0].alert = None;
        app.apply_hook_records([(pane, hook_rec(event, now + i as i64, 0))].into());
        assert_eq!(app.tabs[0].alert, mark, "{event}");
        let text = render(&mut app, 160, 45);
        save(&format!("usability-agent-{event}-160x45"), &text);
        assert!(text.contains(&format!("agentdemo {glyph}")), "{event}: {text}");
        let top = text.lines().next().unwrap_or_default();
        assert!(top.contains(&format!("{glyph} usability")), "{event}: {top}");
        // The dot already says it: the same mark is not repeated after the title ("…" also ends the cut title).
        assert!(glyph == "…" || top.matches(glyph).count() == 1, "{event}: {top}");
        assert_eq!(top.contains('◆'), glyph == "◆", "{event}: {top}");
    }
}

#[test]
fn a_finished_agent_is_no_alarm_in_focus_mode() {
    let mut app = demo_app(110, 30);
    app.new_tab(std::env::temp_dir(), None, None);
    let pane = app.tabs[0].focus;
    app.new_tab(std::env::temp_dir(), None, None);
    app.run(Action::FocusMode);
    app.apply_hook_records([(pane, hook_rec(noble::hooks::STOP, noble::util::unix_now(), 0))].into());
    let text = render(&mut app, 110, 30);
    save("usability-focus-finished-110x30", &text);
    let top = text.lines().next().unwrap_or_default();
    assert!(find_hit(&app, |h| matches!(h, Hit::FocusAlert(_))).is_some() && top.contains('✓'), "{top}");
    assert!(!top.contains('◆'), "{top}");
}

const LONG: &str = "could not save the session file: the disk that holds NOBLE's data folder is full or read-only, \
                    so the tabs of this window were not written (sentinel-end)";

#[test]
fn a_long_notification_wraps_and_every_row_dismisses_it() {
    use noble::app::ToastLevel;
    for (w, h) in [(110, 30), (80, 24)] {
        let mut app = demo_app(w, h);
        app.toasts.clear();
        app.toast(ToastLevel::Error, LONG);
        let text = render(&mut app, w, h);
        save(&format!("usability-toast-{w}x{h}"), &text);
        assert!(text.contains("(sentinel-end)"), "{text}");
        let rect = find_hit(&app, |h| matches!(h, Hit::Toast(_))).expect("toast");
        assert!(rect.height >= 2, "{rect:?}");
        click(&mut app, rect.x + 2, rect.bottom() - 1);
        assert!(app.toasts.is_empty(), "{:?}", toast_texts(&app));
    }
    // Several on a tiny screen: none reaches the tab bar or leaves the window.
    let mut app = demo_app(30, 8);
    app.toasts.clear();
    for i in 0..4 {
        app.toast(ToastLevel::Error, format!("{i} {LONG}"));
    }
    save("usability-toasts-30x8", &render(&mut app, 30, 8));
    let rows: Vec<_> = app.hits.iter().filter(|(_, h)| matches!(h, Hit::Toast(_))).map(|(r, _)| *r).collect();
    assert!(!rows.is_empty() && rows.iter().all(|r| r.y >= 1 && r.bottom() <= 8), "{rows:?}");
}

#[test]
fn the_notification_list_shows_the_selected_one_in_full() {
    let mut app = demo_app(110, 30);
    app.notices.clear();
    app.toast(noble::app::ToastLevel::Error, LONG);
    app.run(Action::Notifications);
    let text = render(&mut app, 110, 30);
    save("usability-notification-detail-110x30", &text);
    assert!(text.contains("(sentinel-end)"), "{text}");
}

/// Text colors stay readable: a project's branch on Home and the "⏎ choose" hint on the selected Settings row.
#[test]
fn branch_names_and_row_hints_keep_their_contrast() {
    use ratatui::style::Color;
    let luminance = |c: Color| {
        let Color::Rgb(r, g, b) = c else { panic!("not an RGB color: {c:?}") };
        let channel = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
    };
    let contrast = |a, b| {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    };
    for theme in noble::theme::THEMES.iter() {
        let mut app = demo_app(160, 45);
        app.theme = theme.clone();
        let buf = render_cells(&mut app, 160, 45);
        let at = find_text(&buf, "feature/", 0).expect("an unselected project's branch");
        let branch = contrast(buf[at].fg, buf[at].bg);
        // The ratios of `theme_contrast_meets_wcag`, and the themes it allows just under them.
        let least = if ["tokyonight", "solarized", "latte"].contains(&theme.name) { 2.7 } else { 3.0 };
        assert!(branch >= least, "{}: branch {branch:.2}", theme.name);
        app.open_settings();
        let buf = render_cells(&mut app, 160, 45);
        let at = find_text(&buf, "choose", 0).expect("the hint on the selected row");
        let hint = contrast(buf[at].fg, buf[at].bg);
        let least = if ["solarized", "solarlight"].contains(&theme.name) { 4.2 } else { 4.5 };
        assert!(hint >= least, "{}: hint {hint:.2}", theme.name);
    }
}

#[test]
fn quitting_names_what_is_still_running() {
    let mut app = demo_app(110, 30);
    let body = |app: &mut App| {
        app.overlay = None;
        app.run(Action::Quit);
        let Some(Overlay::Confirm(c)) = &app.overlay else { panic!("no confirmation") };
        c.body.clone()
    };
    app.new_tab(std::env::temp_dir(), None, Some("idle".into()));
    assert_eq!(body(&mut app), "1 open terminal. Tabs reopen next time.");
    // A launcher command counts as running until its first prompt, which this test never reads.
    app.new_tab(std::env::temp_dir(), Some("echo marker-one"), Some("busy".into()));
    assert_eq!(body(&mut app), "Still running: echo marker-one. It ends when NOBLE quits. Tabs reopen next time.");
    for name in ["echo marker-two", "echo marker-three"] {
        app.new_tab(std::env::temp_dir(), Some(name), Some("busy".into()));
    }
    let text = body(&mut app);
    let want = "Still running: echo marker-one, echo marker-two (+1). They end when NOBLE quits.";
    assert!(text.starts_with(want), "{text}");
}

#[test]
fn a_menu_taller_than_the_window_scrolls_with_its_selection() {
    for (w, h) in [(60, 15), (40, 12)] {
        let mut app = demo_app(w, h);
        app.new_tab(std::env::temp_dir(), None, Some("split".into()));
        app.run(Action::SplitRight);
        render(&mut app, w, h);
        app.run(Action::PaneMenu);
        let Some(Overlay::Menu(menu)) = &app.overlay else { panic!("no menu") };
        let labels: Vec<String> = menu.items.iter().map(|i| i.label.clone()).collect();
        render(&mut app, w, h);
        let last = labels.len() - 1;
        assert!(find_hit(&app, |hit| *hit == Hit::MenuItem(last)).is_none(), "{w}x{h}: the menu must not fit");
        for (n, label) in labels.iter().enumerate() {
            let buf = render_cells(&mut app, w, h);
            let row = find_hit(&app, |hit| *hit == Hit::MenuItem(n)).unwrap_or_else(|| panic!("{w}x{h}: {label}"));
            let start: String = label.chars().take(10).collect();
            assert!(cells_text(&buf, row).contains(&start), "{w}x{h}: {label}: {}", cells_text(&buf, row));
            press(&mut app, KeyCode::Down);
        }
        save(&format!("usability-menu-{w}x{h}"), &render(&mut app, w, h));
        // The wheel moves the selection too, and a click runs the row under it.
        let selected = |app: &App| match &app.overlay {
            Some(Overlay::Menu(m)) => m.selected,
            _ => panic!("no menu"),
        };
        let before = selected(&app);
        mouse(&mut app, MouseEventKind::ScrollUp, 1, 1);
        assert_eq!(selected(&app), before.saturating_sub(1), "{w}x{h}");
        render(&mut app, w, h);
        let shown = selected(&app);
        let row = find_hit(&app, |hit| *hit == Hit::MenuItem(shown)).expect("the selected row");
        click(&mut app, row.x + 2, row.y);
        assert!(!matches!(app.overlay, Some(Overlay::Menu(_))), "{w}x{h}: the click ran the row");
    }
}

#[test]
fn alt_shortcuts_are_not_typed_into_text_fields() {
    let alt = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::ALT);
    let mut app = demo_app(110, 30);
    app.run(Action::Palette);
    app.on_key(alt('x'));
    let Some(Overlay::Palette(p)) = &app.overlay else { panic!("no palette") };
    assert_eq!(p.query, "");
    app.on_key(alt('p'));
    assert!(app.overlay.is_none(), "the key that opens the palette closes it");

    app.new_tab(std::env::temp_dir(), None, Some("one".into()));
    app.new_tab(std::env::temp_dir(), None, Some("two".into()));
    app.run(Action::Search);
    app.on_key(alt('1'));
    assert!(app.search.is_none(), "a shortcut closes the search");
    assert_eq!(app.view, View::Term(0));

    app.run(Action::RenameTab);
    let value = |app: &App| match &app.overlay {
        Some(Overlay::Prompt(p)) => p.value.clone(),
        _ => panic!("no prompt"),
    };
    let before = value(&app);
    app.on_key(alt('x'));
    assert_eq!(value(&app), before);
    // AltGr (Ctrl+Alt, Windows only) still types; elsewhere the same keys are a shortcut.
    app.on_key(KeyEvent::new(KeyCode::Char('@'), KeyModifiers::CONTROL | KeyModifiers::ALT));
    let typed_at = if cfg!(windows) { "@" } else { "" };
    assert_eq!(value(&app), format!("{before}{typed_at}"));
}

#[test]
fn an_unbound_prefix_key_names_the_key_that_shows_the_keys() {
    let mut app = demo_app(110, 30);
    let unbound = |app: &mut App| {
        app.toasts.clear();
        app.on_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
        press(app, KeyCode::Char('g'));
        toast_texts(app)
    };
    assert_eq!(unbound(&mut app), ["ctrl+a g is not bound · ctrl+a ? for keys"]);
    app.new_tab(std::env::temp_dir(), None, Some("t".into()));
    assert_eq!(unbound(&mut app), ["ctrl+a g is not bound · ctrl+a ? for keys"]);
}

#[test]
fn command_block_actions_without_a_terminal_say_what_to_do() {
    let mut app = demo_app(110, 30);
    for action in [Action::PrevCommand, Action::NextCommand, Action::CopyLastOutput, Action::SendLastOutput] {
        app.toasts.clear();
        app.run(action);
        assert_eq!(toast_texts(&app), ["no pane here — open a terminal tab first"], "{action:?}");
    }
}

#[test]
fn the_welcome_card_says_where_its_keys_work() {
    let mut app = demo_app(110, 30);
    app.show_welcome();
    let text = render(&mut app, 110, 30);
    save("usability-welcome-110x30", &text);
    assert!(text.contains("THEN, ON HOME"), "{text}");
}

#[test]
fn the_settings_filter_looks_in_sections_and_descriptions() {
    let mut app = demo_app(110, 30);
    app.ai_installed = vec!["claude"];
    app.open_settings();
    let mut filtered = |query: &str| {
        press(&mut app, KeyCode::Char('/'));
        typed(&mut app, query);
        let items = app.settings_items();
        press(&mut app, KeyCode::Esc);
        items
    };
    for (query, key) in [("quota", SettingKey::AiWarn), ("session", SettingKey::Restore)] {
        let items = filtered(query);
        assert!(items.contains(&SettingItem::Setting(key)), "{query}: {items:?}");
    }
    for query in ["notification", "alert", "bell", "launcher", "shortcut", "keyboard", "mouse", "osc"] {
        assert!(!filtered(query).is_empty(), "{query}");
    }
}

#[test]
fn the_hooks_popup_says_it_edits_the_agents_settings() {
    let mut app = demo_app(110, 30);
    app.agents_found = vec![noble::hooks::Agent::Claude];
    app.open_settings();
    app.activate_setting(SettingItem::Setting(SettingKey::AgentHooks), 1);
    let text = render(&mut app, 110, 30);
    save("usability-hooks-note-110x30", &text);
    assert!(text.contains("Adds NOBLE's hooks to each agent's settings (backup kept)"), "{text}");
    for (w, h) in SIZES {
        assert_no_doubled_frame(&render(&mut app, w, h));
    }
}

#[test]
fn the_inbox_numbers_a_pane_as_its_title_does() {
    let mut app = demo_app(120, 34);
    let command = fake_agent(&app.shell, "Claude Code");
    app.new_tab(std::env::temp_dir(), Some(&command), Some("work".into()));
    let pane = app.tabs[0].focus;
    app.run(Action::SplitRight);
    app.run(Action::Bridge);
    let record = hook_rec(noble::hooks::PERMISSION_REQUEST, noble::util::unix_now(), 0);
    app.apply_hook_records([(pane, record)].into());
    app.run(Action::AgentInbox);
    let text = render(&mut app, 120, 34);
    save("usability-inbox-split-120x34", &text);
    assert!(text.contains(&format!("· #{pane}")) && !text.contains("pane 1/2"), "{text}");
}

#[test]
fn a_filtered_process_list_counts_once_on_its_frame() {
    let mut app = demo_app(110, 30);
    app.run(Action::System);
    press(&mut app, KeyCode::Char('/'));
    typed(&mut app, "code");
    let text = render(&mut app, 110, 30);
    save("usability-system-filter-110x30", &text);
    assert!(text.contains("1/312 · sort") && !text.contains("1 match"), "{text}");
}
