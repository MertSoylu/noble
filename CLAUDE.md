# CLAUDE.md

This file provides guidance to AI coding agents (Claude Code, Codex and others) when working with code in this
repository.

> **`CLAUDE.md` and `AGENTS.md` must stay identical.** Whenever you change one, copy it byte for byte to the
> other in the same change (e.g. `cp CLAUDE.md AGENTS.md`).

# NOBLE — development notes

A HUD terminal workspace written in Rust (edition 2024, 1.95+) with ratatui. See `README.md` for features,
keys and the config schema, and `CONTRIBUTING.md` for the contributor guide.

## Commands
- `cargo test` — unit + headless render + real PTY + end-to-end tests (all must pass)
- `cargo test --test render` — render/PTY tests only; `cargo test --test render <fn_name>` for a single test
- `cargo test --lib <module_or_test_name>` — unit tests inside `src/` only
- `cargo test --test e2e` — runs the compiled binary end to end inside a pseudo-terminal
- `cargo test --test fuzz` — random and hostile input to the outside-data parsers (deterministic; `NOBLE_FUZZ_SEED`, `NOBLE_FUZZ_SCALE`)
- `cargo test --release --test e2e idle -- --ignored --nocapture` — idle CPU/RAM measurement (`#[ignore]`)
- `cargo test --release --test render heavy_output -- --ignored --nocapture` — 50k-line output throughput
- `cargo clippy --all-targets` — kept warning-free
- `cargo fmt` — `rustfmt.toml` (max_width 120)
- `cargo deny check` — RustSec advisories, license allow-list, bans and sources (`deny.toml`; install with
  `cargo install cargo-deny --locked`). A new dependency's license must be added to `deny.toml` after review.
- CI: `.github/workflows/` — `ci.yml` (fmt, clippy `-D warnings` and tests on Windows/Linux/macOS, `shellcheck
  install.sh`, a static linux-musl build, MSRV, cargo-deny), `audit.yml`,
  `release.yml` (`gh workflow run release.yml --ref <branch>` builds without publishing)
- MSRV: `rust-version` in `Cargo.toml` is the oldest Rust the CI `msrv` job builds with; raise it (and the
  README/CONTRIBUTING mentions) when a dependency needs a newer one
- `cargo run --example screenshots` — regenerates the README SVG screenshots
- `cargo run -- --no-boot` — run without the boot animation; `--paths` prints the config/data locations
- `NOBLE_HOME` moves the config and data directory (to experiment without touching the real config)

## Rules
- **Language:** everything is written in **English**: documentation (README, CONTRIBUTING, CHANGELOG, this
  file, workflow and config comments), issue/PR text, commit messages, code identifiers, code comments and UI
  text. This overrides any personal language preference.
- **Dev build — ask first:** after a change, ask the user whether to update the dev build; run it only on a yes.
  On Windows run `cmd /c "%CD%\install.cmd"` (from PowerShell use the full path; the relative name is not found),
  on Linux/macOS `./install.sh`, so the user can open the latest state by typing `noble-dev`. The scripts build in release mode and install
  `~/.cargo/bin/noble-dev(.exe)`; they never touch the stable `noble` and work while noble-dev is running.
  `noble-dev` shows "NOBLE dev" in the top bar and saves its session to `session-dev.json`
  (`util::is_dev_build`); config and data are shared.
- **Windows, Linux and macOS are equal platforms.** Every feature must work on all three, or degrade gracefully
  where the OS lacks something (e.g. no desktop over SSH: `util::has_desktop`). This machine has no Mac or
  Linux: those run in CI only. macOS specifics: login shells by default, the Keychain for AI logins
  (`keychain_has`), Option as Meta for `alt+` keys, `/var` → `/private/var`, case-insensitive paths, `/bin/bash`
  3.2. When touching OS-specific code:
  - Keep platform branches small and side by side (`cfg!(windows)` / `#[cfg(...)]` in the same function), each
    with a comment naming what the other platform does; never leave a platform with a silent no-op.
  - Name things by what they do, not by the OS (paths via `dirs`, programs via `util::which`, `Path` joins —
    no hard-coded `\` or `/`, `.exe` or drive letters outside Windows-only branches).
  - Shells: PowerShell and cmd on Windows; bash (3.2 too), zsh and fish everywhere (Git Bash too); a new shell feature
    needs all of them (`term/pane.rs` `ShellKind`, `term/integration.rs`).
  - Tests that need a real shell or tool run on every platform, choosing the command per OS, and cover every
    installed shell; a platform-specific test returns early on the others with a comment saying why. Every CI
    job must stay green — a change is not done while one fails.
  - User-facing docs (README, config comments, UI text) describe all three platforms.
- README images are generated with `cargo run --example screenshots` (`docs/assets/*.svg`, fake data);
  regenerate them when a screen shown in the README changes. The banner (`docs/assets/banner.svg`) is
  hand-written.
- After a UI change run `cargo test --test render` and review the `target/audit/*.txt` dumps (overflow,
  alignment, small sizes: 160×45 … 30×8).
- Drawing functions write to the `Buffer` only through the `ui/hud.rs` primitives or a bounds-checked
  `buf.cell_mut(..)` (as in `ui/mod.rs`, `ui/overlay.rs`); never index it. `ui::draw` also updates layout state
  (`sync_layout`, `hits`, the slide animation), so it is not a pure function of `App`.
- State only changes on the main thread; background jobs send an `AppEvent`. The one deliberate exception:
  a pane's PTY reader thread feeds the shared `vt100` parser and `Callbacks` and answers terminal queries itself
  (DSR/DA, DECRQM, XTVERSION, OSC 4/10/11/12 colors, `CSI ? 996 n`; queued to the pane's writer thread, like keys).
- Network/CLI errors never panic: providers return `Err(String)`, the UI shows the cache with "~".

## Architecture (parts that span several files)
- **lib + bin split:** all logic lives in the crate under `src/lib.rs`; `main.rs` only does terminal setup,
  panic safety and the frame loop. Tests build `noble::app::App` directly and draw it with `TestBackend` —
  keep new state/screens reachable from tests.
- **Event flow:** input, sensors, project scan, git, the AI collector and a reader/waiter thread per shell send
  `event::AppEvent` over a single `mpsc` channel; `App` (`app/mod.rs`) handles them in the main loop.
  New background job = new `AppEvent` variant + a matching branch in `App`.
- **App submodules:** `app/mod.rs` holds the state types and the event dispatch (`App::handle`, `apply`, `tick`);
  `notify.rs` (toasts, notices, the update notice, PTY output → notifications), `redraw.rs` (animations and the
  next wake-up), `session.rs` (auto-save, restore, shutdown), `power.rs` (battery, clock, sensor rate), `reload.rs`
  (live config reload), `git.rs` (git status requests), `arrange.rs` (rearranging panes: swaps, moves next to a pane
  or along an edge, rotation, flips and moves into another tab, and the title drag `Drag::Pane` with its `PaneDrop`;
  the tree operations are in `term/layout.rs`) and `quota.rs` (quota warnings from the cached numbers: a full
  quota on a launcher, the agent pane's `⚠ 5h 92%`, the reset notice) hold the methods on `App`.
- **Redraw (battery-friendly):** there is no fixed frame rate. `App::handle` returns `true` if the event changed
  something visible (e.g. a sensor event while in a terminal returns `false`); anything that changes over time
  (clock, animation, spinner, toast timeout, cursor blink) must be added to `App::redraw_after`, otherwise it
  freezes on screen. Non-event changes are reported via `dirty`/`take_dirty`.
  ≤60 fps under output; an idle terminal redraws once a minute, Home once a second (off battery only).
- **Background work follows what is visible:** sensors via `SensorMode` (System: 1 s including the process
  list, Home: 1 s — 2 s on battery, otherwise 5 s), git status when a command finishes / Home opens / for a
  changed repo, AI quota only while Home is open (`AiReq::Visible`; entering Home fetches at once only if the
  last fetch is older than 30 s, `AiReq::Refresh` — config change, R key — fetches even while Home is hidden).
  Listening ports (every 10 s, 30 s on battery) and the selected project's PR/CI state (60 s, 180 s on battery,
  or at once when its branch changed) are requested only while Home is open (`app/live.rs`).
  The process list refreshes at most every ~1.9 s. On battery (`App::on_battery`, `app/power.rs`) the Home clock has no
  seconds and does not blink.
  When adding periodic work, run it only while the relevant screen is open; measure with
  `cargo test --release --test e2e idle -- --ignored --nocapture` (CPU ms per minute).
- **Effects:** `app/fx.rs` (`App::fx`) holds the short UI effects (fades, flashes, list glides, value tweens).
  Drawing code reports what it sees (`observe_*`) and a change from the previous frame starts an effect;
  `fx.busy()` keeps `App::animating` true until the final frame is drawn. They play only while
  `App::anim_on` (the `animations` setting, and `animations_on_battery` on battery); off, every query
  returns the final state, so render tests turn animations off.
- **Focus mode:** `app/focus.rs`. On a terminal tab with the flag on (`terminal.focus_mode`, prefix f, Settings),
  `App::body()` is the whole screen and `ui::draw` skips both bars. The panes on the last row then drop their bottom
  line (`Outline::open_bottom`, `ui::pane_outline`'s `bars_hidden`), so the terminal reaches that row. A zoom animation
  decides it with `ui::terminal::zoom_open_bottom`: a pane that reaches the last row at either end of the zoom draws no
  bottom line during it, so none pops away on arrival. `App::focus_reveal` draws the bars over the panes without a
  resize: the bottom bar only while the prefix is armed (the update notice is drawn with it, so it shows only then), the
  top bar once the pointer has rested on row 0 for `EDGE_DWELL` (`track_focus_edge` runs on every mouse event and only
  row 0 starts a dwell, never on a pane's buttons or its title text (`on_title_text`), so the top panes' titles stay
  clickable and draggable; moving onto either hides a revealed bar; `redraw_after` wakes for it). Nothing else covers the last row, so a program's mouse clicks
  there reach it. Other tabs' markers show as the `Hit::FocusAlert` chip on the top row (the pane title row), at the
  rightmost place on that row with no click target under it (`ui::alert_slot`: a pane's buttons with their brackets, a
  failed command's badge, a divider); no chip when there is no such place. A config reload changes the flag only when
  the file's value changed.
- **Project picker:** `app/picker.rs` (state `PickerState` in `Overlay::Picker`, rows from `App::picker_rows`, matching
  in `refilter`) and `ui/picker.rs` (drawing; rows are `Hit::PickerRow`). Only the generic actions ask
  (`App::request_new_tab`, `App::split`; `terminal.project_picker`); everything that knows its folder or command calls
  `new_tab` / `split_with_in` directly. Nothing is spawned until a row is chosen. A split keeps the `PaneId` it was asked
  for, not the focus: `check_picker` (on `PtyExit`) closes the picker when that pane is gone, and `picker_choose` checks
  the room again. The rows come from what is already known (`App::projects`, recents, `repository_containing` for the
  branch): opening it scans nothing and never touches a network path. A chosen folder other than the first row's is
  probed with a timeout (one that is gone would start a shell in home); the reason is shown in the box, which can cover
  the toasts (`PickerState::error`). A split's picker is drawn in the new pane's tile when that is at least 36×10, else as a centered box. Tests with the
  shared `demo_app` run with the picker off; its own are in `tests/render/picker.rs`.
- **Minimum pane size:** `term/layout.rs` `MIN_W`×`MIN_H` (tile size, frame included), enforced there:
  `Node::can_split`, `resize` (dividers and, through `nudge`, the resize keys; it stops at the limit) and
  `keeps_minimum` (equalize, `app/arrange.rs` moves, a pane moved into a tab). `keeps_minimum` compares with the layout
  before, so a tab the window has shrunk below the minimum is never locked: swaps pass and panes can still grow. A new
  way to change a tree must go through one of these. A shrinking window changes no ratio.
- **Mouse/hit-test:** `ui/*` drawing functions fill `hits: Vec<(Rect, Hit)>` while drawing; `app/input.rs`
  resolves clicks from that list (most recently added first). New clickable element = `app::Hit` variant +
  `hits.push` in drawing + handling in `input.rs`. Hover highlighting is based on the same list.
- **Shared list scroll:** `hud::scroll_range` / `hud::scroll_into_view` (`ui/hud.rs`) and `app::ListScroll`
  (`app/mod.rs`) keep the viewport offset for every scrollable list (Home projects, System processes, Settings,
  Key bindings, Palette, Project picker, Menus, Theme/Scheme pickers, Launchers, Agent hooks, Agent Inbox, Help).
  The view moves only when the selection leaves it, so clicking or double-clicking a visible row never jumps it
  under the pointer before the second click.
- **Theme contrast on raised/selected rows:** `Theme::dim_color_on(bg)` / `Theme::dim_on(bg)` (`theme.rs`) keep
  `self.dim` on `self.bg` (unselected dim text stays untouched) and lift dim text on `raised`, `sel_bg` or
  `sel_strong` toward `self.fg` only when needed to reach 3:1 WCAG contrast. `theme_contrast_meets_wcag` checks
  those pairs, and `sel_bg_and_raised_are_distinguishable` checks `ΔE2000 ≥ 2.0` and distinct `rgb_to_256`
  indices across all themes.
- **Tab bar chips & numbers:** `ui/mod.rs` shows dim `1`–`9` digits (`TabCell::num`/`show_num`) when all tabs fit
  with them and always while `prefix_armed` (dropped before hiding a tab); `glyph_fixed` collapses fixed tabs
  (`⌂`/`▤`/`⚙`) whenever user tabs overflow or `width < 80`; hidden-tabs chips (`‹N`, `N›`) and `focus_alert`
  share `tab_chip_marker`, which combines `tab_marker` with `tab_agent_state` (`NeedsYou`/`Error`).
- **Home layout & Help wrapping:** `ui/bridge.rs` shares panel height between a scrolled project list (`↓ N more`)
  and the project card (`CARD_MIN = 6`) unless the panel is smaller than `LIST_MIN + 1 + CARD_MIN`, fills
  launchers in order ending with `Hit::MoreLaunchers` (`+N ›`), and shrinks `ai_panel` / `quota_strip` to compact
  or highest-usage rows with `+N more` so no provider is hidden silently. `app/help.rs` sizes `key_w` per section
  and wraps long descriptions into `Line::Wrap` via `ui::overlay::wrap_text` before balancing columns.
- **Vendored vt100 and reflow:** the emulator is `src/vt100/` (vt100 0.18.1, MIT, `LICENSE-MIT` kept; owned code,
  it does not follow upstream). `Screen::set_reflow(true)` (set in `Pane::spawn` on every platform) makes
  `Grid::set_size` rewrap the primary grid and its scrollback on a column change (`reflow.rs`; rows carry a `wrapped`
  flag, a wide character moved by the edge leaves a leading spacer); the alternate screen still truncates and pads.
  `set_pull_history(false)` on Windows: ConPTY repaints from its own viewport top (and does not join it to the
  history above), so a taller pane adds blank rows at the bottom instead of pulling history down, a wider screen
  starts a line of its own at its first row, and `Pane::resize` resizes the emulator before the PTY so the repaint
  lands on the reflowed rows. `Screen::history_dropped()` counts lines that scrolled out and
  `reflow_epoch()` changes whenever lines are renumbered; `pane::screen_base` (`history_dropped + scrollback_len`)
  gives a line its stable number, which search matches (`SearchState`, `ScrollText`), OSC 8 spans and
  `scroll_mark` use, and the mouse selection (`Selection::holds`). On an epoch change search is redone and OSC 8 links
  are dropped. Reflow is eager (about 100 ms at 100k rows, a few ms at the default history). NOBLE also added what
  `xterm-256color` promises and upstream lacked: the DEC line drawing set (SO/SI, `ESC (`), autowrap off, insert mode,
  `CSI Z`, `CSI s`/`u`, `ESC D`/`E` and titles holding `;` (`modes_tests.rs`); `shell_prompt` turns off what a
  program left on (`Screen::reset_program_modes`).
- **Vendored portable-pty:** `src/pty/` is `portable-pty` 0.9.0 with the changes of wezterm's commit
  e68a8ec27727fbbda15e07f0a0737cd5e16481f6 (`pty` and `filedescriptor` folders; MIT, `LICENSE.md` in each folder). The
  `pty/mod.rs` header lists every difference from upstream. It is vendored because crates.io's 0.9.0 pins nix 0.28
  (a future-incompatibility warning) and has an inverted `TerminateProcess` check, and upstream has released nothing
  since. The ConPTY flags, the `CommandBuilder` environment (on Windows the registry reads) and the Unix pty setup are
  upstream's: a change there needs a run on Windows (`cargo test --test e2e`). On Windows `conpty.dll` is searched for
  only in the folder of `noble.exe` and System32 (never the current folder or PATH); without one, kernel32's ConPTY is
  used. Unix uses nix 0.32's `access` and `tcgetattr` only. To update: take the files of a newer upstream commit and
  reapply the listed differences.
- **Terminal:** `term/layout.rs` pure split tree (knows nothing about PTYs), `term/pane.rs` PTY + `vt100` +
  shell integration (cwd tracking via OSC 7 / OSC 9;9; the pane's writer thread is the only writer to the PTY
  (`PtyInput`), so `Pane::write` never blocks on a program that does not read; `Pane::cwd` checks a reported folder
  on a background thread (`AppEvent::PaneCwd`), and a network path is shown (`shown_cwd`) but never checked or used;
  `Pane::spawn_cwd`, the folder a split or new tab starts in, may wait a bounded time: the Unix foreground program's
  folder, PowerShell's newest child's folder while a command runs (it has no job control), then the reported one, then
  the shell process's own folder (not PowerShell or WSL)),
  `term/osc.rs` the vt100 `Callbacks` (OSC parsing, hyperlinks), `term/input.rs` xterm key/mouse encoding and AltGr
  handling. A pane's environment has `TERM_PROGRAM=NOBLE` and no outer terminal's identity variables
  (`pane::is_outer_terminal_var`: kitty, WezTerm, Ghostty, Konsole, Windows Terminal, iTerm2, VTE, tmux, TERMINFO);
  SSH, locale and VS Code's `VSCODE_*` variables stay (`VSCODE_IPC_HOOK_CLI` lets `code file` reuse the window).
- **Shell integration:** PowerShell gets a prompt wrapper (`PWSH_CWD_HOOK`), cmd a `PROMPT` (only when
  `PROMPT` is not already set in NOBLE's environment); bash (`--rcfile`; login arguments use the separate
  `bash_login` script), zsh (`ZDOTDIR`) and fish (`--init-command`) get scripts from `term/integration.rs`,
  written to `<data>/shell/` before a pane starts (`ShellSpec::prepared`). The scripts source the user's own
  config first, then emit OSC 7 on every prompt; Git Bash/Cygwin paths are turned into Windows paths. Arguments
  that replace the config (`--norc`, `-f`, `-N`, `--rcfile`, `-c` …) disable the integration.
- **Clipboard:** `clipboard.rs` keeps one `arboard` handle for the whole run (X11 serves copied text from the
  owning process); without a system clipboard copied text goes out as OSC 52.
- **Terminal queries and modes:** `term/osc.rs` `Callbacks` answers XTVERSION and DECRQM and tracks the DEC modes
  vt100 passes to `unhandled_csi` (`TRACKED_MODES`: 1004 focus reports, 1047, 2026 synchronized output, 2031 color
  notices); `OscScan` (reader thread) finds the terminator of OSC color queries, which vt100 does not pass on.
  `term/colors.rs` `ColorReport` is the palette snapshot (built from `TermPalette::resolve`, shared as
  `App::colors`, written only by the main thread in `App::sync_color_reports`, `app/reports.rs`); a light/dark flip
  sends `CSI ? 997` to panes with 2031. Synchronized output: while a block is open the reader still feeds the parser
  but holds back `PtyOutput` (`Pane::release_sync` from `App::tick` after `SYNC_TIMEOUT` 150 ms); drawing shows
  the pane's copy of its last view (`Pane::remember_view`/`held_view`) meanwhile. The wait is also counted from the
  first chunk held since the last drawn frame (`Callbacks::hold_frame`/`hold_left`/`frame_shown`), so frames written
  back to back cannot freeze the pane. Focus reports are sent by
  `App::sync_focus_reports` after every event and action when the focused pane or window focus changes.
  Kitty keyboard protocol: `Callbacks::kitty` holds one flag stack per screen (index 0 main, 1 alternate;
  `kitty_stack`): push `CSI > f u`, pop `CSI < n u`, set `CSI = f ; m u`; the query `CSI ? u` is answered from
  `kitty_flags` (the top of the shown screen's stack, 0 when empty). Flags pass `kitty_mask`, so only
  `KITTY_DISAMBIGUATE` (flag 1) is stored; the depth is `KITTY_MAX_DEPTH` 16 (a push onto a full stack drops the
  oldest). `reset_modes` (RIS, from `pane::feed`) and `shell_prompt` clear both stacks. Kitty ask (`Callbacks::kitty_asked`, one
  flag for both screens): the query `CSI ? u` sets it, a push or a set (`CSI = f ; m u`) on either screen clears it even
  when the masked flags are 0 (the program manages the protocol itself), `reset_modes` and `shell_prompt` clear it, and a
  pop leaves it alone. It says a program asked but NOBLE's answer may have been lost (Claude Code's first-run trust
  dialog), so `encode_key` sends a Shift-only Enter as `CSI 13 ; 2 u` while flag 1 is off and the ask is set. Ctrl+Enter
  is not part of it. win32-input-mode (`WIN32_INPUT`,
  `CSI ? 9001 h`) is set once by ConPTY at startup and `reset_modes` keeps it: the program did not ask for it, and the
  console records must not stop when a program resets. A program's own `CSI ? 9001 l` turns it off. `pane::key_mode`
  reads the shown screen into `term/input.rs` `KeyMode { app_cursor, kitty, kitty_asked, win32 }`; `encode_key(ev, mode)`
  applies the precedence: kitty flag 1 first, then the Shift+Enter ask fallback, then the win32 key-down and key-up
  records (`win32_key`: Enter with Shift or Ctrl, Esc, Ctrl+Tab, Ctrl+Backspace), then the legacy bytes.
- **Outer keyboard:** `main.rs` `enter_terminal` (Unix only) asks `crossterm::terminal::supports_keyboard_enhancement()`
  (not for `TERM=dumb`) and, when it answers, pushes `DISAMBIGUATE_ESCAPE_CODES | REPORT_ALTERNATE_KEYS` (`CSI > 5 u`),
  recording `KEYBOARD_PUSHED`. `restore_terminal` pops it before it leaves the alternate screen, because the outer kitty
  stack is kept per screen. Windows pushes nothing (the console API reports Shift and Ctrl with Enter).
  `keys::legacy_key` folds Ctrl+i, Ctrl+m and Ctrl+[ back to Tab, Enter and Esc for NOBLE's own screens and bindings (a
  pane keeps the event as it came); `App::on_key` (`app/input.rs`) drops Super, Hyper and Meta there;
  `Chord::from_event` normalizes Alt+Shift+letter chords.
- **Notifications to panes:** every pane notification goes through `App::notify` with a `ToastTarget::Pane { tab,
  pane }`; a click (`toast_clicked`) or `⏎` in the notification list (`PaletteCmd::Notice`) switches to it, a closed
  tab or pane only dismisses; `ctrl+y` copies. A pane is "seen" only when it is in `App::visible_panes` (zoom counts)
  and `window_focused != Some(false)`: when only window focus is missing, `notify` rings, sends `outer_notice` and
  appends to `notices` without piling toasts onto the visible tab.
- **Early shell exit:** `AppEvent::PtyExit` carries `Option<ExitStatus>` from `PaneChild::watch`. When an unused pane
  (`Pane::used == false`) exits within `EARLY_EXIT_WINDOW` (2 s) or fails before its first prompt (`should_keep_on_exit`),
  it stays open with `Pane::exited_early` showing its output and `exit_bar` (`Hit::PaneRestart`, `Hit::PaneCloseExited`;
  `⏎`/`r` calls `App::restart_pane` in place, `x` closes), keeping the saved session intact. A user-ended shell
  (`used == true`) closes immediately as before.
- **`noble doctor`:** `doctor.rs` (`gather` probes read-only and bounded, `render` is a pure function of `Facts`),
  run from `main.rs` before the terminal opens; it must stay free of secrets and honor `ai::isolated`.
- **Prompt signal:** `term/osc.rs` `Callbacks` sets the `prompt` flag on every prompt (OSC 7 / 9;9 / 133 A or D);
  `App::on_pty_output` (`app/notify.rs`) treats it as "command finished" → that repo's git status is refreshed with
  `ProjectReq::Refresh`, and a long command in a background tab raises a notification (`notify`).
  OSC 9 text / OSC 777 and the bell put an `alert` (◆) on the tab the same way.
  NOBLE's hooks send `OSC 133;D;<exit code>` before the directory (cmd.exe cannot; the first code of a prompt
  wins) and `OSC 133;C` when a typed command starts (bash 4.4+ `PS0`, zsh `preexec`, fish `fish_preexec`,
  pwsh's wrapped `PSConsoleHostReadLine`; `Pane::start_marks`/`ran`). A command that ran
  (`Pane::command_ran`: the C mark, or for cmd.exe and bash 3.2 a typed line and the last Enter) becomes
  `Pane::last_result`, shown in the pane title (`ui/terminal.rs` `result_badge`), and a running one shows a
  live timer whose redraws `App::redraw_after` schedules (`pane::live_timer_next`).
- **Progress reports:** `term/osc.rs` stores OSC 9;4 (`Progress`: states 1 normal, 2 error, 3 indeterminate, 4 paused;
  state 0 clears) in `Callbacks::progress`, and the prompt marks clear it (`shell_prompt`). `Pane::progress` and
  `take_progress_changed` read it on the main thread; a change redraws in `on_pty_output`, also from a background tab.
  `App::agent_state` makes an agent without hooks Working while its report is busy (`pane_busy`); the title badge is
  `ui/terminal.rs` `progress_badge`, the tab's busy dot `ui/mod.rs` `tab_cell`. A busy report with no percentage spins
  through `agent_spinning` (`redraw_after`), never on battery.
- **State of a typed claude:** `app/claude_live.rs`, the fallback for a Claude pane without hooks or a report of its own
  (`App::unreported_claudes`; `Pane::runs_claude`: the running command, or a title that named Claude since the last
  prompt). Claude reports with OSC 7501 only after an answer to its query, and Windows' ConPTY answers `CSI c` itself and
  swallows the OSC 7501 reply, so there it never does. NOBLE then asks `claude agents --json` (documented; `bg.rs`
  `BgRequest::Panes`, the same thread as Home's list) and finds each pane's session by process ancestry (`match_panes`),
  never by folder. A reading starts a process, so `due_at` ties it to output: 1.5 s after it went quiet, or while it
  goes on in a session read as not working, at least 5 s apart (15 s on battery); no new output, no reading. The answer
  (`AppEvent::ClaudePanes`) is stored as an `AgentReport`; `App::pane_report` returns the pane's own report first, then
  the reading. Idle after working is stored as Done, so it notifies; idle at the first reading does not.
- **Agent state reports:** `term/osc.rs` implements the OSC 7501 Program Status Protocol: `7501;?` is answered in the
  reader path in order with other terminal replies (`STATUS_QUERY_REPLY`:
  `ESC ]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth ST`); reports are parsed per spec
  (value charset, sequence/field limits, whitespace trimming, last key wins, strict base64 with optional padding,
  control characters refused, bidi/invisible characters disarmed and truncated to 120 cols) into per-id
  `Callbacks::status_records` (capped at `MAX_STATUS_RECORDS` 256, LRU eviction, parent/child clearing and nearest
  ancestor `app` inheritance; `claude-code` maps to `Agent::Claude`), summarized into `Callbacks::agent_report`
  (blocked anywhere wins; otherwise the root decides, with a working child counting when the root is absent or idle).
  RIS (`reset_modes`) and the prompt marks (`shell_prompt`) clear all records. `App::agent_state` uses it after the
  hook record and before the launcher guess (`report_state`: blocked is NeedsYou, done is Idle); `take_agent_report_changed`
  redraws in `on_pty_output` and `App::on_agent_report` notifies for report-only panes (no hook record; hook records
  keep precedence and avoid duplicates; `idle` never notifies) on blocked, done and error via `App::notify`. It is
  OpenCode 2's only per-pane state and gives hand-typed Claude Code (2.1.295+) live state without global hooks.
- **Command blocks:** `term/blocks.rs` (pure: `CommandBlock`, the epoch and history pruning, the context line, the
  agent size cap) and `Callbacks::blocks` (`osc.rs`: `133;C` opens a block with the typed line above the cursor, `133;D`
  closes it with the exit code). Line numbers are `screen_base` based; a column change (reflow) drops every block.
  `Pane::step_command` / `show_last_output` / `block_lines` read them; `app/blocks.rs` holds the actions (jump, copy,
  send to the agent of the tab or the last one used, pasted never run). The ✗ badge is `Hit::CommandBadge`.
- **Agent resume:** `hooks/resume.rs` reads each agent's session id from its hook payload (`session_id`; Copilot
  `sessionId`; OpenCode `properties.sessionID`, or the plugin's `rootSessionID` for a subagent's event; Antigravity
  `conversationId`; Cursor keeps none, since its `--resume`
  takes the CLI session id, not the `conversation_id` its hooks carry) into
  `HookRecord.session`; `valid_id` keeps only `[A-Za-z0-9_-]` up to 128 characters, also when a session file is read
  back. `App::agent_resume` keeps the last id per pane (dropped in `forget_agent`). `save_node` writes
  `SavedNode::Leaf.launch` and `.resume` only while the launcher still runs (`Pane::launch_running`), its agent is
  still detected, or the pane is kept after an early exit (`Pane::is_exited`), and `.resume` only when the launcher
  runs that agent (`resume_command`); `build_node` restores it through the launcher's own command, so session restore, workspaces and
  prefix `T` share it. `[terminal] resume_agents` (default on) turns both off. Home: `projects::claude_activity` stats
  `$CLAUDE_CONFIG_DIR/projects` (else `~/.claude/projects`, via `hooks::claude::config_dir`) in the scan thread (never
  a transcript; `None` under `ai::isolated`); `Hit::ClaudeContinue` runs `continue_command`.
- **Agent Inbox:** `app/inbox.rs` (state `InboxState` in `Overlay::Inbox`, the list `App::inbox_items`, sorted longest wait
  first, the selection follows its pane and falls back to its place: `resolve`) and `ui/inbox.rs` (drawing; rows are
  `Hit::InboxRow(pane)`, Home's chips `Hit::Inbox`, empty-inbox hooks prompt `Hit::InboxHooks`). The preview reads
  `Pane::live_rows` (the live screen whatever the scroll offset). Quick answers are for Claude permission prompts only:
  `permission_record` (or a Claude OSC 7501 `kind=permission` report) and `permission_options` (the screen shows
  `Do you want …` above `1. Yes` and a `No…` option, strict by design) must both hold, checked again when the key is
  pressed; the digit sent is the one the screen shows, through `App::pane_key` (the pane's normal input path, which
  calls `answer_prompt`: hook records, and readings of a typed claude; a program with OSC 7501 reports for itself). Anything else is jump only. When empty and `App::unhooked_agents`
  counts open hook-capable agents with no known state (no hook record, no OSC 7501 report, no session hooks and global
  hooks off), the Inbox (and `jump_to_agent` via `ToastTarget::AgentHooks`) says so and `⏎` / click opens the hooks
  popup. While the inbox is open any PTY output redraws (`on_pty_output`) and `redraw_after` wakes once a minute for
  the waiting times.
- **Agents:** `app/agents.rs` holds the hook-record and agent-session logic (`apply_hook_records`,
  `agent_sessions_by_project`, the one-time hooks offer); `app/agent_hooks.rs` holds the per-agent install state
  and the popup toggles; the state types stay in `app/mod.rs`. A key that answers a Claude prompt in the focused pane
  (`answers_prompt`, from `term_key`) calls `App::answer_prompt`: Claude sends no event for an answer, so the pane's
  "needs you" record reads as working (`shown_state`, `agent_answered`) until a record of another prompt, or one written
  after the answer, arrives (`Answered::covers`: records are timed in whole seconds).
- **Session auto-save / termination:** `App::tick` compares the tabs with the last saved session and writes a
  change that lasted 2 s, only while it gets the session lock (`session_save_waiting`, 1 s wait); otherwise the
  save is retried and `session_saved` does not move. Shutdown and the startup restore keep the bounded
  fallback (`session_save`, `session_begin`). Saved tabs that could not start stay in the file (`App::unrestored`).
  `App::shutdown` ends the background commands before it saves; `main.rs` runs the frame loop under `catch_unwind`,
  so a main-thread panic saves (only when the session lock is had within 500 ms; otherwise the last saved file stays) and ends them as well (the panic hook uses `ai::kill_background_children_if_free`,
  which never waits for the registry lock). The panic hook appends its line to `noble.log` with
  `util::append_log_line` (nothing once the file holds `LOG_HARD_CAP`, 1 MiB); `main.rs` calls `util::rotate_log` at
  startup, which moves a `noble.log` over `LOG_ROTATE_SIZE` (256 KiB) to `noble.log.1`, replacing an older one.
  `termination.rs` turns SIGHUP/SIGTERM (Unix) and the console
  close/logoff/shutdown handler (Windows) into `AppEvent::Quit` so the normal shutdown path saves.
- **Outer notifications:** `outer.rs` forwards `notify()` to the outer terminal as exactly one of OSC 9 or OSC 777
  (`notify_form`, from `TERM_PROGRAM`, `TERM`, `KITTY_WINDOW_ID` and `KONSOLE_VERSION`: OSC 9 for iTerm2, WezTerm,
  Ghostty and kitty, OSC 777 for foot, rxvt-unicode and Konsole, OSC 9 otherwise; sanitized;
  skipped while the window is known to be focused; on Windows only when `TERM_PROGRAM` is set).
  The same terminal shows the agents waiting for you (`App::agents_waiting`, `NeedsYou`): `App::outer_sequences`
  (`app/notify.rs`) returns the OSC 9;4 pause (state 4, cleared with state 0) and the window title (`NOBLE · ◆ N`,
  OSC 0; `NOBLE dev` in the dev build) only when they changed, and the frame loop writes them after each `tick`.
  The progress report goes out on Windows only with `WT_SESSION` or `TERM_PROGRAM` (`progress_supported`). The
  title the terminal had is pushed at start (`SAVE_TITLE`, XTWINOPS 22) and `exit_sequences` clears the report and
  pops it on exit (XTWINOPS 23), from `restore_terminal` on every exit path.
- **Child processes:** GUI programs (browser, editor, file manager) start through `util::spawn_detached`
  (null stdio, reaper thread on Unix, without `NOBLE_INSTANCE` / `NOBLE_PANE`; a headless app starts none of them,
  `App::starts_programs`, so a test never opens a window on the desktop); background git goes through `projects::git_run` (no optional locks,
  no prompts, timeout via `ai::run_command`, which kills the whole tree on every exit; `App::shutdown` ends the
  commands still running with `ai::kill_background_children`, which also closes the registry so none starts after
  it). The codex RPC child (`ai::stdio_rpc`) starts the same way (`ai::spawn_tracked`: group, registry, `Tracked`
  guard). Its `-c` overrides
  (`projects::repo_program_overrides`) turn off `core.fsmonitor`, `log.showSignature` and the repository's own
  `filter.*` commands (read from its `--local`/`--worktree` config only); when that config cannot be read no status is
  shown (fail closed).
- **Untrusted paths:** text from the terminal is never looked at as a network path: `term/osc.rs`
  `is_network_path` (`\\`, `//`) drops an OSC 9;9 report and `term/link.rs` `classify` refuses such tokens before any
  file system call (on Windows that connects and sends NTLM). An OSC 7 `//server/share` (Git Bash) becomes
  `\\server\share` (`osc::windows_cwd`) and is stored, but `Pane::cwd` refuses it like a 9;9 report: the probe never
  sees it, the pane keeps its start folder and `shown_cwd` shows the share. A pane opened in a share keeps it as its
  start folder, so `classify` resolves no relative name against it and git refresh asks for none there.
  `projects::git_dir` does not follow a `.git` file, nor a `commondir` or `gitdir` file in the git directory, that
  names a network path (git itself would read it when it runs in the repository). OSC 52 writes are dropped when
  `terminal.osc52_write` is off (`app/notify.rs`).
- **Search/links:** `app/search.rs` (scrollback search bar, ctrl+click), `term/link.rs` (URL and `file:line`
  detection). Matches store absolute line numbers (0 = oldest scrollback line).
- **Terminal colors:** `theme.rs` `TermScheme`/`TermPalette`; `wt.rs` reads the PowerShell profile's scheme
  and user schemes from Windows Terminal's `settings.json` (JSONC) → `App::term_schemes`. Pane drawing
  (`ui/terminal.rs`) uses `TermPalette::resolve` every frame.
- **Agent hooks:** `hooks/` — `mod.rs` holds what the agents share (`HookRecord` with its optional `agent`, the
  records folder, `run_cli`, `read_records`, `prune`, `remove_record`, `command_base`/`quote_for_shell`, the `Agent`
  registry and `HOOK_ARGS`); one module per agent: `claude.rs` (`settings.json` under `$CLAUDE_CONFIG_DIR`, else
  `~/.claude`; also `write_session_hooks` / `with_session_hooks` for `<data>/claude-hooks.json`, passed as
  `claude --settings <file>` via `App::claude_session_command` whenever NOBLE launches Claude while global Claude hooks
  are off and not isolated — skipped for subcommands, wrappers, `--settings`/`--bare`/`--safe-mode`, WSL or unsafe
  paths, and setting `Pane::session_hooks` so `App::hooks_live` polls records for it), `codex.rs`
  (`hooks.json` under `$CODEX_HOME`), `copilot.rs` (its own `noble.json` under `$COPILOT_HOME/hooks`), `opencode.rs`
  (its own plugin file `plugins/noble.js`; a subagent's events come tagged `subagent: true` with `rootSessionID`, and
  `hook_arg` lets only their permission requests and answers through; its default export `{ id, setup, server }` loads
  in OpenCode 1.4+, which calls `server()`, and in 2.x, which calls `setup()` and fails a plugin without one; `setup`
  forwards nothing, since OpenCode 2 runs plugins in one background service shared by every terminal, without the
  pane's environment; OpenCode 1.x reports `session.error` and then an idle status for a failed turn, so `run_cli`
  keeps the failure over that idle, and an interrupt, `MessageAbortedError`, is a stop), `antigravity.rs`
  (`~/.gemini/config/hooks.json`: NOBLE's own `noble` key of
  flat handler lists under SessionStart, PreInvocation and Stop; `enabled: false` counts as not installed; no
  `PreToolUse`, whose reply would decide the tool's permission) and `cursor.rs` (`~/.cursor/hooks.json`: `version` 1
  and flat entries under sessionStart, beforeSubmitPrompt, postToolUse, afterShellExecution, afterFileEdit and stop; no
  permission hooks; `cursor::program` finds `cursor-agent` on PATH or in `%LOCALAPPDATA%\cursor-agent`; the docs' path
  is read on Windows too (a live Windows run in 1.12.3 confirmed that cursor-agent reads it there), and the prompt event
  is not verified for the CLI). Antigravity
  and Cursor have no "needs you" state: NOBLE registers no event for a permission prompt with either, so a prompt
  waiting for approval reads as working. Their commands differ from their ids: `Agent::on_path` checks `agy` and
  `cursor-agent` (not `antigravity`, and not Cursor's IDE launcher `cursor`). `hooks::hook_reply` is the stdout reply of
  `noble hook` for the agents that read one: Antigravity's Stop gets `{"decision":"allow"}`, Cursor's
  beforeSubmitPrompt gets `{"continue":true}`, every other event gets `{}`; `main.rs` prints it (through
  `hooks::hook_stdout`, which merges the note about the other agents in) before the record is written, so it is
  printed outside NOBLE too. `TOOL_USE` (`tool-use`) is what Cursor's tool events send: working. Each
  offers `EVENTS`, `settings_path` (None when `ai::isolated` or no home), `installed_state`, `install`, `uninstall`,
  `upgrade` and `record_message`; install
  keeps the user's own hooks, writes a backup once and removes only NOBLE's entries. When enabled in Settings
  (`app/agent_hooks.rs`, the "Agent status hooks" popup), an agent's hooks run `noble hook <event> [--agent <id>]`
  (no flag = Claude). `main.rs` handles this subcommand without opening the terminal; state is written to
  `data/agents/<NOBLE_INSTANCE>-<NOBLE_PANE>.json` files, which `App::tick` reads at most once a second
  (`hooks::started_in_other_terminal`: a hook that finds another terminal's `TERM_PROGRAM` or identity variable writes
  nothing, since a `code .` run in a pane leaves VS Code's terminals with the pane's ids; tmux inside a pane is not one;
  VS Code's `VSCODE_*` variables are no signal, since a pane keeps them)
  (`apply_hook_records` → `AgentState`, the record's agent names the pane; `tick` runs on every event and at least
  every `IDLE_TICK` = 2 s, and this scan only while `App::hooks_live` is true: global hooks on, active records, or a
  pane with `Pane::session_hooks`). The one-time hooks offer (`missing_hooks`, `hooks_offer_notice`) excludes Claude
  Code and triggers both on launch (`note_agent_offer`) and when another unhooked agent is recognized from hand-typed
  pane output (`note_typed_agent_offer` in `on_pty_output`).
  `session-end` deletes the record, and the prompt signal clears the pane's agent (`App::clear_agent`; older
  records are ignored) and its window title; the launcher command only names the agent until the first prompt
  (`Pane::launch_running`). Running subagents are `<instance>-<pane>.<agent_id>.sub` marker files
  (`SubagentStart`/`SubagentStop`, Claude and Codex only: Copilot's `subagentStart` has no id to pair with its
  `subagentStop`'s `agentId`, so `copilot.rs` has no subagent events and `RETIRED_EVENTS` removes an older install's);
  while any exist the session stays Working after `Stop`. Only Claude notifications
  whose `notification_type` asks the user are recorded (`NEEDS_USER`: permission prompts, elicitations, `agent_needs_input`);
  every other type, and the idle reminder's text when a payload has no type, is not (`claude::record_message` returns
  `None`). `upgrade_installed` (every agent) adds
  newly added events to an older install at startup and drops the events it no longer uses.
  `hooks::prune` runs at startup: a file named after this instance
  goes at once; a file whose `<pid>-` owner is still running is kept (`prune_with`, `owner_running`: the process must
  have started before the file was written, within `START_SLACK_SECS`,
  so a reused pid keeps nothing); any other file goes
  after `STALE_FILE_SECS` (a day). Never touch the real files in
  tests: install/uninstall/upgrade take an explicit path, and `NOBLE_HOME` does not move `~/.claude`, `~/.codex`,
  `~/.copilot`, `~/.config/opencode`, `~/.gemini` or `~/.cursor`, so e2e sets `NOBLE_NO_SYSTEM_INTEGRATIONS`
  (`ai::isolated`), which turns off every agent's settings path (`settings_path` returns None) and AI credential
  detection.
- **Agent messages:** `mail.rs` (file formats, folders, texts, the `noble panes` / `noble send` commands; `main.rs`
  runs them without the terminal, from a pane's `NOBLE_INSTANCE` and `NOBLE_PANE`) and `app/mail.rs`. `App::tick`
  (with services, at most once a second) writes `<data>/panes/<instance>.json` when the list changed (`share_peers`;
  `peer_list` uses `agent_state`; the list and each message carry `mail::window_token`, the panes' `NOBLE_WINDOW`, since
  the pid in the file names can name two windows: `send` refuses a list of another window, `take` drops its messages) and takes `<data>/mail/<instance>/*.json` (`poll_mail`, `mail::take`: deleted when
  read, older than `MAX_AGE_SECS` or over `MAX_FILE_BYTES` dropped; `send` refuses text over `MAX_TEXT`). Delivery is checked again on the live state (`undeliverable`: same tab, an
  agent in the target, `Pane::bracketed_paste`). While the target is `NeedsYou` or holds a user draft (`Pane::draft`,
  tracked in `pane_key`, `paste_now` and `introduce_agents`; cleared on plain Enter, Ctrl+C, prompt answer, or shell
  prompt; published in `Peer::draft` so `noble send` notes when a message waits), `deliver` holds the message in
  `App::mail_held` and retries on later polls up to `MAX_AGE_SECS`. Otherwise it is pasted with `Pane::paste` and
  submitted `ENTER_DELAY` later (`mail_enter`, `send_due_enters`, woken by `redraw_after`), which re-checks
  `busy_reason` before sending Enter and warns if Enter was skipped. `Action::IntroduceAgents` pastes `mail::intro_text`
  without Enter. Shutdown removes the window's list and folder (`mail::clear`), startup those of dead windows
  (`mail::prune`). `[terminal] pane_messages` turns it all off. Each `Peer` carries its `Neighbors` (`layout::neighbor`
  on the tab's tiled layout, as the focus keys move), so `send` takes a side (`left`, `right`, `up`, `down`) as well as
  a number, and `panes` and the introduction name each pane's side. Every agent with hooks learns this without the
  introduction: `noble hook` asks `hooks::context_note` (the text `mail::context_text`) and prints it in the agent's
  own form (`hooks::hook_stdout`, one JSON object): Claude and Codex `hookSpecificOutput.additionalContext` on
  `SessionStart` and `UserPromptSubmit`, Copilot `additionalContext` on `sessionStart` and `userPromptSubmitted`,
  Cursor `additional_context` on `sessionStart` and `postToolUse` (`cursor::is_post_tool_use`; `beforeSubmitPrompt`
  takes none), Antigravity `injectSteps` on `SessionStart` and `PreInvocation`, OpenCode 1.x through its plugin's
  `experimental.chat.system.transform`, which runs `noble hook context --agent opencode` (`hooks::CONTEXT`, cached a
  few seconds, records nothing; OpenCode 2's shared plugin service has no pane, so it gets no note). A session start
  always tells; later events tell only when `mail::beside_key` differs from `<data>/agents/<instance>-<pane>.told`
  (removed with the pane's record: session end, agent exit, `forget_agent` on close), and say once that the others
  are gone (`mail::alone_text`) or that the pane list was removed (`mail::off_text`). Nothing outside a pane, before
  the list names the pane, in a duel tab (`Peer::duel`, `App::duel_of_tab`) or with no other agent in the tab.
- **Agent duel:** `duel.rs` holds everything that is not UI: ids, branch names (`noble/duel-<id>-a|b`) and folders
  (`<data>/duels/<project>-<id>/a|b`, never inside the repository), `prompt_form` (the agents with a verified way to
  start with a first prompt: claude and codex positional, copilot `-i`, opencode `--prompt`; an agent is added only
  when its form is known, never guessed), `launch_line` (the task as one word quoted by `ShellSpec::command_with_arg`,
  so cmd.exe refuses `"`, `%`, `!` and line breaks and the form says so), and the blocking git work (`create`,
  `compare`, `dirty_counts`, `end`). That work runs through `projects::git_checked` (the `git_run` rules, plus the exit
  status and git's error line, `ai::run_command_checked`) on one background thread per request, and the answer comes
  back as `AppEvent::Duel(DuelEvent)`. `create` never reuses or deletes a branch that exists. Records live in
  `UiStateData::duels` (`store::DuelRecord`, `extra` kept) until End succeeds; `app/duel.rs` holds the form, compare
  and end states (`Overlay::Duel(DuelView)`, `Hit::Duel(DuelHit)`), `ui/duel.rs` draws them. A duel tab is found
  from its panes' folders (`duel_of_tab`), so it works after a session restore; its panes keep the plain launcher, so a
  restore starts the agent again without the task. End asks git for uncommitted changes first, closes the duel's panes
  only when nothing is lost or the user pressed `f`, then removes the worktrees (Windows retries a closed pane's
  folder for a few seconds); branches are deleted only when the user picked them.
- **cmd.exe commands:** the command is passed through the `NOBLE_LAUNCH` environment variable, not as an
  argument (`cmd /K %NOBLE_LAUNCH%`); the vendored pty's (`src/pty/cmdbuilder.rs`) `\"` escaping breaks quoted
  paths in cmd.
- **Private files:** on Unix NOBLE's folders are 0700 and new files 0600 (`util::create_private_dir`,
  `util::private_file_options`, `store::write_text`); existing files keep their mode. Windows: the profile's ACL applies.
  `Paths::resolve` returns `None` without a home folder (never a relative `.noble`); `main` reports it.
- **Persistence:** `config.rs` live-reloaded `config.toml` (`App::tick` polls its mtime every 2 s; error =
  toast, never a crash); `config::unknown_keys` (serde_ignored, the lines found in the text) lists the keys and sections
  the structs do not read, `RETIRED` (`island`) is dropped silently, and `config::unknown_keys_warning` gives one Warn
  toast with `ToastTarget::Config { line }` at startup (`app/mod.rs`) and on reload (`app/reload.rs`); `store.rs` stores
  recent dirs, the session, workspaces, AI usage history and UI state
  (`state.json`: welcome seen, pinned, hidden and manually added projects — the scan thread gets the last two as
  `projects::Manual`) with atomic writes (`store::write_bytes`: temp file, `sync_all`, rename, folder fsync on Unix;
  `store::write_json` for JSON, also used for `ai-cache.json`; Windows retries a rename over an open file
  briefly, `store::replace_file`). Unknown top-level fields of `state.json`/`session.json` and workspace entries
  are kept (`extra`). The session file is shared by every window of a build: each window
  (`store::instance_id`) merges only its own tabs in (`session_save`, under a `.lock` file that is removed only
  by its owner), and `session_begin` takes over any saved tabs whose window is no longer running (closed or dead,
  liveness via pid + process start time) while leaving live windows' tabs alone. Settings rewrites of `config.toml` are refused while it does not parse (`config::read_for_settings`).
- **Project live data:** `ports.rs` lists the TCP ports of processes whose current folder is inside a project
  (Linux reads `/proc`; macOS filters with sysinfo and runs `lsof` only for those pids; Windows reads
  `GetExtendedTcpTable` and takes the folders from sysinfo). `pr.rs` runs `gh pr view --json` through
  `ai::run_command` (10 s) and turns every failure (no `gh`, no PR, not signed in, `ai::isolated`) into a silent
  `None`. `app/live.rs` schedules the requests (`request_home_live_data`) and handles `AppEvent::Ports` and
  `AppEvent::Pr`. Tests never run `gh`: `ai::isolated` turns it off in e2e, and headless apps have no `services`,
  so they send no request.
- **Quota pace:** `pace.rs` is pure (history, window and `now` are arguments; the time zone is a parameter, tests use a
  fixed offset). `rule(label)` maps a window label to its `Rule` (look-back, minimum span, length): `5H` looks back 2 h
  (15 min of samples), `WEEK` and `OPUS` (every provider's 7-day window, as `ai::json::normalize_label` produces them)
  24 h (3 h); other labels have no forecast. `forecasts` feeds Home's lines (`pace::line`, one row at any width, so
  `ui/bridge.rs` `ai_height` counts them) and `App::warn_pace` (`app/quota.rs`, called from `on_fresh_usage` only when
  quota data arrives; off with `warn_at = 0`). `quota_paced` keeps the reset time each warning was raised for;
  `pace::warn_due` treats a reset time within `SAME_WINDOW_SLACK` as the same window. The gate is not persisted: a
  restart inside the same window warns once more.
- **Background Claude sessions:** `bg.rs` runs `claude agents --json --all` through `ai::run_command` (10 s) on a
  background thread (`AppEvent::BgSessions`) and keeps the `background` entries. `app/live.rs` asks for them only while
  Home is open, at most once a minute (every 3 minutes on battery), and only with a `claude` launcher. Any failure gives
  an empty list, and `ai::isolated` turns the program off. Home lists them in the AI panel (`ui/bridge.rs`,
  `Hit::BgSession`); a click runs `attach_bg_session` (`app/ops.rs`: `claude attach <id>` in a new tab).
- **Updates:** `update.rs` — `App` asks GitHub's latest release once a day in the background
  (`AppEvent::Update`, result cached in `state.json`; not for `noble-dev`, not when `NOBLE_NO_UPDATE_CHECK`
  is set, as in e2e). A newer version shows a notice at the bottom right (`Hit::Update` opens a tab running
  `noble update`). `noble update` downloads the `release.yml` archive for the platform and its `.sha256`,
  verifies the SHA-256 (a missing checksum file or a mismatch aborts before anything is unpacked, so releases
  without checksums are refused). Only https addresses on GitHub hosts are fetched (`is_release_url`): ureq's own
  redirects are off, `get_following` requests each `Location` itself and checks it, sizes are capped
  (`copy_capped`), and `check_listing` refuses an archive with absolute names, `..` parts or links (`tar -tf`/`-tvf`)
  before `tar` unpacks it. `tar` is run by its full path (`tar_program`: System32 on Windows, else `util::which`). It then swaps the binary: on Linux/macOS one rename over the running binary (no old
  copy is kept); on Windows the running one is renamed to `*.old`, falling back to `.old2` … `.old9` when one
  cannot be deleted, and `update::cleanup_old` removes it on the next launch.

## Extension points
- New action: add it to `Action` in `src/keys.rs` (+ `ALL`, a fixed-size array whose length must be bumped,
  `id`, `title`, `group`), handle it in `App::run` (`src/app/ops.rs`), optionally bind a default key. An action
  that only makes sense inside a pane also goes into the `in_term` list in `palette_items`
  (`src/app/palette.rs`), otherwise it shows up in the palette on every screen.
- New theme: append to `THEMES` in `src/theme.rs` (a fixed-size `[Theme; N]` array: bump `N`) — it appears in
  Settings automatically. The WCAG contrast test in `theme.rs` (`theme_contrast_meets_wcag`) must pass, and the
  theme count ("22 themes") in `config.rs` `DEFAULT_CONFIG` and the README must be updated.
- New AI provider: `detect`/`fetch` + `ProviderDef` in `src/ai/providers.rs`, plus a payload test; also the
  allow-list in `config::parse`, `AiCfg::default`, `DEFAULT_CONFIG` and `app::PROVIDER_KEYS` (the render test
  `every_provider_is_configurable` checks the Settings rows). Tokens only go to their own provider; they are
  never displayed, logged or refreshed.
