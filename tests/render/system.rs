//! System screen, its panel buttons and the boot sequence.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use noble::app::{App, View};
use noble::keys::Action;
use std::time::Duration;

use super::common::*;

#[test]
fn system_summarizes_the_visible_samples_and_keeps_memory_in_one_column() {
    let mut app = demo_app(160, 45);
    app.run(Action::System);
    app.sensors.cpu_hist = [10.0, 20.0, 30.0].into_iter().collect();
    assert!(render(&mut app, 160, 45).contains("avg 20%  peak 30%"));
    let compact = render(&mut app, 76, 24);
    assert!(compact.contains("RAM") && compact.contains("↓") && compact.contains("↑"), "{compact}");
    let tiny = render(&mut app, 30, 8);
    assert!(tiny.contains("Processes") && tiny.contains("PID") && tiny.contains("1000"), "{tiny}");
}

#[test]
fn system_and_overlays_render() {
    for (w, h) in SIZES {
        let mut app = demo_app(w, h);
        app.run(Action::System);
        assert_eq!(app.view, View::System);
        let text = render(&mut app, w, h);
        save(&format!("system-{w}x{h}"), &text);
        if w >= 90 {
            assert!(text.contains("Processes"));
            assert!(text.contains("code.exe"));
        }
    }
    let mut app = demo_app(110, 30);
    app.run(Action::Palette);
    save("palette-110x30", &render(&mut app, 110, 30));
    for c in "theme".chars() {
        app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
    let text = render(&mut app, 110, 30);
    save("palette-filtered-110x30", &text);
    assert!(text.contains("Theme: Ice"));
    app.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(app.overlay.is_none());

    app.run(Action::Help);
    let text = render(&mut app, 110, 30);
    save("help-110x30", &text);
    assert!(text.contains("KEYBOARD REFERENCE"));
    app.overlay = None;

    app.run(Action::Quit);
    save("quit-110x30", &render(&mut app, 110, 30));
}

#[test]
fn boot_sequence_renders() {
    let boot_at = |app: &mut App, ms: u64| {
        app.boot = Some(noble::app::Boot { started: std::time::Instant::now() - Duration::from_millis(ms), seed: 7 });
    };
    for (ms, name) in [(250u64, "open"), (1000, "converge"), (1500, "decode"), (2250, "hold"), (2850, "iris")] {
        for (w, h) in SIZES {
            let mut app = demo_app(w, h);
            boot_at(&mut app, ms);
            let text = render(&mut app, w, h);
            save(&format!("boot-{name}-{w}x{h}"), &text);
        }
        for (w, h) in [(1, 1), (3, 3), (5, 3), (20, 4), (200, 3), (3, 60)] {
            let mut app = demo_app(w, h);
            boot_at(&mut app, ms);
            render(&mut app, w, h);
        }
    }
    // Fully decoded: only the logo, inside the brackets.
    let mut app = demo_app(110, 30);
    boot_at(&mut app, 2250);
    let text = render(&mut app, 110, 30);
    for line in noble::ui::hud::LOGO {
        assert!(text.contains(line.trim_end()), "{text}");
    }
    assert!(text.contains('┌') && text.contains('┘'), "{text}");
    let letters = text.chars().filter(|c| c.is_ascii_alphanumeric()).count();
    assert_eq!(letters, 0, "no text besides the logo\n{text}");
    // The iris has opened over Home; once the boot ends the app draws on its own.
    boot_at(&mut app, 2850);
    let text = render(&mut app, 110, 30);
    assert!(text.contains("AI usage") && !text.contains(noble::ui::hud::LOGO[0]), "{text}");
    boot_at(&mut app, 3000);
    let text = render(&mut app, 110, 30);
    assert!(text.contains("Projects"), "{text}");
    app.tick();
    assert!(app.boot.is_none());
    // Narrow windows get a one-line logo.
    let mut app = demo_app(20, 8);
    boot_at(&mut app, 2250);
    assert!(render(&mut app, 20, 8).contains("NOBLE"));
}

/// System's Processes panel: "/ Filter" and "K Terminate" are buttons that do what the keys do; the
/// status bar lists only the keys the panel does not show.
#[test]
fn system_panel_buttons_run_the_keys() {
    use noble::app::{ConfirmAction, Hit, Overlay};
    let mut app = demo_app(120, 34);
    app.run(Action::System);
    let (text, buf) = render_buf(&mut app, 120, 34);
    save("system-buttons-120x34", &text);
    let bar = text.lines().last().unwrap();
    assert!(bar.contains("esc home") && !bar.contains("terminate") && !bar.contains("filter"), "{bar}");
    let filter = find_hit(&app, |h| *h == Hit::SystemFilter).expect("filter button");
    let kill = find_hit(&app, |h| *h == Hit::SystemTerminate).expect("terminate button");
    assert_eq!(filter.y, kill.y);
    assert_eq!(cells_text(&buf, filter).trim(), "/ Filter");
    assert_eq!(cells_text(&buf, kill).trim(), "K Terminate");
    // Without a selected process the button only says so, as the key does.
    app.system.selected_pid = None;
    click(&mut app, kill.x + 1, kill.y);
    assert!(app.overlay.is_none());
    // With one selected it asks first (the same confirmation as K); "No" keeps the process.
    let row = find_hit(&app, |h| matches!(h, Hit::Proc(_))).expect("a process row");
    click(&mut app, row.x + 5, row.y);
    render(&mut app, 120, 34);
    let kill = find_hit(&app, |h| *h == Hit::SystemTerminate).expect("terminate button");
    click(&mut app, kill.x + 1, kill.y);
    let Some(Overlay::Confirm(c)) = &app.overlay else { panic!("no confirmation") };
    assert!(matches!(c.action, ConfirmAction::Kill { .. }));
    render(&mut app, 120, 34);
    let no = find_hit(&app, |h| *h == Hit::ConfirmNo).expect("no button");
    click(&mut app, no.x, no.y);
    assert!(app.overlay.is_none());
    // The filter button starts the filter as "/" does; Esc leaves it.
    render(&mut app, 120, 34);
    let filter = find_hit(&app, |h| *h == Hit::SystemFilter).expect("filter button");
    click(&mut app, filter.x + 1, filter.y);
    assert!(app.system.filtering && app.system.filter.is_empty());
    app.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert!(!app.system.filtering);

    // Small sizes: a button that does not fit is left out, never cut in half.
    for (w, h) in [(90, 28), (60, 18), (40, 12), (30, 8)] {
        let mut app = demo_app(w, h);
        app.run(Action::System);
        let (text, buf) = render_buf(&mut app, w, h);
        save(&format!("system-buttons-{w}x{h}"), &text);
        match find_hit(&app, |h| *h == Hit::SystemFilter) {
            Some(r) => assert_eq!(cells_text(&buf, r).trim(), "/ Filter", "{w}x{h}"),
            None => assert!(!text.contains("Filt"), "{w}x{h}: {text}"),
        }
        match find_hit(&app, |h| *h == Hit::SystemTerminate) {
            Some(r) => assert_eq!(cells_text(&buf, r).trim(), "K Terminate", "{w}x{h}"),
            None => assert!(!text.contains("Termi"), "{w}x{h}: {text}"),
        }
    }
}

/// System with a kept filter: Esc clears the filter, so the hint bar says "esc clear" until it is empty.
#[test]
fn system_filter_hint_says_esc_clears() {
    let mut app = demo_app(120, 34);
    let key = |app: &mut App, c: KeyCode| app.on_key(KeyEvent::new(c, KeyModifiers::NONE));
    app.run(Action::System);
    let text = render(&mut app, 120, 34);
    assert!(text.lines().last().unwrap().contains("esc home"), "{text}");
    key(&mut app, KeyCode::Char('/'));
    for c in "zzqx".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    key(&mut app, KeyCode::Enter);
    assert!(!app.system.filtering);
    assert_eq!(app.system.filter, "zzqx");
    let text = render(&mut app, 120, 34);
    assert!(text.lines().last().unwrap().contains("esc clear"), "{text}");
    assert!(!text.lines().last().unwrap().contains("esc home"), "{text}");
    key(&mut app, KeyCode::Esc);
    assert!(app.system.filter.is_empty());
    assert_eq!(app.view, View::System, "the first Esc only clears the filter");
    let text = render(&mut app, 120, 34);
    assert!(text.lines().last().unwrap().contains("esc home"), "{text}");
    key(&mut app, KeyCode::Esc);
    assert_eq!(app.view, View::Bridge);
}

/// The panel titles are in sentence case, as on Home ("Projects", "AI usage"); "CPU" stays upper case.
#[test]
fn system_panel_titles_are_sentence_case() {
    let mut app = demo_app(120, 34);
    app.run(Action::System);
    let text = render(&mut app, 120, 34);
    for title in ["CPU", "Memory · Net · Disk", "Processes"] {
        assert!(text.contains(title), "{title}\n{text}");
    }
    for old in ["MEMORY", "PROCESSES"] {
        assert!(!text.contains(old), "{old}\n{text}");
    }
}

/// At 150 columns NAME keeps its natural width (16 for these short names) so the numbers stay next to the names, the
/// CPU bar takes the rest, and MEM ends one column in from the panel's right border. Bars fill relative to the busiest
/// listed process: code.exe (12.4%) is full, and msedge.exe (8.1%) is 65% of the busiest.
#[test]
fn process_bars_fill_relative_to_the_busiest() {
    use noble::app::{Hit, SortKey};
    let mut app = demo_app(150, 42);
    app.run(Action::System);
    let (text, buf) = render_buf(&mut app, 150, 42);
    save("system-150x42", &text);
    let cpu = find_hit(&app, |h| *h == Hit::SortCol(SortKey::Cpu)).expect("CPU header");
    let mem = find_hit(&app, |h| *h == Hit::SortCol(SortKey::Mem)).expect("MEM header");
    let bar_x = cpu.right() + 1;
    let bar_w = mem.x - bar_x;
    assert!(bar_w > 40, "the CPU bar takes the spare width\n{text}");
    let name = find_hit(&app, |h| *h == Hit::SortCol(SortKey::Name)).expect("NAME header");
    assert_eq!(name.width, 16, "NAME keeps its natural width\n{text}");
    let border = (0..150).rev().find(|&x| buf[(x, mem.y)].symbol() == "│").expect("the panel's right border");
    assert_eq!(mem.right() + 1, border, "MEM ends one column in from the border\n{text}");
    // Empty cells of a bar are drawn in the line color; every other bar cell is filled.
    let line = app.theme.line;
    let filled = |y: u16| (bar_x..bar_x + bar_w).filter(|&x| buf[(x, y)].fg != line).count();
    let (_, y) = find_text(&buf, "code.exe", 0).expect("code.exe row");
    assert_eq!(filled(y), bar_w as usize, "the busiest process fills its bar\n{text}");
    let (_, y) = find_text(&buf, "msedge.exe", 0).expect("msedge.exe row");
    let want = (8.1 / 12.4 * bar_w as f64).floor() as usize;
    assert!(
        filled(y).abs_diff(want) <= 1,
        "8.1 of the busiest 12.4 is 65% of the bar: {} of {bar_w}\n{text}",
        filled(y)
    );
}

/// F15: clicking a middle visible row of a scrolled process list selects it without jumping the list.
#[test]
fn clicking_scrolled_process_row_keeps_its_screen_position() {
    use noble::app::Hit;
    use noble::sensors::ProcInfo;
    let mut app = demo_app(110, 30);
    if let Some(last) = app.sensors.last.as_mut() {
        last.procs = (0..40u32)
            .map(|i| ProcInfo {
                pid: 1000 + i,
                started: 0,
                name: format!("proc-{i:02}"),
                cpu: 40.0 - i as f32,
                mem: 10 << 20,
            })
            .collect();
        last.proc_count = 40;
    }
    app.run(Action::System);
    app.system.selected_pid = Some(1030);
    render(&mut app, 110, 30);
    let visible: Vec<(u32, ratatui::layout::Rect)> = app
        .hits
        .iter()
        .filter_map(|(r, h)| match h {
            Hit::Proc(pid) => Some((*pid, *r)),
            _ => None,
        })
        .collect();
    assert!(visible.len() >= 6);
    let (target_pid, target_rect) = visible[visible.len() / 2];
    click(&mut app, target_rect.x + 4, target_rect.y);
    assert_eq!(app.system.selected_pid, Some(target_pid));
    render(&mut app, 110, 30);
    let after = find_hit(&app, |h| *h == Hit::Proc(target_pid)).expect("clicked process stays visible");
    assert_eq!(after.y, target_rect.y, "process row stayed at the same screen row after click");
}
