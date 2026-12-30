//! Tab strip, tab menus and tab actions.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use noble::app::{App, View};
use noble::event::AppEvent;
use noble::keys::Action;
use noble::store::{SavedTab, Workspace};
use noble::term::layout::SavedNode;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::common::*;

/// When a background tab sends a notification a ◆ appears on it and clears when opened.
#[test]
fn background_tab_notification_marks_tab() {
    let mut app = demo_app(110, 30);
    app.new_tab(std::env::temp_dir(), None, Some("worker".into()));
    app.new_tab(std::env::temp_dir(), None, Some("front".into()));
    assert_eq!(app.view, View::Term(1));
    std::thread::sleep(Duration::from_millis(800));
    app.pump();
    let worker = app.tabs[0].focus;
    {
        let pane = &app.panes[&worker];
        pane.parser().process(b"\x1b]9;Build finished\x07");
        pane.dirty.store(true, std::sync::atomic::Ordering::Release);
    }
    app.handle(AppEvent::PtyOutput);
    assert!(app.tabs[0].alert.is_some());
    assert!(app.outer_bell);
    // The same message is queued for the outer terminal's desktop notification (OSC 9 / 777).
    assert!(app.outer_notice.as_deref().is_some_and(|t| t.contains("Build finished")), "{:?}", app.outer_notice);
    assert!(app.toasts.iter().any(|t| t.text.contains("Build finished")), "toast missing");
    let text = render(&mut app, 110, 30);
    save("terminal-alert-110x30", &text);
    assert!(text.lines().next().unwrap().contains('◆'), "{text}");
    app.run(Action::GoTab(1));
    app.tick();
    assert!(app.tabs[0].alert.is_none());
    app.run(Action::CloseTab);
    app.run(Action::CloseTab);
}

#[test]
fn context_menus_on_tabs_and_panes() {
    use crossterm::event::{MouseButton, MouseEventKind};
    use noble::app::{Hit, Overlay};
    let mut app = demo_app(110, 30);
    app.new_tab(std::env::temp_dir(), None, Some("menu".into()));
    render(&mut app, 110, 30);
    let title = find_hit(&app, |h| matches!(h, Hit::PaneTitle(_))).expect("pane title");
    mouse(&mut app, MouseEventKind::Down(MouseButton::Right), title.x + 3, title.y);
    assert!(matches!(app.overlay, Some(Overlay::Menu(_))));
    let text = render(&mut app, 110, 30);
    save("menu-pane-110x30", &text);
    assert!(text.contains("Search scrollback") && text.contains("Open in VS Code"), "{text}");
    let split = app
        .hits
        .iter()
        .find_map(|(r, h)| match h {
            Hit::MenuItem(i) => match &app.overlay {
                Some(Overlay::Menu(m)) if m.items[*i].label == "Split right" => Some(*r),
                _ => None,
            },
            _ => None,
        })
        .expect("split item");
    click(&mut app, split.x + 2, split.y);
    assert!(app.overlay.is_none());
    assert_eq!(app.tabs[0].panes().len(), 2);
    // Tab menu: pick "Close tab" with the keyboard.
    render(&mut app, 110, 30);
    let tab = find_hit(&app, |h| *h == Hit::Tab(app.tabs[0].id)).unwrap();
    mouse(&mut app, MouseEventKind::Down(MouseButton::Right), tab.x + 1, tab.y);
    save("menu-tab-110x30", &render(&mut app, 110, 30));
    let n = match &app.overlay {
        Some(Overlay::Menu(m)) => m.items.len(),
        _ => panic!("tab menu not open"),
    };
    for _ in 0..n - 1 {
        app.on_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    }
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    // The tab has two panes: the menu's close asks first.
    assert!(matches!(app.overlay, Some(noble::app::Overlay::Confirm(_))));
    app.on_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE));
    assert!(app.tabs.is_empty());
    // The menu does not overflow even on a small screen.
    app.new_tab(std::env::temp_dir(), None, Some("tiny".into()));
    let id = app.tabs[0].focus;
    app.open_pane_menu(id, 28, 7);
    render(&mut app, 30, 8);
    app.overlay = None;
    app.run(Action::CloseTab);
}

/// Closing a pane or a tab is set apart in its menu: a rule above the item and the label in the critical color.
#[test]
fn close_items_are_set_apart_in_the_menus() {
    use noble::app::{Hit, Overlay};
    let mut app = demo_app(110, 30);
    app.new_tab(std::env::temp_dir(), None, Some("close".into()));
    let pane = app.tabs[0].focus;
    let check = |app: &mut App, label: &str| {
        let Some(Overlay::Menu(m)) = &app.overlay else { panic!("{label}: menu not open") };
        let i = m.items.iter().position(|it| it.label == label).unwrap_or_else(|| panic!("no {label}"));
        assert!(m.items[i].sep && m.items[i].danger, "{label} is a rule and a danger item");
        let buf = render_cells(app, 110, 30);
        let row = find_hit(app, |h| *h == Hit::MenuItem(i)).expect("item row");
        assert_eq!(buf[(row.x, row.y - 1)].symbol(), "─", "{label}: a rule above it");
        assert_eq!(buf[(row.x + 2, row.y)].fg, app.theme.crit, "{label}: critical color");
    };
    app.open_pane_menu(pane, 10, 5);
    check(&mut app, "Close pane");
    app.open_tab_menu(0, 10, 5);
    check(&mut app, "Close tab");
}

/// Reordering tabs by dragging and renaming them with a double click.
#[test]
fn tabs_drag_and_rename() {
    use crossterm::event::{MouseButton, MouseEventKind};
    use noble::app::{Hit, Overlay};
    let mut app = demo_app(110, 30);
    // Every tab opens in the same folder: keep the names they were opened with to tell them apart.
    app.cfg.terminal.tab_follows_cwd = false;
    app.new_tab(std::env::temp_dir(), None, Some("first".into()));
    app.new_tab(std::env::temp_dir(), None, Some("second".into()));
    render(&mut app, 110, 30);
    let t0 = find_hit(&app, |h| *h == Hit::Tab(app.tabs[0].id)).unwrap();
    let t1 = find_hit(&app, |h| *h == Hit::Tab(app.tabs[1].id)).unwrap();
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), t0.x + 1, t0.y);
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), t1.x + 2, t1.y);
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), t1.x + 2, t1.y);
    assert_eq!(app.tabs[0].origin, "second");
    assert_eq!(app.tabs[1].origin, "first");
    assert_eq!(app.view, View::Term(1), "the dragged tab stays active");
    render(&mut app, 110, 30);
    let active = find_hit(&app, |h| *h == Hit::Tab(app.tabs[1].id)).unwrap();
    click(&mut app, active.x + 1, active.y);
    click(&mut app, active.x + 1, active.y);
    assert!(matches!(app.overlay, Some(Overlay::Prompt(_))), "double-click renames");
    app.overlay = None;
    app.run(Action::CloseTab);
    app.run(Action::CloseTab);
    // Tabs of different widths: the short one only moves once the pointer is far enough into the long
    // one to stay over it afterwards, and it does not swap back and forth (jitter).
    app.new_tab(std::env::temp_dir(), None, Some("a".into()));
    app.new_tab(std::env::temp_dir(), None, Some("a-much-longer-tab".into()));
    render(&mut app, 110, 30);
    let short = find_hit(&app, |h| *h == Hit::Tab(app.tabs[0].id)).unwrap();
    let long = find_hit(&app, |h| *h == Hit::Tab(app.tabs[1].id)).unwrap();
    let drag = |app: &mut App, x: u16| mouse(app, MouseEventKind::Drag(MouseButton::Left), x, short.y);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), short.x + 1, short.y);
    drag(&mut app, long.x + 1);
    assert_eq!(app.tabs[0].origin, "a", "too early: it would land back on the long tab");
    drag(&mut app, long.right() - 1);
    assert_eq!(app.tabs[1].origin, "a", "moved past the long tab");
    // More drag events before the next frame (stale rects) change nothing.
    drag(&mut app, long.x + 1);
    drag(&mut app, long.right() - 1);
    assert_eq!(app.tabs[1].origin, "a");
    render(&mut app, 110, 30);
    drag(&mut app, short.x + 1);
    assert_eq!(app.tabs[0].origin, "a", "and back to the front");
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), short.x + 1, short.y);
    app.run(Action::CloseTab);
    app.run(Action::CloseTab);
}

/// Closing a split tab keeps it: `reopen_tab` brings its panes back in their directories, at the old
/// index and focused, and the palette lists the action only while there is something to reopen. With
/// nothing to reopen it says so; a shell that exits on its own is not kept.
#[test]
fn closed_tab_reopens_with_its_panes() {
    use noble::term::layout::Dir;
    let has_reopen = |app: &App| app.palette_items().iter().any(|i| i.title == "Reopen Closed Tab");
    let base = std::env::temp_dir().join(format!("noble-reopen-{}", std::process::id()));
    let (alpha, beta) = (base.join("alpha"), base.join("beta"));
    std::fs::create_dir_all(&alpha).unwrap();
    std::fs::create_dir_all(&beta).unwrap();

    let mut app = demo_app(110, 30);
    assert_eq!(app.keymap.prefix_key(Action::ReopenTab).as_deref(), Some("T"), "prefix T is free");
    app.new_tab(std::env::temp_dir(), None, Some("first".into()));
    let layout = SavedNode::Split {
        dir: Dir::Row,
        ratio: 0.5,
        a: Box::new(SavedNode::Leaf { cwd: alpha.display().to_string(), launch: None, resume: None }),
        b: Box::new(SavedNode::Leaf { cwd: beta.display().to_string(), launch: None, resume: None }),
    };
    let ws = Workspace {
        name: "split".into(),
        saved_at: 0,
        tabs: vec![SavedTab { name: Some("grid".into()), origin: "grid".into(), layout, focus: 1 }],
        ..Default::default()
    };
    assert_eq!(app.open_workspace(&ws), 1);
    app.view = View::Term(1);
    let dirs = |app: &App| -> Vec<PathBuf> { app.tabs[1].panes().iter().map(|id| app.panes[id].cwd()).collect() };
    let before = dirs(&app);
    assert_eq!(before, vec![alpha.clone(), beta.clone()]);
    assert!(!has_reopen(&app), "nothing closed yet");

    app.run(Action::CloseTab);
    app.on_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE));
    assert_eq!(app.tabs.len(), 1, "the split tab closed");
    let key = app.keymap.hint(Action::ReopenTab).expect("T is bound");
    let hint = format!("tab closed · {key} reopens it");
    assert!(
        app.toasts.iter().any(|t| t.text == hint),
        "toast {hint:?}: {:?}",
        app.toasts.iter().map(|t| &t.text).collect::<Vec<_>>()
    );
    assert!(has_reopen(&app), "listed once a tab can come back");

    app.run(Action::ReopenTab);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(app.view, View::Term(1), "back at its old index and focused");
    assert_eq!(app.tabs[1].panes().len(), 2, "same number of panes");
    assert_eq!(dirs(&app), before, "same directories in the same order");
    assert_eq!(app.tabs[1].focus, app.tabs[1].panes()[1], "the saved focus comes back");
    assert_eq!(app.tabs[1].name.as_deref(), Some("grid"));
    assert!(!has_reopen(&app), "history is used up");
    let text = render(&mut app, 110, 30);
    save("reopened-tab-110x30", &text);

    app.run(Action::ReopenTab);
    assert!(app.toasts.iter().any(|t| t.text == "no closed tab to reopen"), "empty history says so");

    // A used shell that exits on its own (e.g. `exit` or Ctrl+D) closes its tab without keeping it.
    app.new_tab(std::env::temp_dir(), None, Some("gone".into()));
    let id = app.tabs.last().unwrap().focus;
    app.panes[&id].used.set(true);
    let (tabs, kept) = (app.tabs.len(), app.closed_tabs.len());
    app.handle(AppEvent::PtyExit(id, Some(noble::pty::ExitStatus::with_exit_code(0))));
    assert_eq!(app.tabs.len(), tabs - 1, "the exited shell's tab closed");
    assert_eq!(app.closed_tabs.len(), kept, "an exit is not a close the user made");
    std::fs::remove_dir_all(&base).ok();
}

/// A tab menu or rename prompt names its tab by its stable id, not by index: when another tab closes
/// (its shell exits) while the menu is open, the command still hits the tab it was opened for,
/// and once every tab is gone nothing panics.
#[test]
fn tab_menu_and_prompt_survive_tabs_closing() {
    use noble::app::{MenuCmd, Overlay};
    let mut app = demo_app(110, 30);
    // A shell can fail to start on a loaded CI runner (macOS once): it is tried again rather than leaving fewer tabs.
    for name in ["first", "second", "third"] {
        let want = app.tabs.len() + 1;
        for _ in 0..5 {
            app.new_tab(std::env::temp_dir(), None, Some(name.into()));
            if app.tabs.len() == want {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        assert_eq!(app.tabs.len(), want, "the {name} tab did not start: {:?}", toast_texts(&app));
    }
    let first = app.tabs[0].focus;
    let menu_cmd = |app: &App, label: &str| match &app.overlay {
        Some(Overlay::Menu(m)) => m.items.iter().find(|i| i.label.starts_with(label)).map(|i| i.cmd.clone()),
        _ => None,
    };

    // Rename: the menu for "third" (index 2) is open when "first" exits; "third" is index 1 now.
    let ok = Some(noble::pty::ExitStatus::with_exit_code(0));
    app.open_tab_menu(2, 5, 5);
    let rename = menu_cmd(&app, "Rename").expect("rename item");
    app.panes[&first].used.set(true);
    app.handle(AppEvent::PtyExit(first, ok.clone()));
    assert_eq!(app.tabs.len(), 2);
    app.run_menu(rename);
    let Some(Overlay::Prompt(mut prompt)) = app.overlay.take() else { panic!("no rename prompt") };
    prompt.value = "renamed".into();
    app.submit_prompt(prompt);
    assert_eq!(app.tabs[1].name.as_deref(), Some("renamed"));
    assert_eq!(app.tabs[0].name, None, "the wrong tab was renamed");

    // A rename prompt whose tab closes meanwhile is dropped, not applied to a neighbour.
    app.run(Action::GoTab(1));
    app.run(Action::RenameTab);
    let Some(Overlay::Prompt(mut prompt)) = app.overlay.take() else { panic!("no rename prompt") };
    let gone = app.tabs[0].focus;
    app.panes[&gone].used.set(true);
    app.handle(AppEvent::PtyExit(gone, ok.clone()));
    prompt.value = "late".into();
    app.submit_prompt(prompt);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].name.as_deref(), Some("renamed"), "the prompt renamed another tab");

    // Close tab and move tab: the menu was opened for a tab that is gone by the time it runs.
    app.new_tab(std::env::temp_dir(), None, Some("extra".into()));
    let (keep, extra, extra_tab) = (app.tabs[0].focus, app.tabs[1].focus, app.tabs[1].id);
    app.open_tab_menu(0, 5, 5);
    let (mv, close) = (menu_cmd(&app, "Move right").expect("move item"), menu_cmd(&app, "Close").expect("close"));
    app.panes[&keep].used.set(true);
    app.handle(AppEvent::PtyExit(keep, ok.clone()));
    assert_eq!(app.tabs.len(), 1);
    app.run_menu(mv);
    assert_eq!(app.tabs[0].focus, extra, "moving a vanished tab changed the rest");
    app.run_menu(close);
    assert_eq!(app.tabs.len(), 1, "a vanished tab's close command closed another tab");

    // Every tab gone: the queued commands do nothing (a clamp into an empty list used to panic).
    app.panes[&extra].used.set(true);
    app.handle(AppEvent::PtyExit(extra, ok));
    assert!(app.tabs.is_empty());
    app.run_menu(MenuCmd::MoveTab(extra_tab, 1));
    app.run_menu(MenuCmd::CloseTab(extra_tab));
    app.run_menu(MenuCmd::RenameTab(extra_tab));
    assert!(app.overlay.is_none());
}

/// A folder whose name contains " · " keeps its whole name as the tab title.
#[test]
fn tab_title_keeps_folder_names_with_separator() {
    let mut app = demo_app(110, 30);
    app.cfg.terminal.tab_follows_cwd = false;
    app.new_tab(std::env::temp_dir(), None, Some("proj · notes".into()));
    assert_eq!(app.tab_title(0), "proj · notes");
    // A launcher tab keeps naming what runs while it runs.
    app.new_tab(std::env::temp_dir(), Some("echo hi"), Some("proj · notes · claude".into()));
    assert_eq!(app.tab_title(1), "proj · notes · claude");
}

/// The tab strip leads each tab's title with the most urgent agent state among its panes:
/// ◆ needs you, ● your turn, a spinner (or "…") while working, ○ unknown.
#[test]
fn tab_strip_shows_agent_dots() {
    let mut app = demo_app(120, 30);
    set_power(&mut app, true);
    app.new_tab(std::env::temp_dir(), None, None);
    app.run(Action::SplitRight);
    let (a, b) = (app.tabs[0].panes()[0], app.tabs[0].panes()[1]);
    app.new_tab(std::env::temp_dir(), None, None);
    let c = app.tabs[1].focus;
    app.new_tab(std::env::temp_dir(), None, None);
    for (tab, name) in app.tabs.iter_mut().zip(["first", "second", "third"]) {
        tab.name = Some(name.into());
    }
    let now = noble::util::unix_now();
    // Tab 1: one pane finished and one needs you, so ◆. Tab 2: working.
    app.view = View::Term(2);
    app.take_dirty();
    app.apply_hook_records(
        [(a, hook_rec("stop", now, 0)), (b, hook_rec("notification", now, 0)), (c, hook_rec("prompt", now, 0))].into(),
    );
    assert!(app.take_dirty(), "the dots of other tabs changed");
    let (text, buf) = render_buf(&mut app, 120, 30);
    save("tabs-agent-dots-120x30", &text);
    let top = text.lines().next().unwrap().to_string();
    assert!(top.contains(" ◆ first"), "{top}");
    // No working pane is visible (tab 3 is shown): the working dot is static.
    assert!(top.contains(" … second"), "{top}");
    assert!(top.contains("▌3 third ×▐") && !top.contains('○'), "{top}");
    // The agent dot already says "needs you": the notice does not repeat as a marker.
    assert_eq!(top.matches('◆').count(), 1, "{top}");
    assert!(idle_redraw(&app), "a working agent in a hidden tab costs nothing: {:?}", app.redraw_after());
    let x = (0..120).find(|x| buf[(*x, 0)].symbol() == "◆").unwrap();
    assert_eq!(buf[(x, 0)].fg, app.theme.warn);
    // Showing the working tab: its dot spins with the pane title while the pane shows output.
    app.view = View::Term(1);
    let top = render(&mut app, 120, 30).lines().next().unwrap().to_string();
    assert!(top.contains("▌2 … second"), "a silent working pane does not spin: {top}");
    assert!(idle_redraw(&app), "{:?}", app.redraw_after());
    app.panes.get_mut(&c).unwrap().last_output = Some(Instant::now());
    let top = render(&mut app, 120, 30).lines().next().unwrap().to_string();
    assert!(top.chars().any(|ch| SPIN.contains(ch)), "{top}");
    assert!(app.redraw_after().unwrap() <= Duration::from_millis(150));
    // The finished pane alone: ●.
    app.apply_hook_records([(a, hook_rec("stop", now, 0)), (c, hook_rec("prompt", now, 0))].into());
    let top = render(&mut app, 120, 30).lines().next().unwrap().to_string();
    assert!(top.contains(" ● first"), "{top}");
    // Small sizes keep the strip within bounds.
    for (w, h) in [(80, 24), (60, 20), (30, 8)] {
        let text = render(&mut app, w, h);
        save(&format!("tabs-agent-dots-{w}x{h}"), &text);
        assert!(text.lines().next().unwrap().chars().count() <= w as usize);
    }
    for _ in 0..3 {
        app.view = View::Term(0);
        app.run(Action::CloseTab);
    }
}

/// Opens a tab with a fixed name (the automatic name is the folder).
/// A shell that cannot start (seen once on a loaded macOS runner) fails with the reason NOBLE shows as a toast, rather
/// than with an `unwrap` on the missing tab.
fn named_tab(app: &mut App, name: &str) {
    let opened = app.new_tab(std::env::temp_dir(), None, None);
    assert!(opened, "the tab '{name}' did not open: {:?}", app.toasts.iter().map(|t| &t.text).collect::<Vec<_>>());
    app.tabs.last_mut().unwrap().name = Some(name.into());
}

/// The top bar's tab markers say what happened in a background tab: ◆ notice, ✗ failed command,
/// ✓ long command done, • output. The marker has its own cell after the title.
#[test]
fn tab_markers_are_typed() {
    use noble::term::TabAlert;
    let mut app = demo_app(120, 30);
    for name in ["notice", "failed", "done", "quiet", "active"] {
        named_tab(&mut app, name);
    }
    app.tabs[0].raise(TabAlert::Notice);
    app.tabs[1].raise(TabAlert::Failed);
    app.tabs[2].raise(TabAlert::Done);
    app.tabs[3].activity = true;
    assert_eq!(app.view, View::Term(4));
    let (text, buf) = render_buf(&mut app, 120, 30);
    save("tabs-markers-120x30", &text);
    let top = text.lines().next().unwrap().to_string();
    for row in ["notice ◆", "failed ✗", "done ✓", "quiet •"] {
        assert!(top.contains(row), "{row}: {top}");
    }
    // Only the active tab shows its close button; the others leave that cell blank.
    assert_eq!(top.matches('×').count(), 1, "{top}");
    let th = &app.theme;
    let color = |glyph: &str| {
        let x = (0..120u16).find(|x| buf[(*x, 0)].symbol() == glyph).unwrap();
        buf[(x, 0)].fg
    };
    assert_eq!(color("◆"), th.warn);
    assert_eq!(color("✗"), th.crit);
    assert_eq!(color("✓"), th.ok);
    assert_eq!(color("•"), th.accent2);
    // Nothing overwrites the title's last letter, and the active tab has no marker.
    assert!(top.contains("notice") && top.contains("▌5 active ×▐"), "{top}");
    // Priority: a notice or failure beats a finished command, which beats plain output; less urgent
    // events never replace a more urgent one.
    let t = &mut app.tabs[3];
    t.raise(TabAlert::Done);
    t.raise(TabAlert::Failed);
    t.raise(TabAlert::Done);
    assert_eq!(t.alert, Some(TabAlert::Failed));
    t.raise(TabAlert::Notice);
    t.raise(TabAlert::Failed);
    assert_eq!(t.alert, Some(TabAlert::Notice));
    app.tabs[3].alert = Some(TabAlert::Done);
    let top = render(&mut app, 120, 30).lines().next().unwrap().to_string();
    assert!(top.contains("quiet ✓") && !top.contains("quiet •"), "{top}");
    // The whole row stays inside the screen at small sizes.
    for (w, h) in [(80, 24), (60, 20), (40, 12), (30, 8)] {
        let text = render(&mut app, w, h);
        save(&format!("tabs-markers-{w}x{h}"), &text);
        let top = text.lines().next().unwrap().to_string();
        assert!(top.chars().count() <= w as usize);
        // The active tab is never summarized into a chip: the window slides to include it.
        if (w, h) == (80, 24) || (w, h) == (60, 20) {
            assert!(top.contains("active ×▐"), "{w}x{h}: {top}");
        }
        for (r, _) in app.hits.iter().filter(|(r, h)| r.y == 0 && matches!(h, noble::app::Hit::Tab(_))) {
            assert!(r.right() <= w, "{w}x{h}: {r:?}");
        }
    }
    // Visiting a tab clears its marker.
    app.run(Action::GoTab(1));
    app.tick();
    assert!(app.tabs[0].alert.is_none() && !app.tabs[0].activity);
    let top = render(&mut app, 120, 30).lines().next().unwrap().to_string();
    assert!(!top.contains("notice ◆"), "{top}");
    for _ in 0..5 {
        app.run(Action::CloseTab);
    }
}

/// Whether a top strip row shows the small clock ("HH:MM").
fn has_small_clock(row: &str) -> bool {
    row.chars().collect::<Vec<_>>().windows(5).any(|w| {
        w[0].is_ascii_digit() && w[1].is_ascii_digit() && w[2] == ':' && w[3].is_ascii_digit() && w[4].is_ascii_digit()
    })
}

/// The window of terminal tabs always contains the active one: tabs before it are summarized as "‹N"
/// (a palette button like "+N"), tabs after it as "+N", and the hit rects stay on the screen.
#[test]
fn active_tab_stays_in_the_strip() {
    use noble::app::Hit;
    let mut app = demo_app(80, 24);
    for i in 0..9 {
        named_tab(&mut app, &format!("t{i}"));
    }
    for (w, h) in [(80, 24), (60, 20)] {
        for active in [8, 4, 0] {
            app.view = View::Term(active);
            let text = render(&mut app, w, h);
            let top = text.lines().next().unwrap().to_string();
            let name = format!("▌t{active} ×▐");
            assert!(top.contains(&name), "{w}x{h} tab {active}: {top}");
            for (r, _) in app.hits.iter().filter(|(r, _)| r.y == 0) {
                assert!(r.right() <= w, "{w}x{h}: {r:?}");
            }
            let tab = find_hit(&app, |h| *h == Hit::Tab(app.tabs[active].id)).expect("active tab hit");
            assert!(tab.right() <= w);
            if active == 8 {
                // Tabs before the window: a left chip that opens the palette, and no right chip.
                assert!(top.contains('‹') && !top.contains('›'), "{top}");
                let (_, buf) = render_buf(&mut app, w, h);
                let chip = find_hit(&app, |h| *h == Hit::HiddenTabs).expect("‹N chip");
                assert!(cells_text(&buf, chip).trim_start().starts_with('‹'), "{top}");
                click(&mut app, chip.x, chip.y);
                assert!(matches!(app.overlay, Some(noble::app::Overlay::Palette(_))));
                app.overlay = None;
            }
        }
    }
    // A tab in the middle shows both chips (with fixed tabs collapsed to glyphs, 60x20 hides tabs on both sides).
    app.view = View::Term(4);
    let top = render(&mut app, 60, 20).lines().next().unwrap().to_string();
    assert!(top.contains('‹') && top.contains('›') && top.contains("▌t4 ×▐"), "{top}");
    for _ in 0..9 {
        app.run(Action::CloseTab);
    }
}

/// Home has the big clock, so the top strip shows no small one there (the tabs get the room); the
/// other screens keep it. Compact widths draw the fixed Home and System tabs as one glyph each.
#[test]
fn top_strip_clock_and_compact_fixed_tabs() {
    use noble::app::Hit;
    let mut app = demo_app(120, 30);
    named_tab(&mut app, "work");
    app.view = View::Bridge;
    let home = render(&mut app, 120, 30).lines().next().unwrap().to_string();
    assert!(!has_small_clock(&home) && home.contains(" Home ") && home.contains("Settings"), "{home}");
    app.view = View::Term(0);
    let term = render(&mut app, 120, 30).lines().next().unwrap().to_string();
    assert!(has_small_clock(&term), "{term}");
    // Wide: the words. Compact (under 80 columns): one glyph each, hit rects over the glyph.
    app.view = View::Bridge;
    let wide = render(&mut app, 80, 24).lines().next().unwrap().to_string();
    assert!(wide.contains(" Home ") && wide.contains(" System "), "{wide}");
    let (text, buf) = render_buf(&mut app, 60, 20);
    let compact = text.lines().next().unwrap().to_string();
    assert!(compact.contains(" ⌂ ") && compact.contains(" ▤ "), "{compact}");
    assert!(!compact.contains("Home") && !compact.contains("System"), "{compact}");
    for (hit, glyph) in [(Hit::TabBridge, "⌂"), (Hit::TabSystem, "▤")] {
        let r = find_hit(&app, |h| *h == hit).expect("fixed tab hit");
        assert_eq!(r.width, 3, "{r:?}");
        assert_eq!(cells_text(&buf, r).trim(), glyph, "{compact}");
    }
}

/// A command that ends in a background tab leaves ✗ (non-zero exit code) or ✓ (a long one that worked);
/// a quick success leaves no marker, and only a failure that took a while raises a toast.
#[test]
fn background_command_result_marks_tab() {
    use noble::term::TabAlert;
    let mut app = demo_app(110, 30);
    named_tab(&mut app, "worker");
    named_tab(&mut app, "front");
    std::thread::sleep(Duration::from_millis(800));
    app.pump();
    let worker = app.tabs[0].focus;
    let ms = Duration::from_millis;
    // Finishes a command typed at the prompt `ago` ago with the exit code `code`.
    let finish = |app: &mut App, ago: Duration, code: i32, typed: bool| {
        {
            let pane = app.panes.get_mut(&worker).unwrap();
            pane.prompted = true;
            pane.edited = typed;
            pane.command_started = Some(std::time::Instant::now() - ago);
            pane.parser().process(format!("\x1b]133;D;{code}\x07").as_bytes());
            pane.dirty.store(true, std::sync::atomic::Ordering::Release);
        }
        app.toasts.clear();
        app.handle(AppEvent::PtyOutput);
    };
    let reset = |app: &mut App| {
        app.tabs[0].alert = None;
        app.tabs[0].activity = false;
    };
    // A quick success: output only.
    finish(&mut app, ms(200), 0, true);
    assert_eq!(app.tabs[0].alert, None);
    assert!(app.tabs[0].activity && app.toasts.is_empty());
    // A quick failure: the marker, but no toast.
    reset(&mut app);
    finish(&mut app, ms(200), 1, true);
    assert_eq!(app.tabs[0].alert, Some(TabAlert::Failed));
    assert!(app.toasts.is_empty(), "{:?}", app.toasts.iter().map(|t| &t.text).collect::<Vec<_>>());
    let top = render(&mut app, 110, 30).lines().next().unwrap().to_string();
    assert!(top.contains("worker ✗") && top.matches('×').count() == 1, "{top}");
    // A long success: ✓ and a toast.
    reset(&mut app);
    finish(&mut app, Duration::from_secs(3600), 0, true);
    assert_eq!(app.tabs[0].alert, Some(TabAlert::Done));
    assert!(app.toasts.iter().any(|t| t.text.contains("done in")), "toast missing");
    let top = render(&mut app, 110, 30).lines().next().unwrap().to_string();
    assert!(top.contains("worker ✓") && top.matches('×').count() == 1, "{top}");
    // A long failure: ✗ with its code in the toast.
    reset(&mut app);
    finish(&mut app, Duration::from_secs(3600), 2, true);
    assert_eq!(app.tabs[0].alert, Some(TabAlert::Failed));
    assert!(app.toasts.iter().any(|t| t.text.contains("failed (exit 2)")), "toast missing");
    // A command that was not typed (a launcher command, the first prompt) never counts as failed.
    reset(&mut app);
    finish(&mut app, ms(200), 1, false);
    assert_eq!(app.tabs[0].alert, None);
    // A notice beats a failure on the same tab.
    finish(&mut app, ms(200), 1, true);
    app.tabs[0].raise(TabAlert::Notice);
    assert_eq!(app.tabs[0].alert, Some(TabAlert::Notice));
    app.run(Action::CloseTab);
    app.run(Action::CloseTab);
}

/// A split tab shows its pane count ("⊞2") when the strip has room; compact mode keeps it for the
/// active tab only. The active tab has edge bars and hovering a tab still highlights it.
#[test]
fn tab_strip_split_count_and_active_edges() {
    use noble::app::Hit;
    assert_eq!(unicode_width::UnicodeWidthStr::width("⊞"), 1);
    let mut app = demo_app(120, 30);
    named_tab(&mut app, "one");
    app.run(Action::SplitRight);
    app.run(Action::SplitDown);
    named_tab(&mut app, "two");
    app.run(Action::SplitRight);
    named_tab(&mut app, "solo");
    let (text, buf) = render_buf(&mut app, 120, 30);
    save("tabs-split-120x30", &text);
    let top = text.lines().next().unwrap().to_string();
    assert!(top.contains("one ⊞3") && top.contains("two ⊞2"), "{top}");
    assert!(top.contains("▌3 solo ×▐") && !top.contains("solo ⊞"), "{top}");
    assert_eq!(top.matches('×').count(), 1, "only the active tab shows its close button: {top}");
    // The active tab is drawn with accent edges on the base background.
    let bar = (0..120u16).find(|x| buf[(*x, 0)].symbol() == "▌").unwrap();
    assert_eq!((buf[(bar, 0)].fg, buf[(bar, 0)].bg), (app.theme.accent, app.theme.bg));
    let end = (0..120u16).find(|x| buf[(*x, 0)].symbol() == "▐").unwrap();
    assert_eq!(buf[(end, 0)].fg, app.theme.accent);
    assert!(end > bar);
    // Hover still highlights a tab, and clicks land on the right tab.
    let r = find_hit(&app, |h| *h == Hit::Tab(app.tabs[0].id)).unwrap();
    app.hover = Some((r.x + 1, 0));
    let (_, buf) = render_buf(&mut app, 120, 30);
    assert_eq!(buf[(r.x + 1, 0)].bg, app.theme.hover());
    click(&mut app, r.x + 1, 0);
    assert_eq!(app.view, View::Term(0));
    // Compact mode: only the active tab shows its count.
    let top = render(&mut app, 70, 20).lines().next().unwrap().to_string();
    assert!(top.contains("▌1 one ⊞3 ×▐") && !top.contains("two ⊞"), "{top}");
    app.view = View::Term(2);
    let top = render(&mut app, 70, 20).lines().next().unwrap().to_string();
    assert!(!top.contains('⊞'), "{top}");
    // Small sizes keep the strip within bounds.
    app.view = View::Term(0);
    for (w, h) in [(160, 45), (80, 24), (60, 20), (44, 12), (40, 12), (30, 8)] {
        let text = render(&mut app, w, h);
        save(&format!("tabs-split-{w}x{h}"), &text);
        assert!(text.lines().next().unwrap().chars().count() <= w as usize);
    }
    for _ in 0..3 {
        app.run(Action::CloseTab);
    }
}

/// Tabs that do not fit collapse into "+N"; the most urgent marker among them stays visible.
#[test]
fn hidden_tabs_summary_keeps_the_marker() {
    use noble::term::TabAlert;
    let mut app = demo_app(80, 24);
    for i in 0..12 {
        named_tab(&mut app, &format!("tab{i}"));
    }
    app.view = View::Term(0);
    app.tabs[11].raise(TabAlert::Failed);
    app.tabs[10].raise(TabAlert::Done);
    let (text, buf) = render_buf(&mut app, 80, 24);
    save("tabs-hidden-80x24", &text);
    let top = text.lines().next().unwrap().to_string();
    let shown = app.hits.iter().filter(|(r, h)| r.y == 0 && matches!(h, noble::app::Hit::Tab(_))).count();
    let chip_label = format!("✗ {}›", 12 - shown);
    assert!(top.contains(&chip_label) && !top.contains('✓'), "{top}");
    let x = (0..80u16).find(|x| buf[(*x, 0)].symbol() == "✗").unwrap();
    assert_eq!(buf[(x, 0)].fg, app.theme.crit);
    for _ in 0..12 {
        app.run(Action::CloseTab);
    }
}

/// The "+N" chip of the tab bar is a button: it opens the palette listing only the tabs, the hidden ones too.
#[test]
fn hidden_tabs_chip_opens_the_tab_list() {
    use noble::app::{Hit, Overlay, PaletteCmd};
    let mut app = demo_app(80, 24);
    for i in 0..12 {
        named_tab(&mut app, &format!("tab{i}"));
    }
    app.view = View::Term(0);
    let (text, buf) = render_buf(&mut app, 80, 24);
    let chip = find_hit(&app, |h| *h == Hit::HiddenTabs).expect("N› chip");
    assert_eq!(chip.y, 0);
    assert!(cells_text(&buf, chip).trim_end().ends_with('›'), "{text}");
    click(&mut app, chip.x, chip.y);
    let Some(Overlay::Palette(st)) = &app.overlay else { panic!("no palette: {text}") };
    assert_eq!(st.query, "");
    let listed: Vec<PaletteCmd> = st.matches.iter().map(|i| st.all[*i].cmd.clone()).collect();
    // The tab bar hides the last tabs: the palette lists all of them, and nothing else.
    assert_eq!(listed, app.tabs.iter().map(|t| PaletteCmd::GoTab(t.id)).collect::<Vec<_>>());
    assert_eq!(listed.len(), 12);
    let text = render(&mut app, 80, 24);
    save("palette-hidden-tabs-80x24", &text);
    assert!(text.contains("Tab 12: tab11"), "{text}");
}

/// A tab row of the open palette goes to its own tab, also after a tab before it closed; the row of a closed tab does
/// nothing.
#[test]
fn palette_tab_row_follows_its_tab() {
    let mut app = demo_app(110, 30);
    for name in ["alpha", "beta", "gamma"] {
        named_tab(&mut app, name);
    }
    let row = app.palette_items().into_iter().find(|i| i.title.ends_with("beta")).expect("beta row").cmd;
    app.remove_tab(0);
    app.view = View::Bridge;
    app.run_palette(row.clone());
    assert_eq!(app.view, View::Term(0));
    assert_eq!(app.tab_title(0), "beta");
    app.remove_tab(0);
    app.view = View::Bridge;
    app.run_palette(row);
    assert_eq!(app.view, View::Bridge);
    app.run(Action::CloseTab);
}

/// Only the active tab and the tab under the pointer show their close button "×". The other tabs leave the cell
/// blank, so the strip keeps its widths when the pointer moves. The blank cell stays a click target: a click on it
/// closes its tab.
#[test]
fn tab_close_button_shows_on_active_and_hovered_tab() {
    use crossterm::event::{Event, MouseEvent, MouseEventKind};
    use noble::app::Hit;
    let mut app = demo_app(120, 30);
    named_tab(&mut app, "first");
    named_tab(&mut app, "second");
    assert_eq!(app.view, View::Term(1));
    let (text, buf) = render_buf(&mut app, 120, 30);
    save("tabs-close-hover-120x30", &text);
    let top = text.lines().next().unwrap().to_string();
    assert!(top.contains("▌2 second ×▐") && top.matches('×').count() == 1, "{top}");
    let first = find_hit(&app, |h| *h == Hit::Tab(app.tabs[0].id)).expect("first tab hit");
    let second = find_hit(&app, |h| *h == Hit::Tab(app.tabs[1].id)).expect("second tab hit");
    let close =
        find_hit(&app, |h| *h == Hit::TabClose(app.tabs[0].id)).expect("the blank close cell is a click target");
    assert_eq!(cells_text(&buf, close), " ", "{top}");

    // The pointer moves onto the first tab: the move redraws, its × shows and nothing else changes.
    let moved = app.handle(AppEvent::Input(Event::Mouse(MouseEvent {
        kind: MouseEventKind::Moved,
        column: first.x + 1,
        row: 0,
        modifiers: KeyModifiers::NONE,
    })));
    assert!(moved, "a pointer move redraws the strip");
    let (text, buf) = render_buf(&mut app, 120, 30);
    save("tabs-close-hover-hovered-120x30", &text);
    let top = text.lines().next().unwrap().to_string();
    assert_eq!(top.matches('×').count(), 2, "{top}");
    assert_eq!(cells_text(&buf, close), "×", "{top}");
    assert_eq!(find_hit(&app, |h| *h == Hit::Tab(app.tabs[0].id)), Some(first), "the hovered tab keeps its width");
    assert_eq!(find_hit(&app, |h| *h == Hit::Tab(app.tabs[1].id)), Some(second), "the active tab keeps its width");

    // The pointer on the close cell itself keeps the hovered tab's "×" shown (it is part of the tab's hover).
    let moved = app.handle(AppEvent::Input(Event::Mouse(MouseEvent {
        kind: MouseEventKind::Moved,
        column: close.x,
        row: 0,
        modifiers: KeyModifiers::NONE,
    })));
    assert!(moved, "a pointer move redraws the strip");
    let (text, buf) = render_buf(&mut app, 120, 30);
    save("tabs-close-hover-on-cell-120x30", &text);
    let top = text.lines().next().unwrap().to_string();
    assert_eq!(cells_text(&buf, close), "×", "the close cell keeps its × under the pointer: {top}");
    assert_eq!(top.matches('×').count(), 2, "{top}");
    assert_eq!(find_hit(&app, |h| *h == Hit::Tab(app.tabs[0].id)), Some(first), "the hovered tab keeps its width");

    // The pointer leaves the top bar: the inactive tab's close cell is blank again.
    let moved = app.handle(AppEvent::Input(Event::Mouse(MouseEvent {
        kind: MouseEventKind::Moved,
        column: close.x,
        row: 5,
        modifiers: KeyModifiers::NONE,
    })));
    assert!(moved, "a pointer move redraws the strip");
    let (text, buf) = render_buf(&mut app, 120, 30);
    let top = text.lines().next().unwrap().to_string();
    assert_eq!(cells_text(&buf, close), " ", "{top}");
    assert_eq!(top.matches('×').count(), 1, "{top}");

    // A click on the close button closes the hovered tab.
    click(&mut app, close.x, close.y);
    assert_eq!(app.tabs.len(), 1, "the click closed the tab under the pointer");
    assert_eq!(app.tabs[0].name.as_deref(), Some("second"));
    app.run(Action::CloseTab);
}

/// A right or middle click presses no button: on a tab's close cell and on a confirmation's "y" chip it does
/// nothing, while the left click still works. (A middle click on the tab itself closes it, as in a browser.)
#[test]
fn other_mouse_buttons_press_no_buttons() {
    use crossterm::event::{MouseButton, MouseEventKind};
    use noble::app::{Confirm, ConfirmAction, Hit, Overlay};
    let mut app = demo_app(120, 30);
    named_tab(&mut app, "first");
    named_tab(&mut app, "second");
    render(&mut app, 120, 30);
    let tabs = app.tabs.len();
    let close = find_hit(&app, |h| *h == Hit::TabClose(app.tabs[0].id)).expect("close cell");
    for button in [MouseButton::Right, MouseButton::Middle] {
        for kind in [MouseEventKind::Down(button), MouseEventKind::Up(button)] {
            mouse(&mut app, kind, close.x, close.y);
        }
        assert_eq!(app.tabs.len(), tabs, "{button:?} on the close cell closed a tab");
        assert!(app.overlay.is_none(), "{button:?} opened {:?}", app.overlay.is_some());
    }
    click(&mut app, close.x, close.y);
    assert!(app.overlay.is_none() && app.tabs.len() == tabs - 1, "the left click closes the tab");

    app.overlay = Some(Overlay::Confirm(Confirm {
        title: "QUIT NOBLE".into(),
        body: "1 shell running".into(),
        yes: "quit",
        action: ConfirmAction::Quit,
    }));
    render(&mut app, 120, 30);
    let yes = find_hit(&app, |h| *h == Hit::ConfirmYes).expect("yes chip");
    for button in [MouseButton::Right, MouseButton::Middle] {
        for kind in [MouseEventKind::Down(button), MouseEventKind::Up(button)] {
            mouse(&mut app, kind, yes.x, yes.y);
        }
        assert!(!app.quit && matches!(app.overlay, Some(Overlay::Confirm(_))), "{button:?} confirmed the dialog");
    }
    click(&mut app, yes.x, yes.y);
    assert!(app.quit, "the left click confirms");
}

/// A right click does not count towards a double click: a right click and then a left click on the same cell is
/// two single clicks.
#[test]
fn right_click_is_not_part_of_a_double_click() {
    use crossterm::event::{MouseButton, MouseEventKind};
    use noble::app::Hit;
    let mut app = demo_app(120, 30);
    named_tab(&mut app, "first");
    named_tab(&mut app, "second");
    render(&mut app, 120, 30);
    let second = find_hit(&app, |h| *h == Hit::Tab(app.tabs[1].id)).expect("second tab");
    // The active tab: a double click would open the rename prompt. The right click opens the tab menu first.
    mouse(&mut app, MouseEventKind::Down(MouseButton::Right), second.x + 1, second.y);
    app.overlay = None;
    click(&mut app, second.x + 1, second.y);
    assert!(app.overlay.is_none(), "a right click then a left click is not a double click");
}

#[test]
fn pane_drag_over_a_tab_that_closed_since_the_last_frame() {
    use crossterm::event::{MouseButton, MouseEventKind};
    use noble::app::Hit;
    let (w, h) = (120, 32);
    let mut app = demo_app(w, h);
    for name in ["a", "b"] {
        let want = app.tabs.len() + 1;
        for _ in 0..5 {
            app.new_tab(std::env::temp_dir(), None, Some(name.into()));
            if app.tabs.len() == want {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        assert_eq!(app.tabs.len(), want, "the {name} tab did not start: {:?}", toast_texts(&app));
    }
    app.go_tab(1);
    app.run(Action::SplitRight);
    render(&mut app, w, h);
    let pane = app.tabs[0].focus;
    let title = find_hit(&app, |h| *h == Hit::PaneTitle(pane)).expect("pane title");
    let tab = find_hit(&app, |h| *h == Hit::Tab(app.tabs[1].id)).expect("second tab");
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), title.x + 3, title.y);
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), title.x + 10, title.y + 3);
    // The second tab's shell ends before the next frame: the hit list still names it.
    app.close_pane(app.tabs[1].focus);
    assert_eq!(app.tabs.len(), 1);
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), tab.x + 1, tab.y);
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), tab.x + 1, tab.y);
    assert_eq!(app.tabs.len(), 1);
    assert_eq!(app.tabs[0].panes().len(), 2, "the dragged pane stays where it was");
}

#[test]
fn stale_tab_close_hits_do_not_close_the_next_tab() {
    use crossterm::event::{MouseButton, MouseEventKind};
    use noble::app::Hit;
    let mut app = demo_app(120, 30);
    for name in ["a", "b", "c"] {
        named_tab(&mut app, name);
    }
    app.go_tab(2);
    render(&mut app, 120, 30);
    let b = app.tabs[1].id;
    let c = app.tabs[2].id;
    let tab = find_hit(&app, |h| *h == Hit::Tab(b)).expect("B's tab");
    let close = find_hit(&app, |h| *h == Hit::TabClose(b)).expect("B's close button");
    let focus = app.tabs[1].focus;
    app.panes[&focus].used.set(true);
    app.handle(AppEvent::PtyExit(focus, Some(noble::pty::ExitStatus::with_exit_code(0))));
    mouse(&mut app, MouseEventKind::Down(MouseButton::Middle), tab.x + 1, tab.y);
    assert_eq!(app.tabs.len(), 2, "middle click on B must not close C");
    click(&mut app, close.x, close.y);
    assert_eq!(app.tabs.len(), 2, "B's close button must not close C");
    assert_eq!(app.tabs[1].id, c);
    assert!(app.overlay.is_none());
}

/// A shell that exits right after starting without having been used stays open with its output, a clear
/// status line and keys/clicks to restart or close; a shell the user ends with input closes immediately.
#[test]
fn early_shell_exit_keeps_pane_with_restart_and_close() {
    use noble::app::Hit;
    let mut app = demo_app(110, 30);
    // Start a shell with a bad argument so it fails immediately without reaching a prompt.
    let mut bad_cfg = app.cfg.clone();
    if cfg!(windows) {
        bad_cfg.terminal.shell = "cmd.exe".into();
        bad_cfg.terminal.shell_args = vec!["/c".into(), "echo BAD_SHELL_OUTPUT & exit 2".into()];
    } else {
        bad_cfg.terminal.shell = "/bin/sh".into();
        bad_cfg.terminal.shell_args = vec!["-c".into(), "echo BAD_SHELL_OUTPUT; exit 2".into()];
    }
    app.apply_config(bad_cfg);
    app.new_tab(std::env::temp_dir(), None, Some("broken".into()));
    let id = app.tabs[0].focus;
    pump_until(&mut app, "early exit", |a| a.panes.get(&id).is_some_and(|p| p.is_exited()));
    assert_eq!(app.tabs.len(), 1, "tab stayed open");
    assert!(app.panes[&id].busy().is_none(), "exited pane is not busy");
    // Wait briefly for any trailing PTY output to drain into the kept pane.
    pump_until(&mut app, "error output", |a| a.panes[&id].all_lines().0.iter().any(|l| l.contains("BAD_SHELL_OUTPUT")));
    for (w, h) in [(160, 45), (110, 30), (80, 24), (30, 8)] {
        let text = render(&mut app, w, h);
        save(&format!("early-exit-{w}x{h}"), &text);
        if w >= 80 {
            assert!(text.contains("exited with code 2"), "{w}x{h}:\n{text}");
            assert!(text.contains("restart") && text.contains("close"), "{w}x{h}:\n{text}");
            assert!(text.contains("BAD_SHELL_OUTPUT"), "{w}x{h}:\n{text}");
        }
    }
    render(&mut app, 110, 30);
    assert!(find_hit(&app, |h| *h == Hit::PaneRestart(id)).is_some());
    assert!(find_hit(&app, |h| *h == Hit::PaneCloseExited(id)).is_some());

    // Fix the shell config and press Enter to restart the pane in place.
    let mut good_cfg = app.cfg.clone();
    good_cfg.terminal.shell = String::new();
    good_cfg.terminal.shell_args.clear();
    app.apply_config(good_cfg);
    app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(!app.panes[&id].is_exited(), "pane restarted live");
    assert_eq!(app.tabs.len(), 1);

    // Pressing x on a kept exited pane closes it.
    app.panes.get_mut(&id).unwrap().exited_early = Some(noble::term::pane::EarlyExit { code: Some(1), signal: None });
    app.on_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
    assert!(app.tabs.is_empty(), "x closes the kept exited pane");
}

/// Esc on System returns to where System was opened from, Esc on Home without a filter returns to the
/// last terminal tab, and `Action::LastTab` (`last_tab`, prefix `l`) jumps back and toggles between tabs.
#[test]
fn last_tab_and_system_and_home_esc_return_to_previous_tab() {
    let mut app = demo_app(110, 30);
    let key = |app: &mut App, code: KeyCode| app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
    for name in ["one", "two", "three"] {
        named_tab(&mut app, name);
    }
    app.go_tab(2);
    assert_eq!(app.view, View::Term(1));

    // System opened from tab 2: Esc returns to tab 2 (hint says "esc back").
    app.run(Action::System);
    assert_eq!(app.view, View::System);
    let text = render(&mut app, 110, 30);
    assert!(text.lines().last().unwrap().contains("esc back"), "{text}");
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.view, View::Term(1), "Esc on System returns to tab 2");

    // Home opened from tab 2: Esc without a filter returns to tab 2.
    app.run(Action::Bridge);
    assert_eq!(app.view, View::Bridge);
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.view, View::Term(1), "Esc on Home returns to last terminal tab");

    // With a kept filter on Home, first Esc clears the filter and second Esc returns to tab 2.
    app.run(Action::Bridge);
    key(&mut app, KeyCode::Char('/'));
    key(&mut app, KeyCode::Char('a'));
    key(&mut app, KeyCode::Tab);
    assert!(!app.bridge.filtering && app.bridge.filter == "a");
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.view, View::Bridge, "first Esc clears the filter");
    assert!(app.bridge.filter.is_empty());
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.view, View::Term(1), "second Esc returns to tab 2");

    // `last_tab` action: toggles between the two most recently visited tabs, and from Home returns to the last tab.
    assert_eq!(Action::from_id("last_tab"), Some(Action::LastTab));
    app.go_tab(3);
    assert_eq!(app.view, View::Term(2));
    app.run(Action::LastTab);
    assert_eq!(app.view, View::Term(1), "from tab 3 back to tab 2");
    app.run(Action::LastTab);
    assert_eq!(app.view, View::Term(2), "toggles back to tab 3");
    app.run(Action::Bridge);
    app.run(Action::LastTab);
    assert_eq!(app.view, View::Term(2), "from Home goes to last visited tab");
}

/// The first nine tabs show a dim digit before the title when all tabs fit with it, drop the digit
/// before hiding a tab, and always show digits while the prefix is armed.
#[test]
fn tab_numbers_show_when_all_fit_and_while_prefix_is_armed() {
    let mut app = demo_app(120, 30);
    for name in ["alpha", "beta", "gamma"] {
        named_tab(&mut app, name);
    }
    let (text, buf) = render_buf(&mut app, 120, 30);
    save("tabs-numbers-120x30", &text);
    let top = text.lines().next().unwrap();
    assert!(top.contains("1 alpha") && top.contains("2 beta") && top.contains("▌3 gamma ×▐"), "{top}");
    // The digit on the inactive tab is dim (not bold accent).
    let x1 = (0..120u16).find(|&x| buf[(x, 0)].symbol() == "1").expect("digit 1");
    assert_eq!(buf[(x1, 0)].fg, app.theme.dim_color_on(app.theme.raised));

    // Add more tabs until they overflow at 80 columns: digits drop before hiding tabs, and come back while armed.
    for i in 4..=10 {
        named_tab(&mut app, &format!("t{i}"));
    }
    let top = render(&mut app, 80, 24).lines().next().unwrap().to_string();
    assert!(!top.contains("1 alpha") && !top.contains("▌10"), "digits dropped while overflowing: {top}");
    // Armed prefix: digits appear on the first nine visible tabs even while overflowing (10th tab never gets one).
    app.view = View::Term(0);
    app.prefix_armed = true;
    let top = render(&mut app, 80, 24).lines().next().unwrap().to_string();
    save("tabs-numbers-armed-80x24", &text);
    assert!(top.contains("▌1 alpha ×▐") && top.contains("2 beta"), "digits always shown while armed: {top}");
    app.view = View::Term(9);
    let top = render(&mut app, 80, 24).lines().next().unwrap().to_string();
    assert!(top.contains("▌t10 ×▐"), "10th tab has no digit: {top}");
    app.prefix_armed = false;
    for _ in 0..10 {
        app.run(Action::CloseTab);
    }
}

/// An agent still waiting for you (NeedsYou) or in error keeps its ◆ / ✗ on the hidden-tabs chip
/// and on focus mode's alert chip even after visiting the tab clears its one-time alert.
#[test]
fn hidden_tab_and_focus_chips_keep_waiting_agent_marker_after_visit() {
    let mut app = demo_app(80, 24);
    for i in 0..8 {
        named_tab(&mut app, &format!("tab{i}"));
    }
    let p0 = app.tabs[0].focus;
    let now = noble::util::unix_now();
    app.apply_hook_records([(p0, hook_rec("notification", now, 0))].into());
    // Visit tab 0 and tick: clears `tab.alert`, while the agent is still NeedsYou.
    app.view = View::Term(0);
    app.tick();
    assert!(app.tabs[0].alert.is_none());
    assert_eq!(app.agents_waiting(), 1);
    // Switch back to tab 7 so tab 0 scrolls into the left hidden chip.
    app.view = View::Term(7);
    let top = render(&mut app, 80, 24).lines().next().unwrap().to_string();
    save("tabs-hidden-waiting-80x24", &top);
    assert!(top.contains('‹') && top.contains('◆'), "hidden chip keeps ◆ after visit: {top}");

    // Focus mode's alert chip also keeps ◆ 1 after the alert was seen.
    app.run(Action::FocusMode);
    let text = render(&mut app, 110, 30);
    assert!(text.lines().next().unwrap().contains(" ◆ 1 "), "focus alert keeps ◆ after visit:\n{text}");
    app.run(Action::FocusMode);
    for _ in 0..8 {
        app.run(Action::CloseTab);
    }
}

/// Fixed tabs (Home, System, Settings) collapse to their glyphs at 80 columns when the user's tabs
/// do not fit beside the full words, and the right overflow chip reads `N›` to mirror `‹N`.
#[test]
fn fixed_tabs_collapse_to_glyphs_when_tabs_overflow_and_right_chip_mirrors_left() {
    let mut app = demo_app(80, 24);
    named_tab(&mut app, "solo");
    let top = render(&mut app, 80, 24).lines().next().unwrap().to_string();
    assert!(top.contains(" Home ") && top.contains(" System ") && top.contains("Settings"), "{top}");

    for i in 1..8 {
        named_tab(&mut app, &format!("tab{i}"));
    }
    app.view = View::Term(0);
    let top = render(&mut app, 80, 24).lines().next().unwrap().to_string();
    save("tabs-glyph-fixed-80x24", &top);
    assert!(top.contains(" ⌂ ") && top.contains(" ▤ ") && top.contains(" ⚙ "), "glyph fixed tabs at 80 cols: {top}");
    assert!(!top.contains("Home") && !top.contains("System") && !top.contains("Settings"), "{top}");
    assert!(top.contains('›') && !top.contains("+1") && !top.contains("+2") && !top.contains("+3"), "{top}");
    for _ in 0..8 {
        app.run(Action::CloseTab);
    }
}
