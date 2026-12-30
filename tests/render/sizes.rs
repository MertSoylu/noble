//! The minimum pane size (`term/layout.rs` `MIN_W`, `MIN_H`), on every path that changes a tab's layout.

use crossterm::event::{MouseButton, MouseEventKind};
use noble::app::{App, Hit};
use noble::config::Launcher;
use noble::keys::Action;
use noble::term::layout::{Dir, MIN_H, MIN_W};

use super::common::*;

/// An app of `w`×`h` with one terminal tab (the project picker is off in `demo_app`).
fn one_pane(w: u16, h: u16) -> App {
    let mut app = demo_app(w, h);
    app.new_tab(std::env::temp_dir(), None, Some("sizes".into()));
    render(&mut app, w, h);
    app
}

/// Width and height of every pane of the first tab, in pane order.
fn sizes(app: &App) -> Vec<(u16, u16)> {
    app.tabs[0].root.layout(app.body()).0.iter().map(|(_, r)| (r.width, r.height)).collect()
}

fn widths(app: &App) -> Vec<u16> {
    sizes(app).iter().map(|s| s.0).collect()
}

fn heights(app: &App) -> Vec<u16> {
    sizes(app).iter().map(|s| s.1).collect()
}

/// Drags the outermost divider of direction `dir` to (x, y), as the mouse does.
fn drag_divider(app: &mut App, dir: Dir, to: (u16, u16)) {
    let (w, h) = app.size;
    render(app, w, h);
    // A point of the divider that no title text or button covers.
    let at = app
        .hits
        .iter()
        .filter_map(|(r, hit)| match hit {
            Hit::Divider { div, .. } if div.dir == dir => Some((*r, div.path.len())),
            _ => None,
        })
        .min_by_key(|(_, depth)| *depth)
        .map(|(r, _)| r)
        .expect("a divider");
    let on_top = |x, y| {
        let at = ratatui::layout::Position { x, y };
        app.hits.iter().rev().find(|(r, _)| r.contains(at)).map(|(_, hit)| hit)
    };
    let (x, y) = (at.y..at.bottom())
        .rev()
        .flat_map(|y| (at.x..at.right()).rev().map(move |x| (x, y)))
        .find(|&(x, y)| matches!(on_top(x, y), Some(Hit::Divider { .. })))
        .expect("a free spot on the divider");
    let to = match dir {
        Dir::Row => (to.0, y),
        Dir::Col => (x, to.1),
    };
    mouse(app, MouseEventKind::Down(MouseButton::Left), x, y);
    mouse(app, MouseEventKind::Drag(MouseButton::Left), to.0, to.1);
    mouse(app, MouseEventKind::Up(MouseButton::Left), to.0, to.1);
    render(app, w, h);
}

fn repeat(app: &mut App, action: Action) {
    for _ in 0..30 {
        app.run(action);
    }
}

#[test]
fn splits_stop_where_a_half_would_be_too_small() {
    for (action, panes) in [(Action::SplitRight, 3), (Action::SplitDown, 3)] {
        let mut app = one_pane(110, 30);
        repeat(&mut app, action);
        assert_eq!(app.pane_count(), panes, "{action:?}");
        assert!(sizes(&app).iter().all(|&(w, h)| w >= MIN_W && h >= MIN_H), "{action:?}: {:?}", sizes(&app));
        let wanted = "not enough room to split: each pane needs 24×6, this one is ";
        assert!(toast_texts(&app).iter().any(|t| t.starts_with(wanted)), "{:?}", toast_texts(&app));
        app.remove_tab(0);
    }
}

#[test]
fn a_launcher_split_is_held_to_the_same_size() {
    let mut app = one_pane(90, 30);
    app.run(Action::SplitRight);
    app.launchers =
        vec![(Launcher { key: "x".into(), name: "Agent".into(), command: "echo x".into(), show: true }, true)];
    app.launch_in_split(0);
    assert_eq!(app.pane_count(), 2);
    assert!(toast_texts(&app).iter().any(|t| t.starts_with("not enough room to split")), "{:?}", toast_texts(&app));
    app.remove_tab(0);
}

#[test]
fn dividers_and_resize_keys_stop_at_the_minimum() {
    let mut app = one_pane(110, 30);
    app.run(Action::SplitRight);
    drag_divider(&mut app, Dir::Row, (0, 0));
    assert_eq!(widths(&app), vec![MIN_W, 110 - MIN_W]);
    drag_divider(&mut app, Dir::Row, (109, 0));
    assert_eq!(widths(&app), vec![110 - MIN_W, MIN_W]);
    repeat(&mut app, Action::ResizeLeft);
    assert_eq!(widths(&app), vec![MIN_W, 110 - MIN_W]);
    repeat(&mut app, Action::ResizeRight);
    assert_eq!(widths(&app), vec![110 - MIN_W, MIN_W]);
    app.remove_tab(0);

    // Stacked: the body is 28 rows.
    let mut app = one_pane(110, 30);
    app.run(Action::SplitDown);
    drag_divider(&mut app, Dir::Col, (0, 0));
    assert_eq!(heights(&app), vec![MIN_H, 28 - MIN_H]);
    drag_divider(&mut app, Dir::Col, (0, 29));
    assert_eq!(heights(&app), vec![28 - MIN_H, MIN_H]);
    repeat(&mut app, Action::ResizeUp);
    assert_eq!(heights(&app), vec![MIN_H, 28 - MIN_H]);
    repeat(&mut app, Action::ResizeDown);
    assert_eq!(heights(&app), vec![28 - MIN_H, MIN_H]);
    app.remove_tab(0);
}

#[test]
fn an_outer_divider_does_not_squeeze_the_panes_inside() {
    let mut app = one_pane(110, 30);
    app.run(Action::SplitRight);
    app.run(Action::SplitRight);
    assert_eq!(app.pane_count(), 3);
    drag_divider(&mut app, Dir::Row, (109, 0));
    let got = widths(&app);
    assert!(got[1] >= MIN_W && got[2] == MIN_W, "{got:?}");
    assert_eq!(got.iter().sum::<u16>(), 110);
    app.remove_tab(0);
}

#[test]
fn equalize_is_refused_when_equal_shares_would_be_too_small() {
    let mut app = one_pane(90, 30);
    app.run(Action::SplitRight);
    app.tabs[0].root.set_ratio(&[], 0.4);
    app.run(Action::SplitDown);
    app.run(Action::SplitRight);
    assert_eq!(app.pane_count(), 4);
    let before = app.tabs[0].root.clone();
    // Halving the width would leave the two lower right panes 22 and 23 columns.
    app.run(Action::EqualizePanes);
    assert_eq!(app.tabs[0].root, before);
    let wanted = "no room for equal panes of 24×6 or more";
    assert!(toast_texts(&app).iter().any(|t| t == wanted), "{:?}", toast_texts(&app));
    app.remove_tab(0);
}

#[test]
fn moving_panes_keeps_the_minimum() {
    // Two columns of 30, the right one split in two.
    let mut app = one_pane(60, 30);
    app.run(Action::SplitRight);
    app.run(Action::SplitDown);
    assert_eq!(app.pane_count(), 3);
    let before = app.tabs[0].root.clone();
    let lower = app.tabs[0].focus;
    let refused = "no room there: panes need at least 24×6";

    // A third column would be 20 wide.
    app.run(Action::MoveEdgeRight);
    assert_eq!(app.tabs[0].root, before);
    assert!(toast_texts(&app).iter().any(|t| t == refused), "{:?}", toast_texts(&app));
    // The same by dragging: no preview at the right edge, and a release there changes nothing.
    render(&mut app, 60, 30);
    assert_eq!(app.drop_at(lower, 59, 20), None);
    assert!(app.drop_too_small(lower, 59, 20));

    // A swap moves no divider, so it is always possible.
    app.run(Action::SwapUp);
    assert_ne!(app.tabs[0].root, before);
    app.run(Action::RotatePanes);

    // Into a tab that has two columns already.
    app.new_tab(std::env::temp_dir(), None, Some("other".into()));
    let (alone, first) = (app.tabs[1].focus, app.tabs[0].id);
    let trees = (app.tabs[0].root.clone(), app.tabs[1].root.clone());
    app.toasts.clear();
    app.move_pane_into_tab(alone, first);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!((app.tabs[0].root.clone(), app.tabs[1].root.clone()), trees);
    assert!(toast_texts(&app).iter().any(|t| t == refused), "{:?}", toast_texts(&app));
    app.remove_tab(1);
    app.remove_tab(0);
}

#[test]
fn a_shrunk_window_keeps_the_ratios_and_lets_a_divider_improve() {
    let mut app = one_pane(160, 30);
    app.run(Action::SplitRight);
    drag_divider(&mut app, Dir::Row, (0, 0));
    assert_eq!(widths(&app), vec![MIN_W, 160 - MIN_W]);
    let tree = app.tabs[0].root.clone();
    // 40 columns: the left pane gets 6 of them.
    render(&mut app, 40, 12);
    assert_eq!(widths(&app), vec![6, 34]);
    assert_eq!(app.tabs[0].root, tree, "a smaller window changes no ratio");
    app.run(Action::ResizeLeft);
    assert_eq!(app.tabs[0].root, tree, "the small pane does not get smaller");
    app.run(Action::ResizeRight);
    assert_eq!(widths(&app), vec![8, 32], "it can grow");
    drag_divider(&mut app, Dir::Row, (39, 0));
    assert_eq!(widths(&app), vec![40 - MIN_W, MIN_W], "until the other pane is at the minimum");
    for (w, h) in [(30, 8), (12, 4), (1, 1)] {
        render(&mut app, w, h);
        app.run(Action::ResizeLeft);
        app.run(Action::ResizeDown);
        app.run(Action::EqualizePanes);
        app.run(Action::FlipSplit);
        app.run(Action::SplitRight);
    }
    assert_eq!(app.pane_count(), 2);
    app.remove_tab(0);
}
