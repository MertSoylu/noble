//! The project picker of new tabs and splits (`app/picker.rs`). The other tests run with it off (`demo_app`).

use crossterm::event::{Event, KeyCode, KeyModifiers, MouseButton, MouseEventKind};
use noble::app::{App, Hit, Overlay, PickKind, PickTarget, PickerState, SettingItem, SettingKey, View};
use noble::event::AppEvent;
use noble::keys::Action;
use noble::projects::Project;
use noble::term::layout::{Dir, PaneId};
use noble::util::{path_key, same_path};
use std::path::{Path, PathBuf};

use super::common::*;

fn project(path: &Path, branch: &str) -> Project {
    Project {
        name: path.file_name().unwrap().to_string_lossy().into_owned(),
        path: path.to_path_buf(),
        branch: Some(branch.into()),
        last_active: None,
        git: None,
        repo: true,
        tasks: Vec::new(),
        claude: None,
    }
}

/// An app with the picker on and two projects, `alpha` and `beta`, that exist on disk.
struct Fixture {
    app: App,
    root: PathBuf,
    alpha: PathBuf,
    beta: PathBuf,
    _dir: TempDir,
}

fn fixture(name: &str, w: u16, h: u16) -> Fixture {
    let dir = TempDir::new(&format!("noble-picker-{name}"));
    // macOS: the temp folder is a link (`/var` → `/private/var`) and a shell's folder is the real one. Windows keeps
    // the plain path (the real one would start with `\\?\`).
    let root = if cfg!(windows) { dir.path().to_path_buf() } else { std::fs::canonicalize(dir.path()).unwrap() };
    let (alpha, beta) = (root.join("alpha"), root.join("beta"));
    std::fs::create_dir_all(&alpha).unwrap();
    std::fs::create_dir_all(&beta).unwrap();
    let mut app = demo_app(w, h);
    app.cfg.terminal.project_picker = true;
    app.handle(AppEvent::Projects(vec![project(&alpha, "main"), project(&beta, "feature/beta")]));
    Fixture { app, root, alpha, beta, _dir: dir }
}

fn key(app: &mut App, code: KeyCode) {
    app.on_key(crossterm::event::KeyEvent::new(code, KeyModifiers::NONE));
}

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        key(app, KeyCode::Char(c));
    }
}

fn picker(app: &App) -> &PickerState {
    match &app.overlay {
        Some(Overlay::Picker(st)) => st,
        _ => panic!("the picker is not open"),
    }
}

fn selected_path(app: &App) -> PathBuf {
    picker(app).current().expect("a row is selected").path.clone()
}

/// The folder the newest (focused) pane of the visible tab was started in.
fn focused_folder(app: &App) -> PathBuf {
    app.panes[&app.focused_pane().expect("a focused pane")].cwd()
}

fn tile(app: &App, tab: usize, pane: PaneId) -> ratatui::layout::Rect {
    app.tabs[tab].root.layout(app.body()).0.into_iter().find(|(id, _)| *id == pane).expect("the pane").1
}

#[test]
fn a_split_asks_in_the_new_panes_place_and_enter_keeps_the_old_behavior() {
    let mut f = fixture("split", 160, 45);
    let app = &mut f.app;
    app.new_tab(f.alpha.clone(), None, Some("work".into()));
    render(app, 160, 45);
    app.run(Action::SplitRight);
    assert_eq!(app.pane_count(), 1, "nothing is started before the choice");
    assert!(matches!(picker(app).target, PickTarget::Split { dir: Dir::Row, .. }));
    let text = render(app, 160, 45);
    save("picker-split-right-160x45", &text);
    for word in ["SPLIT RIGHT", "HERE", "alpha", "beta", "feature/beta", "HOME", "Home folder", "esc cancel"] {
        assert!(text.contains(word), "{word} is missing:\n{text}");
    }
    let frame = find_hit(app, |h| *h == Hit::Inert).expect("the picker's box");
    assert_eq!((frame.x, frame.y, frame.width, frame.height), (79, 1, 81, 43), "the new pane's tile");
    // The first row is the focused pane's folder.
    assert!(same_path(&selected_path(app), &f.alpha));
    key(app, KeyCode::Enter);
    assert!(app.overlay.is_none());
    assert_eq!(app.pane_count(), 2);
    assert!(same_path(&focused_folder(app), &f.alpha));
    app.run(Action::CloseTab);

    // Split down: the lower half.
    app.new_tab(f.alpha.clone(), None, Some("work".into()));
    render(app, 160, 45);
    app.run(Action::SplitDown);
    let text = render(app, 160, 45);
    save("picker-split-down-160x45", &text);
    assert!(text.contains("SPLIT DOWN"), "{text}");
    let frame = find_hit(app, |h| *h == Hit::Inert).expect("the picker's box");
    assert_eq!((frame.x, frame.width), (0, 160));
    assert!(frame.y > 20 && frame.bottom() == 44, "{frame:?}");
    app.run(Action::CloseTab);
}

#[test]
fn escape_and_a_click_outside_leave_everything_as_it_was() {
    let mut f = fixture("cancel", 160, 45);
    let app = &mut f.app;
    // From Home: no tab appears.
    key(app, KeyCode::Char('t'));
    assert_eq!(picker(app).target, PickTarget::Tab);
    key(app, KeyCode::Esc);
    assert!(app.overlay.is_none() && app.tabs.is_empty() && app.view == View::Bridge);

    app.cfg.terminal.project_picker = false;
    app.new_tab(f.alpha.clone(), None, Some("work".into()));
    app.run(Action::SplitRight);
    app.cfg.terminal.project_picker = true;
    let (before, focus) = (app.tabs[0].root.clone(), app.tabs[0].focus);
    render(app, 160, 45);
    app.run(Action::SplitDown);
    render(app, 160, 45);
    key(app, KeyCode::Esc);
    assert!(app.overlay.is_none());
    assert_eq!((&app.tabs[0].root, app.tabs[0].focus, app.pane_count()), (&before, focus, 2));

    app.run(Action::SplitDown);
    render(app, 160, 45);
    // On the other pane, outside the box.
    click(app, 3, 5);
    assert!(app.overlay.is_none());
    assert_eq!((&app.tabs[0].root, app.tabs[0].focus, app.pane_count()), (&before, focus, 2));
    app.run(Action::CloseTab);
}

#[test]
fn a_new_tab_lists_the_projects_filters_at_once_and_opens_the_choice() {
    let mut f = fixture("tab", 110, 30);
    let app = &mut f.app;
    render(app, 110, 30);
    let plus = find_hit(app, |h| *h == Hit::NewTab).expect("the + button");
    click(app, plus.x + 1, plus.y);
    let text = render(app, 110, 30);
    save("picker-new-tab-110x30", &text);
    for word in ["NEW TAB", "HOME", "Home folder", "PROJ", "alpha", "beta", "⏎ open"] {
        assert!(text.contains(word), "{word} is missing:\n{text}");
    }
    assert!(app.tabs.is_empty(), "nothing is started before the choice");
    typed(app, "bet");
    assert!(same_path(&selected_path(app), &f.beta));
    let text = render(app, 110, 30);
    assert!(text.contains("❯ bet"), "{text}");
    key(app, KeyCode::Enter);
    assert_eq!((app.tabs.len(), app.view, app.tabs[0].origin.as_str()), (1, View::Term(0), "beta"));
    assert!(same_path(&focused_folder(app), &f.beta));
    app.run(Action::CloseTab);
}

#[test]
fn rows_are_clicked_wheeled_and_pasted_into() {
    let mut f = fixture("mouse", 110, 30);
    let app = &mut f.app;
    app.run(Action::NewTab);
    render(app, 110, 30);
    assert_eq!(picker(app).selected, 0);
    mouse(app, MouseEventKind::ScrollDown, 50, 10);
    mouse(app, MouseEventKind::ScrollDown, 50, 10);
    assert_eq!(picker(app).selected, 2);
    mouse(app, MouseEventKind::ScrollUp, 50, 10);
    assert_eq!(picker(app).selected, 1);
    for code in [KeyCode::End, KeyCode::Down] {
        key(app, code);
    }
    assert_eq!(picker(app).selected, picker(app).matches.len() - 1);
    app.handle(AppEvent::Input(Event::Paste("alp\nignored".into())));
    assert_eq!((picker(app).query.as_str(), picker(app).selected), ("alp", 0));
    key(app, KeyCode::Backspace);
    assert_eq!(picker(app).query, "al");
    render(app, 110, 30);
    let row = find_hit(app, |h| *h == Hit::PickerRow(0)).expect("the first match");
    // A right click opens nothing.
    mouse(app, MouseEventKind::Down(MouseButton::Right), row.x + 4, row.y);
    assert!(app.tabs.is_empty());
    click(app, row.x + 4, row.y);
    assert_eq!(app.tabs.len(), 1);
    assert!(same_path(&focused_folder(app), &f.alpha));
    app.run(Action::CloseTab);
}

#[test]
fn each_folder_is_listed_once_pinned_first_and_hidden_ones_not_at_all() {
    let mut f = fixture("rows", 110, 30);
    let (only_recent, hidden) = (f.root.join("notes"), f.root.join("secret"));
    std::fs::create_dir_all(&only_recent).unwrap();
    std::fs::create_dir_all(&hidden).unwrap();
    let app = &mut f.app;
    app.ui_state.toggle_pin(&f.beta);
    app.ui_state.hide_project(&hidden);
    app.handle(AppEvent::Projects(vec![project(&f.alpha, "main"), project(&f.beta, "dev"), project(&hidden, "x")]));
    for dir in [&only_recent, &f.alpha, &hidden] {
        app.recent.record(dir);
    }
    app.new_tab(f.alpha.clone(), None, Some("work".into()));
    app.run(Action::NewTab);
    let st = picker(app);
    assert_eq!(st.rows[0].kind, PickKind::Here);
    assert!(same_path(&st.rows[0].path, &f.alpha));
    assert_eq!((st.rows[1].kind, st.rows[1].name.as_str(), st.rows[1].pinned), (PickKind::Project, "beta", true));
    assert!(st.rows.iter().any(|r| r.kind == PickKind::Recent && same_path(&r.path, &only_recent)));
    assert!(!st.rows.iter().any(|r| same_path(&r.path, &hidden)), "a project removed from Home stays away");
    assert_eq!(st.rows.last().map(|r| r.kind), Some(PickKind::Home));
    let mut keys: Vec<String> = st.rows.iter().map(|r| path_key(&r.path)).collect();
    let all = keys.len();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), all, "a folder is listed twice");
    let text = render(app, 110, 30);
    assert!(text.contains("★ beta"), "{text}");
    app.run(Action::CloseTab);
}

#[test]
fn the_split_takes_the_pane_it_was_asked_for() {
    let mut f = fixture("target", 160, 45);
    let app = &mut f.app;
    app.cfg.terminal.project_picker = false;
    app.new_tab(f.alpha.clone(), None, Some("one".into()));
    let a = app.tabs[0].focus;
    app.run(Action::SplitRight);
    let b = app.tabs[0].focus;
    app.new_tab(f.alpha.clone(), None, Some("two".into()));
    app.cfg.terminal.project_picker = true;
    app.go_tab(1);
    app.tabs[0].focus = a;
    app.run(Action::SplitDown);
    // Focus and tab move on while the picker is open.
    app.tabs[0].focus = b;
    app.view = View::Term(1);
    let text = render(app, 160, 45);
    assert!(text.contains("SPLIT DOWN"), "{text}");
    typed(app, "beta");
    key(app, KeyCode::Enter);
    assert_eq!(app.view, View::Term(0));
    let new = app.tabs[0].focus;
    assert!(new != a && new != b);
    let (above, below) = (tile(app, 0, a), tile(app, 0, new));
    assert_eq!((below.x, below.width, below.y), (above.x, above.width, above.bottom()), "below the pane asked for");
    assert!(same_path(&focused_folder(app), &f.beta));
    app.run(Action::CloseTab);
    app.run(Action::CloseTab);
}

#[test]
fn a_pane_that_closes_while_picking_takes_the_picker_with_it() {
    let mut f = fixture("vanish", 160, 45);
    let app = &mut f.app;
    app.cfg.terminal.project_picker = false;
    app.new_tab(f.alpha.clone(), None, Some("work".into()));
    let a = app.tabs[0].focus;
    app.run(Action::SplitRight);
    let b = app.tabs[0].focus;
    app.run(Action::SplitDown);
    let c = app.tabs[0].focus;
    app.cfg.terminal.project_picker = true;
    app.tabs[0].focus = b;
    app.run(Action::SplitRight);
    // Simulate normal exits of used shells (unused shells that exit right after starting).
    for id in [a, b, c] {
        app.panes[&id].used.set(true);
    }
    let ok = Some(noble::pty::ExitStatus::with_exit_code(0));
    // Another pane's shell exits: the question stands.
    app.handle(AppEvent::PtyExit(c, ok.clone()));
    assert_eq!(picker(app).target, PickTarget::Split { pane: b, dir: Dir::Row });
    // The one to split exits.
    app.handle(AppEvent::PtyExit(b, ok.clone()));
    assert!(app.overlay.is_none(), "the picker closed");
    assert_eq!(app.tabs[0].panes(), vec![a], "no other pane was split");
    assert!(toast_texts(app).iter().any(|t| t == "the pane to split has closed"), "{:?}", toast_texts(app));

    // The last pane: its tab goes, and so does the question.
    app.run(Action::SplitRight);
    app.handle(AppEvent::PtyExit(a, ok));
    assert!(app.overlay.is_none() && app.tabs.is_empty() && app.pane_count() == 0);
}

#[test]
fn a_split_without_room_says_what_is_needed() {
    let mut f = fixture("room", 90, 30);
    let app = &mut f.app;
    app.new_tab(f.alpha.clone(), None, Some("work".into()));
    render(app, 90, 30);
    app.run(Action::SplitRight);
    key(app, KeyCode::Enter);
    assert_eq!(app.pane_count(), 2);
    app.run(Action::SplitRight);
    assert!(app.overlay.is_none(), "no question without an answer that works");
    assert_eq!(app.pane_count(), 2);
    let wanted = "not enough room to split: each pane needs 24×6, this one is 45×28";
    assert!(toast_texts(app).iter().any(|t| t == wanted), "{:?}", toast_texts(app));

    // The window shrinks while the question is open: the choice is checked again.
    app.run(Action::SplitDown);
    assert!(app.overlay.is_some());
    let text = render(app, 30, 8);
    save("picker-split-shrunk-30x8", &text);
    assert!(text.contains("SPLIT DOWN"), "{text}");
    key(app, KeyCode::Enter);
    assert!(app.overlay.is_none());
    assert_eq!(app.pane_count(), 2);
    assert!(toast_texts(app).iter().any(|t| t.starts_with("not enough room to split") && t != wanted));
    app.run(Action::CloseTab);
}

#[test]
fn the_setting_turns_the_picker_off_live() {
    let mut f = fixture("setting", 110, 32);
    let app = &mut f.app;
    assert!(noble::config::Config::default().terminal.project_picker, "on by default");
    std::fs::create_dir_all(app.paths.config.parent().unwrap()).unwrap();
    std::fs::write(&app.paths.config, "[general]\nanimations = false\n[terminal]\nproject_picker = false\n").unwrap();
    app.run(Action::ReloadConfig);
    app.run(Action::NewTab);
    assert!(app.overlay.is_none() && app.tabs.len() == 1, "opened at once, as before the picker");
    app.run(Action::SplitRight);
    app.run(Action::SplitDown);
    assert!(app.overlay.is_none() && app.pane_count() == 3);
    // Not `CloseTab`: with several panes it asks first.
    app.remove_tab(0);

    // Settings shows the switch and turns it back on.
    app.open_settings();
    let row = app.settings_items().iter().position(|i| *i == SettingItem::Setting(SettingKey::ProjectPicker));
    app.settings_sel = row.expect("the setting's row");
    let text = render(app, 110, 32);
    assert!(text.contains("Project picker"), "{text}");
    key(app, KeyCode::Enter);
    assert!(app.cfg.terminal.project_picker);
}

#[test]
fn opening_a_project_asks_nothing() {
    let mut f = fixture("direct", 110, 30);
    let app = &mut f.app;
    app.open_project_shell(f.beta.clone());
    assert!(app.overlay.is_none() && app.tabs.len() == 1);
    // Home's ⏎ on the selected project.
    app.run(Action::Bridge);
    key(app, KeyCode::Enter);
    assert!(app.overlay.is_none() && app.tabs.len() == 2);
    app.run(Action::CloseTab);
    app.run(Action::CloseTab);
}

#[test]
fn a_typed_folder_path_opens_that_folder() {
    let mut f = fixture("typed", 110, 30);
    let other = f.root.join("elsewhere");
    std::fs::create_dir_all(&other).unwrap();
    let app = &mut f.app;
    app.run(Action::NewTab);
    let missing = f.root.join("missing");
    app.handle(AppEvent::Input(Event::Paste(missing.display().to_string())));
    assert_eq!(picker(app).current().map(|r| r.kind), Some(PickKind::Path));
    key(app, KeyCode::Enter);
    assert!(app.tabs.is_empty(), "no shell for a folder that is not there");
    assert!(picker(app).query.ends_with("missing"), "the picker stays with what was typed");
    let text = render(app, 110, 30);
    assert!(text.contains("not a folder: "), "{text}");
    app.on_key(crossterm::event::KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    app.handle(AppEvent::Input(Event::Paste(other.display().to_string())));
    let text = render(app, 110, 30);
    assert!(text.contains("PATH") && text.contains("elsewhere"), "{text}");
    key(app, KeyCode::Enter);
    assert_eq!(app.tabs.len(), 1);
    assert!(same_path(&focused_folder(app), &other));
    app.run(Action::CloseTab);
}

#[test]
fn projects_that_arrive_while_it_is_open_are_listed() {
    let mut f = fixture("loading", 110, 30);
    let app = &mut f.app;
    app.projects.clear();
    app.projects_loaded = false;
    app.run(Action::NewTab);
    let text = render(app, 110, 30);
    save("picker-loading-110x30", &text);
    assert!(text.contains("scanning projects…") && text.contains("Home folder"), "{text}");
    key(app, KeyCode::End);
    let before = selected_path(app);
    app.handle(AppEvent::Projects(vec![project(&f.alpha, "main")]));
    assert!(picker(app).rows.iter().any(|r| r.name == "alpha"));
    assert!(same_path(&selected_path(app), &before), "the selection stays on its folder");
    let text = render(app, 110, 30);
    assert!(!text.contains("scanning"), "{text}");

    // None at all.
    app.handle(AppEvent::Projects(Vec::new()));
    let text = render(app, 110, 30);
    assert!(text.contains("no projects yet"), "{text}");
    typed(app, "qqqqzz");
    let text = render(app, 110, 30);
    assert!(text.contains("no matches"), "{text}");
    key(app, KeyCode::Enter);
    assert!(app.tabs.is_empty() && app.overlay.is_some(), "Enter on nothing does nothing");
}

#[test]
fn the_picker_fits_every_size() {
    let mut f = fixture("sizes", 160, 45);
    let app = &mut f.app;
    let fits = |app: &mut App, w: u16, h: u16, name: &str| {
        let text = render(app, w, h);
        save(&format!("picker-{name}-{w}x{h}"), &text);
        let area = ratatui::layout::Rect::new(0, 0, w, h);
        let rows: Vec<_> = app.hits.iter().filter(|(_, hit)| matches!(hit, Hit::PickerRow(_))).collect();
        assert!(!rows.is_empty(), "{w}x{h}: no row:\n{text}");
        assert!(rows.iter().all(|(r, _)| area.intersection(*r) == *r), "{w}x{h}");
        // The preselected first row (`End` scrolls to the last one later).
        assert!(find_hit(app, |hit| *hit == Hit::PickerRow(0)).is_some(), "{w}x{h}:\n{text}");
        assert!(text.contains("esc cancel"), "{w}x{h}:\n{text}");
    };
    app.run(Action::NewTab);
    for (w, h) in SIZES {
        fits(app, w, h, "new");
    }
    key(app, KeyCode::Esc);
    // A split's picker where the tile is large enough, a centered box otherwise; a long list scrolls.
    let many: Vec<Project> = (0..40).map(|i| project(&f.root.join(format!("project-{i:02}")), "main")).collect();
    app.handle(AppEvent::Projects(many));
    app.new_tab(f.alpha.clone(), None, Some("work".into()));
    for (w, h) in SIZES {
        for (action, name) in [(Action::SplitRight, "right"), (Action::SplitDown, "down")] {
            render(app, w, h);
            app.run(action);
            if app.overlay.is_none() {
                continue;
            }
            fits(app, w, h, name);
            key(app, KeyCode::End);
            let last = picker(app).matches.len() - 1;
            render(app, w, h);
            assert!(find_hit(app, |hit| *hit == Hit::PickerRow(last)).is_some(), "{w}x{h}: the last row scrolls in");
            key(app, KeyCode::Esc);
        }
    }
    app.run(Action::CloseTab);
}

#[test]
fn a_listed_folder_that_is_gone_is_not_opened_as_home() {
    let mut f = fixture("gone", 160, 45);
    let app = &mut f.app;
    app.new_tab(f.alpha.clone(), None, Some("work".into()));
    render(app, 160, 45);
    // The project disappears after the scan listed it.
    std::fs::remove_dir_all(&f.beta).unwrap();
    app.run(Action::SplitRight);
    typed(app, "beta");
    key(app, KeyCode::Enter);
    assert_eq!(app.pane_count(), 1, "no shell somewhere else instead");
    // Said inside the box: the split's box covers the corner the toasts are in.
    let text = render(app, 160, 45);
    save("picker-gone-160x45", &text);
    assert!(text.contains("not a folder: ") && text.contains("beta"), "{text}");
    // Another query takes the message away.
    key(app, KeyCode::Backspace);
    assert!(!render(app, 160, 45).contains("not a folder"));
    key(app, KeyCode::Esc);

    // The same for a new tab, by click.
    app.run(Action::NewTab);
    typed(app, "beta");
    render(app, 160, 45);
    let row = find_hit(app, |h| *h == Hit::PickerRow(0)).expect("the row");
    click(app, row.x + 2, row.y);
    assert_eq!(app.tabs.len(), 1);
    assert!(render(app, 160, 45).contains("not a folder: "));
    key(app, KeyCode::Esc);
    app.run(Action::CloseTab);
}

#[test]
fn a_network_path_is_refused_with_the_reason() {
    let mut f = fixture("network", 110, 30);
    let app = &mut f.app;
    app.run(Action::NewTab);
    app.handle(AppEvent::Input(Event::Paste(r"\\server\share".into())));
    let text = render(app, 110, 30);
    assert!(text.contains("network paths are not opened from here"), "{text}");
    key(app, KeyCode::Enter);
    assert!(app.tabs.is_empty() && app.overlay.is_some());
}

#[test]
fn the_keyboard_reference_follows_the_setting() {
    let mut app = demo_app(160, 45);
    let titles = |app: &App| noble::app::help::sections(app);
    app.cfg.terminal.project_picker = true;
    let on = titles(&app);
    app.cfg.terminal.project_picker = false;
    let off = titles(&app);
    let has_picker = |s: &[noble::app::help::Section]| s.iter().any(|s| s.title.starts_with("PROJECT PICKER"));
    assert!(has_picker(&on) && !has_picker(&off));
}

/// The project picker keeps a persistent scroll offset, so pressing Up from the bottom of a scrolled
/// list keeps the row below it visible instead of sliding the list on every step.
#[test]
fn scrolled_picker_keeps_viewport_when_moving_up_inside_window() {
    let mut f = fixture("scroll", 110, 30);
    let mut projects = Vec::new();
    for i in 0..30 {
        let p = f.root.join(format!("proj-{i:02}"));
        std::fs::create_dir_all(&p).unwrap();
        projects.push(project(&p, "main"));
    }
    let app = &mut f.app;
    app.handle(AppEvent::Projects(projects));
    app.run(Action::NewTab);
    for _ in 0..20 {
        key(app, KeyCode::Down);
    }
    render(app, 110, 30);
    let off_before = picker(app).scroll.offset;
    assert!(off_before > 0, "list scrolled down");
    // Moving up by one stays inside the visible window: offset does not move and row 20 stays visible.
    key(app, KeyCode::Up);
    let text = render(app, 110, 30);
    assert_eq!(picker(app).scroll.offset, off_before, "viewport did not jump when moving up inside window");
    let row20 = &picker(app).rows[picker(app).matches[20].row].name;
    assert!(text.contains(row20), "row below selection stays visible:\n{text}");
}
