# Changelog

All notable changes to NOBLE are documented here. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added
- Claude Code no longer needs hooks in `~/.claude/settings.json`. A Claude started by NOBLE gets them for that session
  only, with everything they give: its state, resuming the conversation and the note about the other agents. The state
  of a `claude` typed by hand shows as well. Hooks you already installed stay and keep working; the global ones remain
  a choice in Settings.
- Programs can report their state to NOBLE with the Program Status Protocol (OSC 7501): what they wait for shows in
  the Agent Inbox and in notifications.
- A new terminal tab and a split ask which project to open. The first row is the folder they used before, so `⏎`
  alone does what it did; below it are the projects, recent folders and home, filtered as you type (a full folder
  path works too). Nothing is started until you choose, and `esc` or a click outside cancels. A split asks where the
  new pane will appear. `terminal.project_picker = false` (Settings → Project picker) turns it off.
- `last_tab` action (prefix `l`, palette: Last Tab): returns to the last terminal tab from another screen and toggles
  between the two most recently visited tabs. `esc` on System returns to where it was opened from, and `esc` on Home
  without a filter returns to the last terminal tab.
- Tab bar: the first nine tabs show their number (`1`–`9`) before the title when all tabs fit, and always while the
  prefix is armed.
- Home: "Continue claude" is now also in a project's `⋯` menu and in the command palette.

### Changed
- The empty Agent Inbox and prefix `a` now say when open agents run without status hooks (and have no known state)
  and let `⏎` open the hooks popup. The one-time hooks offer no longer includes Claude Code and also appears when
  another agent without hooks is typed by hand in a shell.
- Panes have one minimum size, 24×6 cells with the frame. Splits, dividers, the resize keys, equalize and moving
  panes stop there, also for panes nested inside a split; a refused split says what it needs. A window made smaller
  can still shrink panes: their shares are kept, and a divider can always be moved to make them larger.
- Home project search (`/`): `tab` (or `→`) ends typing while keeping the filter and selection so launcher letters,
  `o`, `T` and `→` act on the found project; `esc` clears the filter while keeping that project selected in the full
  list. While typing, letter buttons hide their keys and the status bar hints `tab actions`.
- Alerts for long commands, bells and agents now fire whenever the pane is not seen: when the NOBLE window lost focus
  (ringing the bell, sending the desktop notification and recording it in the list, without piling toasts on the
  visible tab; existing command time thresholds stay) and when another pane in the same tab is zoomed.
- Quick-launch agent tabs save their launcher and conversation resume id only while the launcher still runs or its
  agent is still detected; an agent you already quit restores as a plain shell.
- Closing one window while another runs lets the next window opened take over that closed window's saved tabs while
  leaving running windows' tabs untouched.
- Home: a long project list scrolls and shows how many projects sit above or below while keeping the selected
  project's card on screen; on a very small window the list still gets the space.
- Home: the AI usage panel shrinks to one row per provider before hiding any, always keeps the fullest provider on
  screen, and ends with a `+N more · highest M%` count; the narrow quota strip does the same.
- Home: the quick-launch bar fills in order and ends with a clickable `+N ›` button that opens the Start agent menu
  when not all launchers fit.
- Tab bar: Home, System and Settings collapse to their glyphs whenever user tabs do not all fit beside them (not
  only below 80 columns), and the right overflow chip reads `N›` to mirror `‹N`.
- Home: the project card draws its uncommitted change count in the text color and `M` in the second accent color
  instead of the warning color, and background Claude sessions use the same state words as the agent list above them
  (`working`, `needs you`, `done`, `failed`).
- Dim text on selected and raised rows (Settings descriptions and `Off` values, status bar hints, active tab badges,
  popups) lifts to at least 3:1 contrast in every theme while unselected dim text stays unchanged, and warnings on
  Home and in the Agent Inbox color only the glyph instead of the words.
- The keyboard reference (`?`) wraps long descriptions and sizes each section's key column to its keys, so
  explanations are no longer cut at any window size.

### Fixed
- `CLAUDE_CONFIG_DIR` is honored: the hooks and the last conversation of a project are looked for in that folder.
- Agent-to-agent messages (`noble send`) wait and retry while the target agent is waiting for the user or holds an
  unsent draft, and re-check just before Enter; if the state changed after pasting, Enter is skipped and a warning
  toast tells you. `noble send` notes when a queued message is waiting.
- A shell that exits right after starting (or with an error before its first prompt) without having been used keeps
  its pane and error output on screen with `⏎ restart` and `x close`, and preserves the saved session; a shell ended
  with `exit` or `ctrl+d` closes as before.
- Picking a non-switch, non-popup setting (such as `Setting: Prefix key`, `Pass keys to the app`, `Refresh every`,
  `Warn when usage reaches` or `Shell`) in the command palette opens Settings on that row instead of changing it
  silently.
- `ctrl+c` in the scrollback search bar closes the search instead of reaching the running program.
- Double-clicking a row in a scrolled list (Home projects, Key bindings, System processes, Palette, Project picker
  and other popups) now acts on the row that was clicked: every list keeps its own scroll offset and only scrolls
  when the selection leaves the visible window.
- The hidden-tabs chip and the focus-mode chip keep a waiting or failed agent's marker (`◆` / `✗`) even after
  visiting that tab cleared its one-time alert.
- Solarized Light and Paper now have a distinct selection highlight in the palette, menus, process list and other
  popups, also on 256-color terminals.

### Fixed
- Claude Code's settings file and project activity (`Continue claude`) now honor `CLAUDE_CONFIG_DIR`, matching
  Codex's `CODEX_HOME` and AI usage detection.

## [1.16.3] - 2026-12-22

### Added
- Home: beside the large clock, rows to start a terminal, open the Agent Inbox or the keyboard reference, with their
  keys. The status bar leaves those keys out while the rows are shown.
- Settings: click a section to jump to its first row, in the description panel on a wide page and on the page's first
  row on a narrower one.
- A split tab shows each pane's number at the start of its title (`#3`), the number `noble panes` lists and
  `noble send` takes.
- System: the CPU graph shows the average and peak of its samples; a single-column System screen shows memory use and
  transfer rates under the graph.
- The palette finds Keyboard Reference, Quit NOBLE and Search Scrollback by `help`, `shortcuts`, `exit` and `find`.
- The keyboard reference lists Show Notifications, the keyboard way to read and clear an error that stays on screen.

### Changed
- The project list sizes its name column to the names, so branch names and the long git status (`✓ clean`,
  `● 3 changed`) are no longer cut while the name column has room to spare. The process list keeps CPU next to the
  process names, and its bar takes the rest of the row.
- Warning colors mean something again: loads, disks and quotas turn to the warning color from 75% (was 60%) and the
  critical one from 90% (was 85%), and uncommitted changes in a project are shown in the text color instead of the
  warning color.
- The System screen's network graphs stay in their rate's color (download and upload), only darker toward the bottom;
  low rates no longer fade into gray dots.
- A provider whose quota numbers are cached says why and how old they are on its name row (`Codex · offline · 1h
  ago`); the error no longer reads as a row of its own.
- The battery is one line like the memory and disk gauges (`BAT ━━━━━╸── 76%  3h 12m left`) instead of a three-row
  icon, on Home and System. A charging battery no longer redraws the screen twice a second.
- The status bar stops pointing out the keyboard reference once it has been opened.
- The Settings page is at most 80 columns wide below 140, so labels and values stay close.
- Page transitions take 180 ms instead of 240 ms; pane titles, buttons and bars use the second accent color and a
  lighter track.
- Home marks agent states with the same glyphs as tabs and pane titles.
- Long notifications wrap to up to three rows, and the notification list shows the selected one in full.
- A switch flipped from the palette shows its new value, AI usage rows read `AI usage · …`, and the notification,
  task and tab lists have their own titles.
- The quit dialog names what is still running and says that tabs reopen next time.
- Settings descriptions are shorter, and the Settings filter also matches section names and descriptions.
- The Agent Inbox names a split pane by its `#` number.
- The agent status hooks popup and offer say that they change the agents' settings files.
- Prefix hints show `ctrl+a space` for the palette instead of `ctrl+a :`, and the welcome card says its keys work on
  Home.
- Several messages and hints are reworded, and an unknown word on the command line points to `--help`.

### Fixed
- Typing `claude`, `settings` or `system` in the palette puts the command first instead of a setting switch, which
  Enter then flipped, or a loose letter match.
- A palette row opens the tab, launcher or workspace it names, even if the list changed while the palette was open.
- A shell in a folder named like an agent (`claude-app`, `codex-fork`) is no longer taken for that agent, so agent
  messages are not typed into it.
- A finished agent in a background tab is marked ✓ (✗ after an error), no longer ◆ "needs you", and a bell in one
  pane no longer marks every agent in the split as needing you.
- Claude's next question after an answered one is announced, also when it arrives within the same second.
- A failed OpenCode turn stays an error instead of reading as finished, and interrupting a turn with Esc is no
  longer an error.
- Programs that draw with the DEC line drawing set (ncurses programs) show box lines instead of letters on Linux and
  macOS. Panes there also handle autowrap off, insert mode, back tab, `CSI s` / `CSI u` and `ESC D` / `ESC E`, so
  text no longer lands in the wrong place.
- A program that redraws without a pause using synchronized output no longer freezes its pane.
- A mouse selection stays on its text while output arrives or the view scrolls.
- Window titles that contain `;` are no longer ignored.
- Alt shortcuts are no longer typed into the palette, key reference, prompts, filters or scrollback search, and
  `alt+p` closes the palette.
- Home no longer runs `gh pr view` over and over when the pull request's branch has another name than the local one,
  and it shows that pull request.
- The git status on Home no longer stays stale after two commands in quick succession.
- Changing a launcher in Settings keeps the comments and unknown keys around the launcher blocks.
- Changing the Shell setting no longer loses a shell set by hand, and clearing `operator` in the config takes effect
  without a restart.
- Settings and the welcome card offer Git Bash from per-user and other installations, as `noble doctor` does.
- macOS: Open in VS Code finds an installation that has no `code` command on PATH.
- Agent Duel: the compare commands commit uncommitted work before the merge, the start form says how many
  uncommitted changes are left out, and ending a duel on a large worktree no longer stops halfway.
- A menu taller than the window scrolls with its selection.
- Branch names on Home and the `⏎ choose` hint in Settings are easier to read.
- Command block actions on Home and System say to open a terminal tab instead of doing nothing.
- The shortcut shown for an action with two equally short keys no longer changes between starts.
- Linux and macOS: closing a tab whose shells ignore the hangup signal no longer freezes the screen for a moment.

### Tests
- Render tests no longer open the file manager, browser or editor: a headless app starts no program outside NOBLE
  (clicking the demo project's "Folder" button opened Explorer's Documents for its made-up folder).

## [1.16.2] - 2026-12-12

### Fixed
- The Settings row for focus mode shows the running mode, as prefix f leaves it: after prefix f it used to show the
  config value (Off while focus mode was on), and ← could not turn it off. Changing it there sets the mode and writes
  the value.
- A pre-release build (`1.2.0-rc.1`) is told about its release (`1.2.0`) and about a later pre-release; the update
  check and `noble update` used to ignore the pre-release part and call it up to date.
- A quota window whose reset time the provider rounds differently from one fetch to the next (a second or a minute)
  no longer shows a false "quota reset" notice and a second "usage at N%" warning; a later window still does.
- A mouse click, drag or wheel turn past column or row 223 is no longer reported at a wrong position to a program
  that uses the legacy (X10) mouse encoding; like xterm, NOBLE sends no event there (SGR and UTF-8 reports are
  unchanged).
- Backspace and ctrl+u in the command palette select the best match again, as typing does; Enter used to run
  whatever command had moved to the old selected row.
- Alt+Shift+Tab (and Alt with the back tab) reaches a program as ESC ESC [ Z, like xterm; the Alt used to be lost and
  the program saw a plain Shift+Tab. Kitty and Windows console modes are unchanged.
- A folder opened for the first time is no longer missing from the recent list when that list is full of often used
  folders: trimming the list kept the higher scoring old entries and dropped the new one.
- Only the second quick click on a spot is a double click: a third or fourth click in a row no longer renames the
  tab, opens the project or starts the key capture again (the fourth click used to count as a double click after the
  streak had started over).
- A notification that arrives while four error notifications are on screen now shows, and the oldest error
  makes room for it; it used to be dropped before it was seen (its outer terminal notification still went out).
- A background tab's notification no longer rings the outer terminal's bell while the NOBLE window is in front; the
  desktop notification was already skipped then, the bell (a taskbar flash, a tab mark) was not.
- The quota history behind Home's graph and pace forecast keeps recording after the system clock stepped back (a time
  sync, a resumed virtual machine); it used to stop until the clock passed the newest sample again.
- Settings no longer refuses to save, or writes a key in the wrong place, when `config.toml` has a multi-line array
  whose continuation line starts with `[` (for example `x = [` then `[1],`): such a line was read as a table
  header.
- Turning on agent status hooks works for a settings file with comments or trailing commas (a hand-edited
  `~/.claude/settings.json`, `~/.cursor/hooks.json`, Codex, Copilot or Antigravity hooks); it used to fail with
  "cannot parse". The file is written back as plain JSON, so its comments are not kept; the backup
  (`*.noble-bak`) holds the original text with them.
- A paste into the command palette selects the best match again, as typing does; Enter used to run whatever item
  was selected before the paste.
- Agent status hooks whose command runs a `noble.cmd`, `noble.bat` or `noble.ps1` wrapper are recognised as NOBLE's, so
  uninstall and upgrade take them away instead of leaving them next to a new entry; a command that only runs another
  program with a path ending in `noble` (`python /opt/noble hook stop`) is no longer taken for NOBLE's.
- A notification under the pointer counts down again when the window loses focus; it used to stay on screen
  until the pointer came back and moved.
- A quota reset time sent as a date and time without an offset (or with a zone annotation such as
  `[Europe/Paris]`) is no longer read as midnight of that day, which showed the quota as resetting too early.
- A duel task or a launcher argument with a `'` in it now reaches the program intact when the shell is nushell: it is quoted with double quotes, since nushell's single quotes cannot hold one.
- A quota reset time that a provider sends as `"0"`, a negative number, `"NaN"` or `"inf"` in a string is ignored like
  the same value sent as a number, instead of showing the quota as resetting now (or never).
- Restoring a saved split whose focused pane could not start no longer moves the focus to an unrelated pane: the
  saved pane keeps it, and the nearest pane that did start takes it when the focused one failed.
- A key binding written `shift+<letter>` (`shift+t`) now fires on Shift and that letter (the key that types `T`);
  it used to fire on the plain letter instead.
- A session that could not be written (disk full, no permission) is no longer counted as saved: NOBLE tries again
  every few seconds instead of waiting for the next tab change, and reports the failure again when it fails anew
  after a successful save, not only once per run.
- A terminal color scheme whose name holds a `"` or a `\` (from Windows Terminal's settings) is saved when picked in
  Settings, the scheme picker or the welcome card; it used to be refused as invalid TOML and last only that session.
- Dragging a pane title over a tab that closed since the last frame (its shell ended) no longer crashes.
- Agent duel compare no longer fails with a git error (exit status 141 on Linux and macOS) when `git status` prints
  more than 1 MiB, as with a large untracked folder in a worktree: the list is cut at 1 MiB instead.
- An AI provider that does not answer within 30 s shows its cached numbers as stale (`~`) instead of loading until the
  next refresh; while it loaded, Home kept redrawing its spinner.
- Ctrl+click on a link written in Markdown emphasis (`**https://x.dev/a**`, `~~url~~`, `*url*`) opens the address
  without the trailing `*` or `~`, and a path written `.//a.rs` opens `a.rs` in the pane's folder instead of failing
  as the root folder's `/a.rs`.
- An agent message file with an impossible send time (the lowest number) is dropped as too old instead of
  overflowing the age check (a crash in debug builds, a message of any age delivered in release builds).
- zsh with `GLOB_SUBST` set (in `.zshenv` or `/etc/zshenv`) loads the user's own startup files and keeps the history
  in the user's folder also when a folder name holds `[`, `*` or `?`: NOBLE's zsh hooks quote those paths now.
- Turning off the Claude Code or Codex status hooks no longer rewrites (reformats, and backs up) their settings file
  when it holds none of NOBLE's hooks; the other agents already left such a file alone.
- Agent duel compare shows files with non-ASCII names (`café.txt`) by their name: `git status` is now asked for them
  unescaped like the diff already was, and an escaped name is decoded instead of turning into digits. Such a file is no
  longer missing its line count or its uncommitted mark.
- Windows: a window that waited more than two seconds for another window's session lock no longer goes on without
  the lock when the released lock file lingers for a moment; it retries for two seconds from that refusal.
- Home shows changed files whose names git quotes (accented or other non-ASCII letters, quotes, backslashes, tabs)
  with their real names, and a rename with a quoted name on either side shows the new name, instead of raw escapes
  such as `caf\303\251.txt`.
- Sizes and rates just under a unit (System and Home screens) read `1.0M` and `1.0G` instead of `1024K` and `1024M`, and
  one that rounds up to 100 reads `100K` instead of `100.0K`.
- Claude Code hooks installed from a path with an apostrophe (`/home/o'brien`) keep working when an upgrade adds
  newly added events: the added hooks named a wrong path, as the quoted path was quoted a second time.
- An OSC 52 clipboard write whose base64 text is cut short by one character (a length of 4n + 1) is ignored instead of
  putting an invented byte (such as a NUL) on the clipboard.
- Home no longer drops a repository when another one next to it has the same name in a different case (`App` and `app`)
  on Linux, where they are two folders; Windows and macOS still treat them as one.
- A justfile's quiet recipe (`@name:`) is listed among the project's tasks, and a recipe marked `[private]` (alone or in
  a list such as `[group('x'), private]`, also with other attributes above it) is no longer listed, as just itself
  hides it.
- `noble send` and `noble panes` can no longer reach a pane of another NOBLE window that has the same process id (a
  reused id, or another system sharing the home folder, such as a container): pane numbers start at 1 in every window,
  so such a message could land in the wrong pane. Each window now has a random token (`NOBLE_WINDOW` in its panes)
  that is written into its pane list and into every message; a pane whose token does not match gets a clear error and
  nothing is sent, and the window drops a message that carries another window's token.
- `noble send` refuses a message longer than 4000 characters (or standard input over 64 KiB) with an error instead of
  silently cutting it, and the window deletes a message file over 64 KiB unread instead of reading it whole.
- A `config.toml` saved with a UTF-8 byte order mark (Notepad's "UTF-8 with BOM" on Windows) no longer makes
  Settings add a second `[general]` section and then refuse to save, and the unknown-key warning now opens at the
  right line; the mark is kept in the file.

### Tests
- The welcome card's narrowest-cut test no longer depends on the machine's shell: with zsh, `auto (zsh)` fit and the
  test failed locally.
- Regression tests for the two agent message fixes of 1.16.0: standard input that is not UTF-8 is delivered (invalid
  bytes as U+FFFD) instead of as an empty message, and the queued Enter is not sent to the shell when the agent exited
  right after the paste (checked with every installed shell).
- Unit tests for the focus-mode alert chip placement (`ui::alert_slot`) and Home's port list (`ports_shown`,
  `ports_text`).
- A render test whose shell cannot start reports the reason instead of failing on an `unwrap`.
- The fuzz tests also cover the listening-port tables (`/proc/net/tcp`, `lsof`), git's `--numstat` and `--porcelain`
  output with quoted names, `gh pr view` and `claude agents` replies, and the agents' resume session ids.
- The render test for a queued Enter after the agent exited repeats the Enter that ends its fake agent, as the other
  agent tests do: one sent before cmd.exe's `pause` reads input could be lost on Windows CI.
- The agent tests that start a fake agent with a typed line send Enter again when pwsh lost it: a line typed before
  PSReadLine is ready was echoed but never ran on macOS CI.

### Documentation
- The README screenshots show the current version (they still read v1.15.0).
- The README's command list names `noble panes` and `noble send`, and `noble --help` says what `update --check` does.
- CONTRIBUTING's source tree lists every module, the agent, duel, update and terminal ones included.

## [1.16.1] - 2026-12-11

### Added
- Agents know about the other agents of their tab without being introduced: with the agent status hooks on, their
  hook hands them a short note (their pane number, the other agents, on which side each sits, and `noble panes` /
  `noble send`). Claude Code, Codex, GitHub Copilot and Antigravity get it when a session starts and again whenever
  the other agents change, and hear once when they are alone again or messages are turned off; Cursor gets it at the
  start of a session and after a tool call, OpenCode 1.x with every request. Outside NOBLE, alone in a tab, or in an
  agent duel, nothing is added.

### Changed
- NOBLE's own SHA-256 (the `noble update` checksum) uses aws-lc-rs, which rustls already brings in; `ring` is no
  longer a dependency.

## [1.16.0] - 2026-12-11

### Added
- `noble send left "<message>"`: an agent can address the pane next to it by side (`left`, `right`, `up`, `down`, as
  the focus keys move) as well as by number, so "message the agent on your left" works. `noble panes` and the
  introduction say on which side of the agent each other pane sits.
- **Settings → Terminal → Agents can message each other** turns agent-to-agent messages on and off (`pane_messages`).
- Agents in the panes of one tab can message each other: `noble panes` lists the panes of the tab and their agents,
  `noble send <pane> "<message>"` hands a message to the agent in another pane, where NOBLE pastes it as a new prompt
  and submits it. **Introduce Agents to Each Other** (palette) tells every agent of the tab about the others and the
  two commands. Only agents of the same tab that take pasted input can be reached; `[terminal] pane_messages = false`
  turns it off.

### Changed
- The crate's description, keywords and homepage now present NOBLE as a workspace for AI coding agents and point at
  https://noble.mertsoylu.dev.

### Fixed
- `noble send <pane> -` (the message from standard input) no longer sends an empty message when the input is not UTF-8
  (a Windows pipe in another code page) or the 64 KiB limit cuts a character in half; such bytes are replaced.
- The Enter that submits a delivered agent message is not sent when the agent exited in the moment after the paste,
  so it no longer lands in the shell.
- A split or new tab opened while a command still runs in the pane (`cd app && claude` on one line), or from a shell
  that does not report its folder (cmd.exe with its own `PROMPT`, a shell without OSC 7), opens in the folder the user
  is in instead of the pane's start folder. A folder whose background check had not answered yet is checked at once.
- Settings no longer write a `config.toml` that stops parsing. A spaced header (`[ general ]`), a quoted key
  (`"theme" = …`) and a line inside a multi-line string are found and edited in place; a section written as dotted
  keys or an inline table is refused with a warning instead of getting a second copy, and a change whose result
  would not parse or not hold the new value is not saved (edit `config.toml` by hand). `[[ launchers ]]` is
  recognized when the launcher list is saved, and a CRLF file keeps its line endings.
- Confirmation dialogs show commands, process names and workspace names exactly as they are instead of
  capitalizing the first letter ("Still running: cargo watch … — close it?").
- A right or middle click no longer presses buttons: it does not close a tab, confirm a dialog, close a pane, start
  an agent or follow a notification. Only left clicks count towards a double click.
- Pasting works in the System process filter, the Settings search, the keyboard reference's filter and the key
  bindings editor's filter.
- Two agent hooks of one pane that ran at the same time could lose the pane's status; each hook now writes its own
  temporary file.
- The suggested name for "Save workspace" is built from whole tab names instead of ending in "…".

### Security
- Bracketed paste drops all control characters except tab and line breaks (C0, DEL and C1): a pasted Ctrl+C no
  longer interrupts the shell and lets the rest of the clipboard run as typed commands.
- AI provider requests, which carry the providers' tokens, are only made over https.
- Release archives are published together: the release is created as a draft, every platform uploads to it, and it
  goes public only after all builds succeeded, so `noble update` is never offered an archive that is missing. The
  CI and audit workflows run with read-only token permissions.

## [1.15.0] - 2026-11-19

### Added
- Agent Inbox (prefix `I`, palette: Agent Inbox, `agent_inbox` in the key bindings): one overlay that lists every agent
  across all tabs that needs you, longest wait first, with its tab and project, what it asks and how long it has
  waited. The selected row previews the last lines of that pane's screen. `↑↓` select, `⏎` goes to the pane, `esc`
  closes; rows and Home's `◆ N need you` chips are clickable. A Claude Code permission prompt that the pane still
  shows can be answered from the inbox with `y` / `n`: NOBLE types the option number the dialog shows, only when the
  record and the screen both say permission prompt. Every other agent and question is jump only.
- Rearranging panes. Drag a pane's title: onto the middle of another pane to swap the two, onto its outer quarter to
  go next to it on that side, onto the outermost cells of the window to run along that whole edge, onto another tab of
  the strip to move the pane into it (a pane alone in its tab takes the tab along), or onto `+` for a new tab. The
  landing place is outlined while dragging, the status bar says what a release does, and `esc` cancels.
- Keys for the same: prefix `alt+arrows` swaps with the neighbour on that side, `ctrl+arrows` moves the pane along
  that edge of the tab, `{` swaps with the previous pane, `ctrl+o` / `alt+o` rotate the panes, and `F` flips the
  split around the pane (side by side ↔ stacked). On macOS, where Mission Control and some terminals take those
  arrows, the palette, the pane menu and the drag do the same, and every key can be rebound.
- The pane menu groups these under Arrange panes ›, and Move to tab › lists a new tab and every other tab.
- Agent duel: the same task for two coding agents, each in its own git worktree, side by side. **Start Agent Duel…**
  (palette, or the project menu on Home) takes two installed agents (Claude Code, Codex, GitHub Copilot, OpenCode:
  the ones with a documented way to start with a first prompt) and the task, creates the branches `noble/duel-<id>-a`
  and `-b` from the project's HEAD in worktrees under NOBLE's data folder, and opens a `⚔ duel <id>` tab with both
  agents running. **Compare Agent Duel** shows each side's files, added and removed lines, commits and uncommitted
  work next to each other, with the git commands to inspect or merge it (NOBLE never merges). **End Agent Duel…**
  closes the panes and removes the worktrees (forcing only on an explicit `f` when they hold uncommitted changes) and
  keeps the branches unless you pick one to delete. Duels are kept in `state.json`.

- Quota pace forecast on Home's AI panel for the weekly window too (every provider's 7-day window, and Claude's Opus
  allowance), shown only when it would fill before its reset. The 5-hour forecast uses the last 2 hours of use, the
  weekly one the last 24 hours (at least 3 hours of samples).
- A one-time warning when fresh quota numbers show a window filling up before its reset ("Claude Code 5h quota will run
  out ~14:20 at this pace"), once per provider and window; `warn_at = 0` turns it off.

### Changed
- The pace line says when the window fills on the clock and when it resets: `▲ 5h full ~14:20 (in 1h20m) · resets
  15:00`, shortened step by step on a narrow panel.
- chrono replaced by jiff; RUSTSEC-2026-0543 no longer ignored.

### Fixed
- OpenCode 2 showed "Plugin failed: …\noble.js" and "1 plugin failed" for NOBLE's status plugin: OpenCode 2 loads
  only a default export with an `id` and a `setup()`. The plugin now has one and still works with OpenCode 1.4 and
  newer (OpenCode 1.0 to 1.3 can no longer load it); NOBLE rewrites an installed plugin at its next start. OpenCode 2
  runs plugins in a background service that every terminal shares, so its plugin cannot tell panes apart and forwards
  nothing.
- Agent states without hooks: an agent that reports its own state with OSC 7501 (OpenCode 2, Codex) now shows it in
  the pane title, the tab strip, Home and the Agent Inbox (working and your turn; needs you and error are read too but
  not yet seen live). A hook record still comes first.
- Focus mode: the top bar no longer comes up over the top panes' titles. It appears only while the pointer rests on
  the line between a title and the buttons, and goes away when the pointer reaches a title, so the titles of the top
  panes can be clicked, double-clicked and dragged.

## [1.14.2] - 2026-11-07

### Changed
- Warning and critical colors are told apart in every theme: Amber's critical red, Solarized's and Solarized
  Light's critical (now magenta) and Everforest's warning (now yellow) changed, so a bar at 64% no longer looks like
  one at 95%. A test keeps the two at least a CIEDE2000 distance of 18 apart in every theme.
- Home: with the project card open, the row above the buttons no longer repeats the git status the list and the card
  already show; the project's folder moved into the card's title line. "↻ Continue claude" is a button like the task
  chips. Background Claude sessions are listed under a BACKGROUND header without "claude bg" on every row. The
  System panel drops the flat RAM history graph, and its CPU graph scales to 25, 50 or 100% with the scale shown.
- Home without any project shows one "a Add project" button instead of buttons that had nothing to act on, and a
  search that matches nothing shows no buttons.
- System: the panel titles are in sentence case like Home's; the process names take only the width they need and the
  CPU bars, now relative to the busiest process, get the rest; the core grid has no lone core on its last row; the
  network rates are colored like their graphs; the status bar tip says how to sort.
- Settings: "⏎ choose" shows on the selected row only, and the scroll markers say how many settings are hidden
  ("↓ 16 more").
- The tab strip shows a tab's × only on the active tab and the one under the pointer.
- The update notice and the agent status offer sit in the status bar on every screen, so they no longer cover a
  panel's border or buttons.
- Overlays: the keyboard reference and the key bindings editor no longer cover the top bar; every overlay footer has
  the command palette's look; the keyboard reference rows are all in Title Case; the welcome card's texts fit at 110
  and 120 columns.
- Right-click menus are grouped with separators and show closing or removing items in red; with more than three quick
  launchers the project menu lists them under "Start agent ›". The palette's "Add Project…" is now "Add One
  Project…", and Quit is listed under SYS.
- Confirmation dialogs name their action ("y close", "y paste", …), start with a capital letter, are one row shorter,
  and closing a pane names the command still running in it.
- The notification list shows each notice's level (INFO, OK, WARN, ERROR) in its color and folds repeated notices
  into one row with a count ("×3").

## [1.14.1] - 2026-11-06

### Removed
- Winget support is removed. `noble update` and the update notice no longer single out a copy installed by winget: it
  is replaced like any other copy, and `winget upgrade MertSoylu.Noble` is no longer named. The release workflow no
  longer submits the Windows archives to microsoft/winget-pkgs, and the README no longer describes a winget install or
  update.

### Fixed
- Windows: a multi-line paste that contains characters typed with AltGr (such as @, \ or { on Turkish Q) is one paste
  again, so the multi-line confirmation applies and an Enter inside it is not sent on its own.
- A Claude Code compaction (SessionStart with source "compact") no longer shows the pane as "your turn" while Claude is
  still working, and no longer resets its working timer.
- Claude notifications that do not ask for input (auth, quota auto-resume, elicitation results, plugin notices) no
  longer set an agent to "needs you"; only permission prompts, questions and agents waiting for input do.
- A Claude question or permission prompt answered in its pane (Enter, a digit, y or n) reads as working at once,
  so the tab dot, the outer window title and the progress pause no longer wait for the end of the turn.
- OpenCode subagents (child sessions started by the task tool) no longer show the pane as idle or finished while the
  main session still works, and never become the pane's resume id; their permission requests still need you.
- Notifications to the outer terminal are sent as one sequence (OSC 9 or OSC 777, chosen from the terminal NOBLE runs
  in), so terminals that understand both (WezTerm, Ghostty, foot) no longer show each one twice.
- The terminal emulator no longer reads the parameters of the underline color codes (SGR 58/59) as text attributes;
  `4:n` underline styles are underlined, and strikethrough (9), conceal (8) and blink (5, 6) are drawn.
- Windows: agent hooks also run when the agent uses PowerShell. When `noble` is not on PATH the hook command names the
  executable unquoted with forward slashes (the folder's 8.3 short name when needed) instead of in double quotes.
  Turn the agent hooks off and on in Settings to rewrite existing entries.
- Linux and macOS: Ctrl+Alt with a symbol (Emacs C-M-SPC, C-M-\, C-M-/) reaches the pane with its modifiers instead of
  as the bare character. Windows AltGr handling is unchanged.
- Launchers with arguments, such as `cursor-agent --model x` or a restored `agy --conversation <id>`, are recognised
  as their agent, so their quota, hooks offer and resume work.
- Panes no longer pass the outer terminal's identity variables (kitty, WezTerm, Ghostty, Konsole, Windows Terminal,
  iTerm2, VTE, tmux) to their programs. VS Code's `VSCODE_*` variables still reach them (`VSCODE_IPC_HOOK_CLI` lets
  `code file` reuse the window, `VSCODE_GIT_ASKPASS_*` is git's credential helper). An agent hook in another terminal
  that inherited a pane's ids (VS Code opened with `code .` from a pane) no longer writes state for that pane, and
  programs NOBLE opens drop `NOBLE_INSTANCE` and `NOBLE_PANE`.
- GitHub Copilot CLI: NOBLE no longer installs subagent hooks that could never be paired (a subagent start carries no
  id); the ones an older version wrote are removed at the next start.
- The welcome card cuts its hints, prefix notes and setup values at a word boundary with "…" instead of in the middle of
  a word.

## [1.14.0] - 2026-11-01

### Changed
- A copy of NOBLE installed by winget is updated by winget, and NOBLE replaces nothing there. `noble update` says the copy
  is managed by winget, names `winget upgrade MertSoylu.Noble` and exits with status 1 (`noble update --check` names the
  same command), and the update notice opens a tab that runs it. The tab's toast says to quit NOBLE and run the command
  again if winget reports the file in use. Without winget on PATH the notice shows the command in a toast and stays.
  The release archive and cargo installs update as before.
- The PTY layer is vendored (`src/pty`, portable-pty with wezterm's commit e68a8ec), which drops the nix 0.28 build
  warning and the duplicate `bitflags` and `thiserror` crates, and brings in upstream's fix for an inverted
  `TerminateProcess` check on Windows (wezterm#7709).
- Focus mode: the alert chip that shows the other tabs' markers moves from the bottom row to the top row, the pane
  title row, at the rightmost place there that covers no pane button, so the terminal keeps its last row. A pointer
  rest on the bottom row no longer reveals the bottom bar; that bar comes back only while the prefix is armed. A rest
  on the top row still reveals the top bar, and clicks on a revealed bar still work. A program's mouse clicks on the
  screen's last row reach the program.

### Fixed
- Focus mode gives the terminal the whole screen: the pane's bottom line is gone from the screen's last row, so the
  terminal reaches that row instead of stopping one row above it. The title row on top stays, since it carries the
  pane's title and buttons. A zoom in focus mode no longer draws a bottom line on the way to the full screen and pops it
  away when the pane arrives. Known limit on Windows: a pane that grows taller (focus mode on, or a larger window) keeps
  its shell prompt where it was, and the rows added below it stay blank until the shell writes there, because ConPTY
  repaints from the top and does not pull its history down (Linux and macOS pull it down, so the prompt stays on the
  last row).

### Security
- Windows: a sideloaded `conpty.dll` is loaded only from the folder of `noble.exe` or from System32, not from the current
  folder or PATH, where a planted copy would have been loaded.

### Documentation
- README: a winget install is updated with `winget upgrade MertSoylu.Noble`; the contributor guide describes the
  vendored PTY layer (`src/pty`).

## [1.13.0] - 2026-10-31

### Added
- Kitty keyboard protocol in panes: a program that pushes flags (`CSI > f u`) gets Esc, Ctrl and Shift+Enter as CSI u
  keys. NOBLE keeps the pushed flags per screen (the main one and the alternate one), up to 16 deep, and supports only
  flag 1 (disambiguate escape codes); the other flags are masked off.
- Shift+Enter fallback, on every platform: a program that asked for the protocol (`CSI ? u`) and has pushed or set no
  flags since gets Shift+Enter as `CSI 13 ; 2 u`, so a lost answer does not turn it into a plain Enter. Claude Code can
  lose the answer in its first-run folder-trust dialog (once in six such starts) and then submitted the prompt. The
  fallback ends when the program pushes or sets flags, on RIS and at the shell prompt.
- win32-input-mode for ConPTY on Windows: programs that read console input records get Esc, Shift+Enter, Ctrl+Enter,
  Ctrl+Tab and Ctrl+Backspace with their modifiers. Every other key keeps its bytes.
- Shift+Enter and Ctrl+Enter reach panes from a kitty-protocol outer terminal on Linux and macOS. NOBLE asks the outer
  terminal for the protocol at startup and, when it answers, pushes disambiguated escape codes with alternate keys
  (`CSI > 5 u`), which it pops before it leaves the alternate screen. Windows pushes nothing, since the console already
  reports Shift and Ctrl with Enter.
- Warning toast for unknown config keys: a key or section that the config does not read (a typo such as `scrolback`)
  gets one toast at startup and on each reload, naming the first keys and their lines. A click opens the file at that
  line. Sections NOBLE has removed (`[island]`) are ignored silently.
- Known limits: in a pane that asked for the kitty protocol, Alt with a shifted symbol (Alt+!) is sent with the
  symbol's own code. On Linux and macOS, Shift+Enter needs a kitty-protocol outer terminal; any other terminal gives a
  pane only a plain Enter. On Linux and macOS, a terminal that answers neither the keyboard query nor the device
  attributes query can delay startup by up to 2 s (`TERM=dumb` is not asked).

### Changed
- On NOBLE's own screens and bindings, Ctrl+i, Ctrl+m and Ctrl+[ are read as Tab, Enter and Esc, and Super, Hyper and
  Meta keys are ignored; a pane gets those three only in the kitty form its program asked for. Alt+Shift+letter reads
  as one chord whichever key form the terminal sends.

### Fixed
- The cleanup of agent status records at startup keeps the records of a NOBLE window that is still running, even when
  they are older than a day. Records of windows that are gone are still removed after a day.
- `noble.log` is rotated and capped: at startup a log larger than 256 KiB moves to `noble.log.1`, replacing an older
  one, and the panic hook stops appending at 1 MiB.
- On Windows, Esc, Shift+Enter, Ctrl+Enter, Ctrl+Tab and Ctrl+Backspace reach console programs such as PSReadLine and
  Codex with their modifiers (see win32-input-mode above).

### Documentation
- README: the AI agents section says where Shift+Enter starts a new line in Claude Code and Codex; the
  terminal queries list names the kitty keyboard protocol and win32-input-mode; the configuration section describes the
  unknown-key warning. The AI quota card says every agent with status hooks reports its state, not only Claude
  sessions, and the Cursor CLI settings file no longer says its Windows path is unconfirmed (a live run on Windows
  confirmed that cursor-agent reads it).
- The bug report template asks for `noble.log.1` as well, when it is present.

## [1.12.3] - 2026-10-31

### Added
- Agent status hooks for Antigravity CLI (`agy`), next to Claude Code, Codex, GitHub Copilot and OpenCode. NOBLE keeps
  its entry in `~/.gemini/config/hooks.json` (under the `noble` key) and shows the pane as working while a model call
  runs, idle when the turn stops and an error when it stopped with one. Turning the hooks off removes only that entry,
  and an entry turned off in agy's `/hooks` stays off across starts. agy has no permission, notification, subagent or
  session-end event, so NOBLE shows none of those for it. A restored pane running `agy` resumes its conversation
  (`agy --conversation <id>`). The states were confirmed in a live run on Windows; the resume id follows agy's hook
  documentation and its binary.
- Agent status hooks for Cursor CLI (`cursor-agent`), a partial integration: NOBLE keeps its entries in
  `~/.cursor/hooks.json` (the `hooks` lists, with `"version": 1`) and shows the pane as working from each tool call (and
  from a prompt, where the CLI sends that event), idle when the turn stops and an error when the stop reports one. The
  CLI runs only some of Cursor's hook events and none of them reports a question, so there is no "needs you" for it.
  Turning the hooks off removes only NOBLE's entries. A live run on Windows confirmed that cursor-agent reads that file
  there; whether it sends the prompt event is not confirmed. A restored Cursor pane starts a new chat, since NOBLE keeps no id that
  `cursor-agent --resume` is confirmed to take.
- `noble hook` answers Cursor with a JSON object on stdout (`{"continue":true}` to a prompt, `{}` otherwise).
- `noble hook` answers agy with a JSON object on stdout (`{"decision":"allow"}` for a Stop, `{}` otherwise), which agy
  reads back.

### Documentation
- README and the AI agents docs cover the Antigravity CLI and Cursor CLI hooks (settings files and states). README
  also says that `winget install MertSoylu.Noble` is not available yet, and its install section keeps the other install
  methods.

## [1.12.2] - 2026-10-30

### Documentation
- README: a new "AI agents" section covers the agent status hooks of Claude Code, Codex, GitHub Copilot and OpenCode,
  conversation resume, command blocks, sending the last output to an agent, progress reports, background Claude
  sessions and what NOBLE shows outside its window. It links to the AI agents docs page; the AI quota section follows it.
- README: the command line lists `update`, `doctor`, `<dir>` and `-h`; prefix `a` also reaches an agent whose turn
  failed; the hooks section says which events each agent reports; the macOS ctrl+click note drops a setting that
  NOBLE does not have.
- The Copilot resume command in the 1.12.0 entry is `copilot --resume=<id>`, the form NOBLE runs.
- Screenshots regenerated: agent states, background Claude sessions, a progress report and a project's tasks.

## [1.12.1] - 2026-10-29

### Added
- Smarter quota warnings, from the cached numbers (no new request). A window that passed `warn_at` announces its
  reset ("Claude Code 5h quota reset") at its reset time, also while you work in a terminal. A full quota (100%)
  marks the agent's launcher on Home with `⚠`, and launching it says when the quota resets ("resets in 1h12m"). An
  agent pane's title shows the fullest window past `warn_at` ("⚠ 5h 92%"). The launcher and pane parts apply to the
  Claude Code, Codex, Antigravity, Kilo Code and Command Code agents; the reset notice applies to every provider.
- Awareness while NOBLE is in the background: while an agent waits for you, the terminal NOBLE runs in shows a paused
  progress report (OSC 9;4; Windows Terminal on the tab and the taskbar icon, Ghostty as a progress bar) and the window
  title reads `NOBLE · ◆ 1` with the number of agents waiting (`NOBLE dev` in the dev build). Both are cleared or
  set back when nothing waits, and the title the terminal had before NOBLE is restored on exit. On Windows the progress
  report is sent only to Windows Terminal or a terminal that sets `TERM_PROGRAM`; the title goes everywhere.
- Progress reports from the programs in a pane (OSC 9;4, as Claude Code sends them): the pane title shows the
  percentage (`42%`), a spinner while busy work has no percentage, `✗` on an error and `‖` while paused, and the tab
  shows a busy marker. An agent without hooks reads as working while its report is busy. The report ends with state 0
  or with the shell's next prompt.
- Pane operations: Equalize Splits (prefix `=`; a run of splits in one direction shares the space evenly), Swap With
  Next Pane (prefix `}`; the focus moves with the pane) and Move Pane to New Tab (prefix `!`; the shell keeps running in
  a tab opened right after). They are in the palette and, once a tab has two panes, in the pane menu. A notification
  from a moved pane still leads to it.
- Claude Code background sessions (`claude --bg`) are listed on Home in the AI usage panel, under the agent sessions:
  running and waiting ones, and finished ones for a day. A click attaches to one in a new tab (`claude attach <id>`).
- `cargo binstall noble` downloads the prebuilt release archive for the platform instead of compiling (the
  `[package.metadata.binstall]` section maps each target to its archive, as `release.yml` names them).

### Changed
- The pane menu lists the quick launchers under one "Launch in split ›" row (it opens the list at the same place) instead
  of a row per installed launcher.
- A tall project card on Home shows more recent commits (up to 30): the first 8 come first as before, more only fill
  the rows the changed files leave free.

### Fixed
- A resize while a program's synchronized output block is open (Claude Code's fullscreen view, for one) no longer draws
  the half of the new frame that has arrived. The pane shows the last complete frame, cut or padded to the new size,
  until the block ends or runs past the 150 ms sync timeout (then the live screen is drawn, as before). A resize that
  rewraps the lines of the main screen still draws the live screen for one frame when the last complete frame was
  drawn from the main screen; the alternate screen is not affected.
- A right or middle button press, drag and release in a pane whose program reports the mouse (Claude Code's fullscreen
  view, for one) reach the program in full: the drag and the release were dropped before.

## [1.12.0] - 2026-10-26

### Added
- Command blocks: the shell's command marks (OSC 133, from NOBLE's PowerShell, bash, zsh and fish hooks) give each pane
  the output range of its last 200 commands. New actions: Jump to Previous / Next Command, Copy Last Output, and Send
  Last Output to Agent (prefix `y`), which pastes the output with its context line (`~/app $ cargo test → exit 101`) into
  the agent pane of the same tab, never running it. A click on a failed command's ✗ badge scrolls to its output.
- Agent conversations come back: a restored pane running Claude Code, Codex, Copilot CLI or OpenCode resumes its last
  conversation (`claude --resume <id>`, `codex resume <id>`, `copilot --resume=<id>`, `opencode --session <id>`), with
  the launcher's own command. Session restore, saved workspaces and reopened tabs (prefix `T`) do the same. The session
  id comes from the agent's hook payload and is kept only when it is a plain id (letters, digits, `-` and `_`).
- Setting "Resume agent conversations" (`[terminal] resume_agents`, on by default): off starts agents fresh, as before.
- Home: a `↻ claude · 2h ago` line on the selected project's card when Claude Code has a conversation there (the time
  is the modification time of the project's folder under `~/.claude/projects/`, never a transcript). Clicking it opens
  a tab that runs `claude --continue` in the project.

## [1.11.0] - 2026-10-25

### Added
- Agent status hooks for Codex, Copilot CLI and OpenCode, next to Claude Code. Each agent's tab dot, pane title,
  "needs you" (prefix `a`), notifications and the Home session list show its real state. Codex, Copilot CLI and
  OpenCode are configured in their own files (`~/.codex/hooks.json`, `~/.copilot/hooks/noble.json`,
  `~/.config/opencode/plugins/noble.js`; `CODEX_HOME`, `COPILOT_HOME` and `XDG_CONFIG_HOME` are honored).
- Codex: after its hooks are installed NOBLE says once that they must be trusted in Codex's `/hooks` view.
- `noble hook <event> --agent <id>` records the state of any agent. Without `--agent` it is Claude Code, as before.
- Claude Code: a failed turn (`StopFailure`: an API error, a rate limit) shows as `✗ claude · error` in the pane title
  and the tab dot, with a notification, instead of staying "working" until the next prompt.
- Claude Code: a permission request (`PermissionRequest`) shows "needs you" at once.
- Notification texts name what the agent wants: "Claude asks to run Bash", "Claude asks a question", "Claude stopped
  with an error: …".
- `noble doctor` lists the agent hooks of each agent: installed, not installed or not found (never a secret).

### Changed
- Settings: the "Claude Code status hooks" row is now "Agent status hooks". It opens a popup with one row per agent
  found on this machine (on, off or not found); a click, ⏎ or space toggles an agent. Its value reads "N of M on".
- The one-time offer covers every agent found on this machine ("Show agent status in NOBLE?") and turns on the hooks
  of all of them when accepted.
- Hooks set by an older NOBLE are upgraded for every agent at startup, not only for Claude Code.
- A settings backup for a file that did not exist before is empty, so a later install no longer copies NOBLE's own
  entries into it.

### Fixed
- A failed Claude Code turn no longer stays "working" until the next prompt (see `StopFailure` above).
- A permission request and the notification for the same prompt raise one notice, not two.

## [1.10.2] - 2026-10-25

### Fixed
- Resizing or zooming a pane no longer cuts lines for good. The terminal now reflows the lines that were wrapped
  by the screen width: shrinking a pane and restoring it (zoom in, zoom out; focus mode; dragging a window edge)
  gives the original text back, wide characters stay together at the new edge and a line that ended with a hard
  newline is never joined to the next. This covers the scrollback, the cursor and the saved cursor. When the pane
  gets fewer rows, the lines that no longer fit move into the scrollback instead of being dropped.
- Search matches, the selected match, ctrl+click links (OSC 8) and the scrollback bar stay on the right text while
  output scrolls, a full scrollback included, and after a reflow (matches are searched again, links of the old
  wrapping are dropped).

- Windows: resizing a pane that shows several lines (rows and columns at once, for example zoom or a window
  edge drag) no longer loses or doubles lines. The emulator is resized before the pseudoconsole, so conhost's
  repaint of its viewport cannot land on rows that are reflowed a moment later, and a wider screen keeps its first
  row apart from the history above it, as conhost does.

### Changed
- The `vt100` terminal emulator is now part of the crate (`src/vt100`, based on vt100 0.18.1 by Jesse Luehrs,
  MIT licence kept in `src/vt100/LICENSE-MIT`), because upstream has no reflow. It adds reflow, a count of lines
  that scrolled out (`history_dropped`) and a reflow epoch. The `vt100` dependency is gone; `vte` and `itoa` are
  new direct dependencies. On Windows the history is not pulled down when a pane gets taller, because ConPTY
  repaints from the top of its own viewport.

## [1.10.1] - 2026-10-25

### Added
- Synchronized output (`CSI ? 2026 h` / `l`): a program that draws a frame inside a block (Claude Code and other AI
  CLIs do) no longer shows it half-written. NOBLE holds back the redraw until the block ends, for at most 150 ms,
  and keeps showing the last complete frame meanwhile. Works on Windows, Linux and macOS.
- Color queries: panes answer OSC 10 / 11 / 12 and OSC 4 with the pane's real palette (Windows Terminal schemes
  included), so programs that pick a light or dark theme from OSC 11 (Claude Code's `auto` theme, neovim, bat,
  delta) get the right colors on Latte, Paper, Solarized Light and the other light themes. `COLORFGBG` is set in
  every pane, `CSI ? 996 n` is answered, and a program that turned on color scheme notices (mode 2031) is told when
  a theme change flips light and dark.
- Focus reports (DECSET 1004): a program that asks for them gets `CSI I` / `CSI O` when its pane or NOBLE's window
  gains or loses the focus (vim's autoread, tools that notify only while in the background).
- Identity and mode queries: XTVERSION (`CSI > q`) answers `NOBLE <version>` and DECRQM (`CSI ? Ps $ p`) reports
  the modes NOBLE knows.
- `noble doctor` prints a plain-text report for bug reports: version, OS, outer terminal and truecolor, the shells
  found and whether NOBLE's shell integration applies to them, Claude Code hooks, AI provider detection (never a
  token), the config and data paths, whether `config.toml` parses and the GitHub CLI state. It never opens the
  terminal and changes nothing; `--config <path>` checks another config file. The bug report template asks for it.

### Changed
- Clicking a pane's notification (a "Claude needs you" toast, a finished long command, the bell, an OSC 9 / 777
  notice) goes to that tab and pane. In the notification list `⏎` does the same, and `ctrl+y` copies the text
  (plain notices are still copied with `⏎`).

### Fixed
- The keyboard reference (`?`): the key column is sized from the longest key, so "double-click title" no longer
  runs into its description at wide sizes.
- The welcome card's launcher line drops whole names and shows "+N" instead of cutting a name in the middle.
- The render tests clear `target/audit` once per run, so it holds only dumps of screens that exist.

## [1.10.0] - 2026-10-25

### Added
- Settings → Key bindings (in the Keys section) edits every shortcut from the screen: a list of all actions with
  their prefix and direct keys, ↑↓ to select, `/` to filter, `⏎` to rebind the prefix key, `d` for the direct chord,
  `x` (or del) to unbind and `r` to restore the default. A key another action already has is asked about first
  ("ctrl+a n is Next Tab — replace? y/n"); keys NOBLE cannot bind (the prefix itself, ctrl+alt with a symbol, a direct key
  without ctrl or alt such as a letter, Enter or an arrow, except F1–F12) are refused with the reason. Each change is written to `config.toml` under its table, the
  rest of the file and its comments are kept, and the keys reload at once. Clicking a row selects it; double-clicking
  starts the rebinding. The `?` reference points to it.
- Home's project card lists the selected project's quick tasks as a TASKS row of clickable chips (`▸ npm run dev`)
  when there is room. Tasks are read from the project folder: the `package.json` scripts (run with npm, pnpm, yarn
  or bun, by the lockfile that exists), `cargo build`, `cargo test` and `cargo run` for a Cargo project, the plain
  Makefile targets and the justfile recipes (at most 12 per project). A chip runs its command in a new tab in the
  project folder, named "project · command". Home's `T` (shift+t) opens the palette with the project's tasks ("Run: npm run
  dev", group TASK), shown only when the project has tasks; the hint bar shows `T run task` then too, unless a
  launcher uses `T` (launchers are checked first and keep the key). The tasks are
  detected by the project scan, so a new script shows up on the next rescan.
- Closing a terminal tab (close tab, its last pane, middle-click or ×) can be undone: prefix `T` (Reopen Closed
  Tab, `reopen_tab`) brings back the last ten closed tabs, most recent first, with their split layout, each
  pane's directory, launcher and name, at their old index and focused. The tab-closed notice names the key; the
  palette lists the action only when there is something to reopen. The history is kept in memory, not saved,
  and a shell that exits on its own is not kept.
- Home has one add key: `a` opens the add prompt in auto mode, which decides on Enter. A git repository (or a
  folder with no repository within two levels) is added as a project ("added project X"); a folder with git
  repositories inside is scanned for them ("scanning X for projects"). `tab` cycles auto, folder to scan and one
  project. `A` still opens the prompt in project mode, and the palette's "Add Project…" still works.
- Split tabs fade the text of the panes without the focus (`terminal.dim_inactive`, Settings → Terminal → "Dim
  inactive panes", on by default): their colors are mixed 30% toward the pane background, so the focused pane
  stands out. A zoomed pane is alone and not dimmed; ANSI colors that the palette leaves to the outer terminal
  get the terminal's dim attribute instead.
- The keyboard reference (`?`) is interactive: typing filters its rows by key or description (the title shows
  `/query`; sections without a match are hidden), ↑↓ select a row and ⏎ or a click runs its action and closes
  the reference, and esc clears the filter before it closes. Wide screens lay the sections out in two columns
  (from 120 columns) or three (from 170), each section kept whole; a narrow screen keeps one scrolling column.
- The command palette shows which letters of each title the query matched, in bold accent (the title is cut
  with "…" as before).
- The palette lists the last ten commands run from it first, most recent first, when the query is empty; the
  list is kept in `state.json` (`palette_recent`).
- Every Settings row is in the command palette as `Setting: <name> (<value>)` (group SET): running it does what
  ⏎ does on that row, and a popup row (theme, terminal colors, quick launch) opens its picker.
- Settings filter: `/` on the Settings page narrows the rows by name (the query shows in the frame's title,
  `esc` clears it, and "no settings match" shows when nothing fits); the status bar lists "/ search".
- Prefix `u` (Open Link on Screen, `open_link`) lists the URLs and `file:line` links on the focused pane's
  screen, newest first, and opens the chosen one: the keyboard way to ctrl+click, which iTerm2 and Terminal.app
  on macOS keep for their own menu.
- Home's project card shows the selected project's pull request and CI state (`PR #42 open · ✓ CI 12/12`, read
  with the GitHub CLI `gh`; needs `gh` installed and `gh auth login`) and the TCP ports its running processes
  listen on (`⇄ :3000 :5173`). Click the PR to open it in the browser, a port to open http://localhost:<port>.
  Without the card (small terminals) both move to the footer line.
- The tab bar's "+N" chip opens the command palette listing only the tabs, for the tabs the bar has no room for.
- Actions `enable_hooks` and `dismiss_hooks_offer`: the one-time Claude status offer can be accepted or
  dismissed from the palette while it shows.
- Action `notifications` (Show Notifications) lists the last 50 notifications in the command palette, newest
  first, with their time; choosing one copies its full text.
- Setting `general.show_tips` (Settings → Show tips, Display) turns the status bar tips off.
- The first time a shell key (`alt+t`, `alt+p` …) goes to the shell in a terminal although NOBLE has a shortcut
  for it, the status bar says once which chord reaches that action (`alt+t went to the shell · NOBLE: ctrl+a t`;
  when the action has no prefix chord, it points at Settings → Leave shell keys to the shell).
- Focus mode (`prefix f`, action `focus_mode`, palette "Toggle Focus Mode", Settings → Terminal → Focus mode, and
  `terminal.focus_mode` in the config as the starting value): a terminal tab hides NOBLE's top and bottom bars, so its
  panes get the whole screen (two more PTY rows). The bars come back over the content, without resizing the panes,
  while the prefix is armed or the pointer rests on the top or bottom row for 0.4 s; a `◆ 2` chip on the bottom row
  shows the most urgent marker of the other tabs and a click goes to that tab. Home, System and Settings keep their
  bars. A config reload follows the file only when its `focus_mode` value changed.

### Security
- Background git (the project list and Home's status) no longer runs programs a repository's own `.git/config`
  names: a `core.fsmonitor` hook, a `filter.*` clean, smudge or process command, or `log.showSignature`'s
  `gpg.program`. Such a repository shows no git status instead of running them. Filters from your global config
  (git-lfs, for one) still apply.
- A path the terminal reports as a network path (`\\server\share`, `//server/share`) is never checked on disk: an
  OSC 9;9 report of one is ignored (the pane keeps its start folder), and a Ctrl+click on one does not open or
  check it. On Windows such a check connected to the server and sent the user's credentials.
- A pane opened in a network folder no longer resolves a relative link against that folder on the share (ctrl+hover
  and ctrl+click), and its prompts ask for no git status there. A repository whose `.git` file, `commondir` or
  `gitdir` names a network path is listed as a plain folder: nothing is read from the share.
- The link opener refuses more program types (Python scripts, `.msc`, `.jnlp`, `.scf`, `.gadget`, Windows Script
  Host and installer types, `.library-ms`, `.settingcontent-ms` and others) and copies them instead of opening them.
  Names Windows reads as a program with a trailing dot or space (`setup.exe.`) or as a stream
  (`setup.py::$DATA`) are copied too.
- `noble update` downloads only https addresses on GitHub, caps the download sizes, and refuses an archive with
  absolute names, `..` parts or links before unpacking anything. A bad checksum now reads as a corrupted or
  incomplete download. Redirects are followed by NOBLE itself, each address checked (GitHub's own download hosts
  only), not by the HTTP client. `tar` is run by its full path, never found in the working folder.
- NOBLE's data folder is created 0700 and its files 0600 on Unix (existing files keep their mode). Without a home
  folder NOBLE stops with a message and asks for `NOBLE_HOME`, instead of writing to a `.noble` folder in the working
  directory.
- The `noble hook` command in `~/.claude/settings.json` is quoted for the shell on Unix (single quotes): a `$` or a
  backtick in the install path no longer expands. An install from an older version gets the events it lacks in the
  new form (its existing entries keep theirs until the hooks are turned off and on again).
- Programs in a pane can set the clipboard with OSC 52 as before; Settings → "Clipboard from programs" (or
  `osc52_write = false` under `[terminal]`) ignores those requests.
- `rustls-webpki` 0.103.16 and `webpki-roots` 1.0.11 (RUSTSEC-2026-0381, RUSTSEC-2026-0382: distrusted emSign
  intermediates were accepted by the update check's TLS); the yanked `clipboard-win` 5.4.1 is replaced by 5.4.3.

### Changed
- The terminal emulator is `vt100` 0.18 (spec-compliant line insert/delete outside the scroll region, faster
  multi-row edits); `arboard` 3.7 and `libc` 0.2.191.
- Prefix `f` now toggles focus mode (see Added); the scrollback search keeps prefix `/` only.
- Home's "/ search" label moved from the Projects panel's bottom button row to its top border, next to the
  count ("/ search · 6"); a click still starts the filter.
- The add prompt replaces the separate `a` (folder to scan) and `A` (one project) choices: the status bar shows
  "a add", the help and the empty-state texts mention only `a`, and the palette's "Add Project…" has no key hint.
- The confirmation toasts say what was added: "added project X" or "scanning X for projects".
- Settings on a terminal 140 columns or wider: the page widens to 130 columns, the list keeps its first 80, and a
  panel on the right shows the selected setting's label in bold with its description wrapped. Narrower screens
  show the description dimmed under the selected row (it used to sit on the bottom row, far from the selection).
- In the keyboard reference `j`, `k`, space and `q` type into the filter: ↑↓ and PgUp/PgDn move the selection
  (the list follows it), the wheel scrolls, and `?` (with no filter typed) or esc closes it.
- The startup animation plays on the first launch and on the first launch after an update, not on every launch.
  `general.boot_animation = true` keeps that behavior, `false` turns it off for good; `--no-boot` still skips it.
- The status bar tips fit the screen: terminal tips in a terminal, Home's on Home, process list tips on System, none
  on Settings. A tip changes when the screen changes instead of every 20 seconds.
- The terminal hint "drag border resize" appears only on a tab with more than one pane, and "right-click paste"
  is no longer a status bar hint (the pane menu and the `?` reference still name it).
- Error notifications stay until they are clicked away; the others leave after 3 s (4 s for warnings). The pointer
  on a notification pauses its countdown, and a click dismisses it.
- A config error gives its line and column (`config line 5, column 11: …`), and clicking that notification opens
  the config file at the line.
- Closing a tab with several panes asks first, even when they are idle.
- The amber theme's `warn` color is a red-orange instead of a second orange, so git's "changed" state stands out
  from the accent. Everforest's `warn` moved from yellow to its orange for the same reason.
- Removing a project from the list asks first (`A` on Home adds it back).
- Saving a workspace under a name that is already taken asks before replacing it; a blank name keeps the prompt
  open with an error.
- System's Processes panel has "/ Filter" and "K Terminate" buttons; its status bar shows only the keys the
  panel does not show.
- Home's "/ search" label starts the project filter when clicked.
- One name per feature: "Pass Keys to the App" in the palette and "? keys" in the hints.
- Search Scrollback and Pass Keys to the App are listed in the palette only in a terminal, where they apply.
- The top bar's tab strip slides to keep the active terminal tab visible: tabs hidden before it are summarized
  as a "‹N" chip (carrying the most urgent marker, like "+N"). Home drops the small clock (the big one is
  there), and under 80 columns Home and System are single glyphs (⌂ and ▤) to make room for tabs.

### Fixed
- Focus mode: resting the pointer on a pane's split, zoom or close button no longer reveals the top bar over it, so
  the buttons stay clickable.
- Windows: a letter the keyboard layout types with AltGr is text, not a Ctrl+Alt shortcut. On Turkish Q, text that
  reaches NOBLE through ConPTY (SSH, NOBLE inside NOBLE) carries "i" as AltGr+I, and it was dropped from the
  Settings and key bindings filters and sent to a pane as Ctrl+Alt+I. Symbols typed with AltGr (`@`, `{`, `\` …)
  now go into those two filters as well.
- A paste is no longer dropped in silence when it is bigger than the input a program has not read yet (8 MiB): the
  part that fits is queued, bracketed paste still ends, and a toast says that the rest was not sent. Keys refused
  the same way (the program is not reading its input) get a toast too, once while it shows.
- The periodic session save no longer stalls the screen while another window holds the session lock: it tries once
  (10 ms) and retries at the next check, instead of waiting up to a second on the UI thread each time. A panic on the
  main thread waits at most half a second for that lock; when it is still held, the session is not saved then and the
  file keeps the tabs saved last, so the exit is not held up and another window's tabs are not overwritten.
- A verbatim local Windows path (`\\?\C:\...`, what `canonicalize` returns) is a local folder: it was taken for
  a network share, so relative links and git status in such a folder were refused. `\\?\UNC\` paths stay network paths.
- The ctrl+hover link highlight is drawn again at once when a layout change moves the link under the pointer, instead
  of at the next event or idle tick (up to 2 s later).
- A recent or saved directory on a slow network share or a spun-down disk is no longer skipped for the whole run: the
  startup check of the recent list (0.5 s) only marks a directory that does not answer as slow, and the session and
  workspace restore (2 s) still asks it, so its tabs open in that folder. A directory that is gone, or that gave no
  answer within the restore's 2 s, is still not asked again in the run.
- Scrollback search keeps up with streaming output without slowing it: while the search bar is open the matches are
  recomputed at most every 100 ms (the output that arrives in between is counted when the interval has passed), and
  a pane resize recomputes them through the same limit, after the frame is drawn. The matches are capped at the
  newest 10,000, shown as "10000+" in the bar, so a common letter over a long scrollback no longer builds a huge
  list. When the selected match falls out of that window, the selection stays on its line: the bar shows
  "?/10000+" and the next step goes to the oldest kept match, instead of jumping to the newest one.
- The ctrl+hover highlight of a link no longer sticks: it ends with the next key or mouse event that does not hold
  ctrl (or a released ctrl, where the terminal reports it), and output that moves the link moves the highlight with
  it. A ctrl+click opens the link that is highlighted.
- Files NOBLE writes survive a power loss: the new content is flushed to disk before it replaces the old file
  (and the folder is flushed on Linux and macOS), so a crash leaves the old or the new file, never a truncated one.
  Write errors are no longer ignored before the rename. A symlinked file is still written through the link, and a dangling
  link is reported instead of being replaced by a regular file. On Windows a save retries briefly when another
  program has the file open.
- A Settings change (theme, launcher, scheme, prefix key, roots) is refused while `config.toml` does not parse, with
  a toast that opens the broken line; it used to rebuild the file from the defaults and wipe the `[[launchers]]`
  blocks. A config file that is a link to a missing file is reported at startup.
- Saved tabs that could not start at all (no pane could be spawned) are kept in the session file for the next start
  instead of being replaced by the tabs that did open.
- A periodic session save that cannot get the session lock (another window holds it) is retried later, instead of
  writing without the lock and possibly losing another window's tabs. A stale lock is taken over safely, and a
  window only removes its own lock.
- Damaged-file copies rotate: past five copies the oldest is dropped, so a file that keeps coming back no longer
  stops NOBLE from saving it.
- `state.json`, `session.json` and workspace entries keep the fields a newer build wrote when an older build saves
  them again.
- Claude hooks: uninstall removes only NOBLE's hooks, and keeps the user's own hooks in a matcher group that also
  holds one of NOBLE's. A backup cut short by an interrupted copy is taken again, and the backup is written in one
  step.
- Updating NOBLE on Linux and macOS replaces the binary in one step (no moved-aside copy that a kill could leave
  without a `noble`).
- Scrollback search no longer copies the whole scrollback on every keystroke, and only copies it again (holding the
  terminal's lock) when the pane has new output or was resized.
- A damaged `state.json`, `workspaces.json`, `session.json`, `recent.json` or `ai-history.json` no longer loses its data on the
  next save: its bytes are kept in `<name>.corrupt` (then `.corrupt.2` … up to five copies; identical bytes are kept once)
  before the write, and a toast names the copy. A file that cannot be read, or whose copy cannot be made, is left alone and
  the change is not saved; an empty file is an empty state. A failed save is reported once per run.
- A config error toast goes away when the file loads again, and opening the notification list clears the toasts on screen.
- The key editor refuses direct ctrl+letter shortcuts (ctrl+c, ctrl+d, ctrl+r … belong to the shell), keeps CRLF line endings
  in `config.toml`, and adds a key before a comment that titles the next table. Reopening a tab says its launch commands run again.
- Adding a folder on Home checks the folder on a helper thread, and project files read for quick tasks are capped at 256 KiB.
- Resetting a shortcut (`r`) keeps a key that another action has taken since, and says so ("ctrl+a t stays on
  Zoom"). Clicking a notification dismisses that notification even when another one left the screen first.
- The key editor refuses to write while `config.toml` does not parse (the error names the line), and refuses a
  bindings table written inline or as dotted keys rather than adding a second one. Spaces inside table headers are
  accepted.
- The startup animation plays once for `noble` and once for `noble-dev`: alternating between them no longer replays it.
- Adding a folder in auto mode no longer freezes the screen while its subfolders are checked: a folder that does
  not answer within two seconds is added as a project.
- The README terminal screenshot shows the full pane path (`D:\dev\noble`); the screenshot generator wrote only as
  many characters as the text it replaced, which cut the path short.
- The active terminal tab no longer hides inside the "+N" chip when there are more tabs than fit in the top bar.
- Key hints follow the keymap: the help's tab rows, the welcome screen's palette key, the terminal status bar's
  home key and the status-bar tips show rebound keys and leave out unbound ones instead of the defaults.
- Platform text: the terminal scheme preview shows a Unix prompt on Linux/macOS instead of `PS C:\>`, and the
  color-scheme tip mentions Windows Terminal only on Windows.
- Palette hints match the view: in a terminal they show the keys that reach NOBLE there (none while the pane's
  keys are locked); on Home they show the single keys Home handles itself (`r`, `R`, `a`, `A`).
- Home keeps the "esc clear" hint while a kept filter is non-empty, even when it matches nothing.
- Below 50 columns the status bar still shows the palette key as a chip.
- Home's `o` (and the Folder button) with no project selected says "select a project first" instead of doing
  nothing.
- Help says "enlarge window" when the terminal is too small to show it.
- Confirmation dialogs wrap long text instead of cutting it off.
- Dialogs next to a panel frame no longer show doubled corners at small sizes.
- A pane opened while another pane or window was writing NOBLE's shell scripts (the first start, or the
  first start after an update) could start without the shell integration: no directory tracking, no exit
  codes. The scripts are now replaced atomically.
- Terminating a process (System's K or its dialog) checks that it is still the process that was listed (its start
  time): when its pid has been reused by another process, nothing is terminated and a notice says so.
- The codex usage check ends its whole process tree when it times out or fails (on Windows the npm `codex.cmd` shim
  used to leave the CLI running), and it is ended on shutdown like the other background commands.
- Quitting ends the background commands before it saves the session, and a crash on the main thread still saves the
  session and ends them.
- A dead folder in the recent list is checked once per run: each new tab no longer stalls up to half a second on it.
- A git refresh that was requested while a project rescan was queued is no longer lost.
- On Windows one slow background command kill no longer holds up every other background command.

## [1.9.0] - 2026-10-06

### Added
- Windows ARM64 release archive (`noble-windows-aarch64.zip`); `noble update` picks it up.
- Terminal.app before macOS 26 (no truecolor) gets the nearest 256-palette colors instead of garbled ones.
- `~/Developer` and the localized XDG desktop/documents folders are default project roots.
- A warning when the system `zshenv` sets `ZDOTDIR` and so keeps NOBLE's zsh integration from loading.
- More animations: overlay backdrops fade in and list selections glide; notifications slide in and out
  with a countdown line; tabs grow open and close up, a background tab flashes when it gets a marker;
  a new split unfolds and the focused pane's frame lights up; Home fades in row by row, its bars and
  percentages slide to new values, an agent that changes state lights up its row and hover highlights
  fade in. On laptops, "Animations on battery" in Settings (`animations_on_battery`) turns them off on
  battery.

### Changed
- On battery the cursor of the command palette and prompts stays lit instead of blinking, so an open
  palette no longer redraws the screen twice a second.
- Ctrl+click never runs a program: a link to an executable, script, app bundle or installer copies its path.
- `ctrl+alt+<non-letter>` key bindings are refused with a warning (they are AltGr on Windows) instead of
  silently binding the bare key.
- Network rates leave out loopback and virtual links (VPN tunnels, container bridges); disk rows leave out
  container, snap and simulator mounts and list a device once.
- Opening a folder, file or link over SSH no longer starts it on the remote screen on Windows and Linux;
  the clipboard falls back to OSC 52 there (a forwarded X11 display still counts as the user's).

### Fixed
- `noble update` works in a fresh private temp directory (shared `/tmp` on Linux could be abused by
  another local user).
- Windows: a multi-line paste with the terminal's shortcut (Ctrl+V) asks first and uses bracketed paste.
- Windows: the session is saved on logoff and shutdown; the release binary no longer needs the VC++ runtime.
- Windows: Git Bash directories use backslashes ("Open folder" opened Documents), network shares work in Git
  Bash and cmd.exe, and MSYS2/Cygwin zsh and fish report Windows paths.
- Windows: `bash` that is WSL's launcher is started without NOBLE's bash script (it hid `~/.bashrc`);
  PowerShell arguments with their own `-Command`/`-File` are kept; `WT_SESSION` no longer leaks into panes;
  `install.cmd` works with several noble-dev windows open.
- Linux: a battery reporting `Unknown` on AC no longer turns on battery mode; a hung network mount no longer
  freezes CPU and memory readings; programs NOBLE opens survive closing its terminal window and a failed
  `xdg-open` is reported.
- Saving `config.toml` or Claude's `settings.json` keeps a symlinked file a symlink and keeps its permissions.
- A remote shell's OSC 7 (after `ssh` from a pane) no longer changes the pane's local directory.
- macOS: background git no longer pops up the Command Line Tools installer; PowerShell starts as a login
  shell like the other shells; zsh launcher commands read `~/.zlogin`; `~/Projects` keeps its on-disk case.
- Tests and the screenshot example no longer leave a `noble-headless` folder in the temp dir.
- bash login shells read `~/.bash_logout` on exit; `install.sh`/`install.cmd` respect `CARGO_TARGET_DIR`.

## [1.8.0] - 2026-09-30

### Added
- `noble <folder>` (for example `noble .`) opens NOBLE with a shell tab in that folder.
- The session is saved a couple of seconds after tabs, splits or directories change, and also when the terminal
  window is closed, the process gets SIGHUP/SIGTERM, or Windows logs off or shuts down.
- Saved workspaces can be deleted from the command palette; saving says when it replaced a workspace or dropped
  the oldest one at the limit of 20.
- Launch an AI agent in a split next to the focused pane (pane menu and palette).
- Background notifications (agent needs you, done, long command finished) are also forwarded to the outer
  terminal as OSC 9 / OSC 777 desktop notifications when NOBLE is not in front.
- One-time offer to enable Claude status hooks after the first Claude launch.
- Double-click selects a word, triple-click a line, and the pane menu has Copy for the current selection.
- Narrow Home (under 92 columns) shows a one-line AI quota strip and the number of agents that need you.
- Home keeps a provider whose AI login expired, showing its cached usage dimmed with a "run <cli> to refresh" hint.
- Settings: a short description of the selected setting; click the left half of a value or right-click to step back.
- Single-line prompts get cursor editing (arrows, home/end, delete, ctrl+a/e/u) and placeholders.
- Commands with nothing to act on now say why in a toast.

### Changed
- Shift+Enter sends ESC CR so AI CLIs insert a newline (needs an outer terminal that reports Shift).
- Confirmation dialogs no longer accept Enter; press y to confirm, n or esc to cancel.
- The add-project prompt validates on Enter and keeps your text when the path is wrong.
- On Home the status bar keeps "? help" longest, and its "commands" chip opens the palette when clicked.
- Palette launchers in a terminal use the focused pane's directory.
- The welcome card lists launcher keys only for installed CLIs, and System calls the kill key "terminate".
- Home computes agent sessions once per frame instead of once per project row.
- Claude hooks setup keeps the first backup of `settings.json` and only recognises NOBLE's own hook commands.
- Background git status no longer takes the index lock, never prompts for credentials, and is killed if it hangs.
- A dead network share can no longer freeze the UI: working directories and recent folders are checked once
  with a time limit instead of on every frame or new tab.

### Fixed
- Saving a setting no longer turns a multi-line array such as `roots = [...]` in `config.toml` into a broken
  file, and config saves are atomic.
- ctrl+click no longer opens links with unknown schemes from terminal output; the address is copied instead.
- Linux battery readout ignores wireless mice and other device batteries.
- Programs NOBLE launches (browser, editor, file manager) no longer linger as zombie processes on Linux and macOS.
- Saved workspaces and recent folders from several open windows no longer overwrite each other.

## [1.7.0] - 2026-09-30

### Added
- Pane titles show how the last command ended: `✓ 2.4s`, or `✗ 1 · 12s` with the exit code when it failed
  (cmd.exe cannot report a code, so only the time shows there). A command running longer than 2 s shows a
  live timer instead (`◷ 0:07`, updated every second in its first minute and once a minute after that or on
  battery). NOBLE's PowerShell, bash, zsh and fish hooks now report the exit code with OSC 133;D on every
  prompt, and mark a typed command's start with OSC 133;C (bash 4.4+ `PS0`, zsh `preexec`, fish
  `fish_preexec`, PowerShell through PSReadLine). Only that mark starts the clock and counts a command, so an
  Enter on an empty, cleared or continuation line, the shell's first prompt and an Enter typed into a running
  command do not count, and a multi-line command is timed from when it runs. cmd.exe and bash 3.2 have no such
  mark: there the last Enter starts the clock. When a prompt reports two codes, the first (NOBLE's) wins.
- Agent state in the terminal: a pane running an AI agent leads its title with its state (`⠋ claude · working
  2m +2` with the running subagents, `◆ codex · needs you`, `● claude · your turn`, `○ claude` when unknown),
  shortened on narrow panes, where the folder goes first. Each tab starts with a dot for the
  most urgent state among its panes. The spinner only redraws (every 130 ms) while a working agent is in a
  visible pane that printed something in the last 3 s and the laptop is plugged in; otherwise (on battery, or
  a session left "working" by an interrupt) it is a still `…`. A changed Claude hook state now
  redraws the terminal and the tab strip, not only Home.
- New action `jump_to_agent` (Jump to Waiting Agent, prefix `a`): goes to the next pane across all tabs whose
  agent needs you, else to the next one whose agent finished its answer, restoring a zoomed tab that shows
  another pane; says "no agent is waiting" otherwise.

- Typed tab markers in the top bar: `◆` notification, bell or agent needs you, `✗` a background command that
  failed (non-zero exit code; the toast names the code when the command ran long), `✓` a long command that
  finished, `•` output. The marker has its own cell after the title instead of overwriting its last letter, the
  most urgent kind wins, and `+N` for tabs that do not fit keeps the most urgent hidden marker. The tab's
  agent dot no longer repeats a `◆` notice.
- A split tab shows its pane count (`⊞2`) after the title when the strip has room (only on the active tab in
  compact mode), and the active tab is framed by accent bars (`▌work ×▐`) instead of relying on color alone.
- Scrollback helpers, shown only while a pane is scrolled back: a position bar over the content's last column
  (thumb sized by the visible share, search matches marked `•`, the selected one `●`; click it to jump) and a
  `↓ live` chip at the bottom right, above the search bar, that counts the lines which arrived meanwhile
  (`↓ live · 12`) and returns to the newest output when clicked. Small panes get only the chip. The status bar
  says how to go back while the focused pane is scrolled back. The wheel keeps scrolling over the bar and the
  chip, and a right or middle click there pastes as on the content.
- Double-click a pane's title to zoom it (again to restore); middle-click a tab to close it (it asks first
  while something still runs there, like the `×`).

### Changed
- Pane title buttons: one bracketed cluster on the title line, `┤ ◫ ⊟ ⤢ ✕ ├` (split right, split down, zoom or
  `◱` restore, close), shown on the focused pane and on the pane under the mouse; other panes keep a plain line
  there and have no hidden click targets. A hovered button turns into a small inverted chip (close in the error
  color), readable in every theme, and the status bar names it with its shortcut (`◫ split right · ctrl+a v`).
  On a line two panes share, only the pane whose title row it is shows its buttons. When a title is narrow it
  keeps, in this order, close, the key lock and agent glyph, the first letters of the name (`po…`), zoom and
  the splits, the rest of the name, the agent state or last command result, the `KEYS`/`↑N`/`ZOOM` tag, and
  last the folder, so even a small pane in a grid keeps its name and lock.
- The first launch welcome card is now a short setup: pick the theme and terminal colors (the whole UI previews
  them as you cycle with ←→ or click ‹ ›), the shell when more than one is installed, and the prefix key. ⏎
  saves the choices, esc keeps the defaults and undoes the preview. On a small window the setup rows stay
  visible and the key list is dropped.

### Fixed
- PowerShell: a prompt that shows the last command's status (oh-my-posh, the Windows Terminal shell
  integration snippet) saw every command as successful inside NOBLE, because NOBLE's prompt wrapper reset `$?`.
- Claude Code status: a background tab now gets its "Claude finished" notice when the last subagent ends after
  Claude's answer (it was lost before). Hooks installed from a path that contains " hook " are upgraded correctly.
- Several NOBLE windows no longer undo each other's removed, added or pinned projects: every `state.json` write
  re-reads the file under a lock and changes only its own field.
- A project added by hand no longer vanishes when a scan that started before the add finishes.
- Tab menu, rename and close work on the right tab after the pane they were opened from closes in a split tab,
  and a launcher tab's title drops the launcher name once that pane is gone.
- Search stays fast while a command prints a lot with the search bar open, and a failed atomic write (state
  files, Claude Code's `settings.json`) no longer leaves a temporary file behind.
- The theme and terminal color selectors start over from the file when `config.toml` changes while they are
  open, so esc no longer puts the old values back.

## [1.6.0] - 2026-09-29

### Added
- Home: remove a project from the list for good with ⋯ → **Remove from list** (or "Remove Selected Project
  from List" in the command palette). It stays hidden after a rescan and a restart, is unpinned, and the folder
  itself is not touched.
- Home: `A` adds one folder as a project ("Add Project…" in the palette), even outside the scanned folders, too
  deep for the scan or without git (listed as "no git"). It stays listed after rescans and restarts, and adding
  a removed project brings it back. In the add prompt `tab` (or a click) switches between one project and a
  folder to scan (`a`). Both lists live in `state.json`; a folder that no longer exists is skipped.

### Changed
- A new, calmer boot animation (3 s): viewfinder brackets open from the centre, particles scattered over the
  screen fly into the NOBLE logo and each cell decodes through random glyphs before it locks in. At the end the
  logo dissolves and the brackets open out to the screen edges, revealing the app. Only the logo is shown: the
  tagline, checklist, progress bar and "PRESS ANY KEY" are gone. Any key or click still skips it.

### Fixed
- The AI collector no longer busy-loops while it is disabled or hidden, and `ai-cache.json` is written atomically.
- The tab menu and rename prompt track tabs by pane id, so a closed tab can no longer leave a stale index or panic;
  empty menus no longer underflow. Agent state changes redraw Home, palette tab hints follow key rebinds and
  folder names containing " · " keep their tab title.
- Bracketed paste strips ESC from the payload, drifted OSC 8 links no longer resolve to the wrong URL, and search
  keeps its match once the scrollback is full.
- Claude Code status hooks: a session whose subagents (background ones too) are still running stays
  **working** instead of turning into **needs you** / **your turn** when Claude's main answer ends, and no
  "Claude finished" notice fires until Claude answers again. Claude's idle reminder ("Claude is waiting for your
  input") and a background subagent finishing no longer count as needing you; permission requests still do.
  NOBLE now also listens to `SubagentStart` / `SubagentStop`; hooks set by an older NOBLE get them added on
  the next start.

## [1.5.0]

### Added
- macOS support (Apple Silicon and Intel): release binaries (`noble-macos-aarch64.tar.gz`,
  `noble-macos-x86_64.tar.gz`, with `.sha256`), `noble update`, and the full test suite in CI.
  - bash, zsh and fish start as login shells, as in Terminal.app and iTerm2, so `/etc/zprofile`, `~/.zprofile`
    (Homebrew's PATH) and `~/.bash_profile` load; your own `shell_args` replace that. zsh keeps its history in
    your own `~/.zsh_history` (macOS `/etc/zshrc` pointed it at NOBLE's folder).
  - AI usage finds Claude Code, Codex and Antigravity logins in the Keychain (macOS may ask once whether
    `security` may read Claude Code's).
  - Over SSH into a Mac copied text goes out with OSC 52 and links are copied instead of opened on the Mac's
    screen. The APFS system volumes no longer show the same disk twice, folder names match without regard to
    case, and `file:line` links find VS Code, Cursor, Windsurf or Zed inside `/Applications` without a PATH
    entry.
- Two themes: Ayu Dark and Night Owl.
- `ctrl+click` on a `file:line` path opens it at that line in Cursor, Windsurf or Zed when VS Code is not on
  the PATH (VS Code stays first; without any of them the file opens in the default app as before).
- Until the prefix key has been used once, the status bar tip says how to reach it (`press ctrl+a, then ? for
  all keys`, with your configured prefix).
- README: a short Troubleshooting section (folder tracking, AltGr, colors, clipboard over SSH).

### Changed
- AI usage on Home: cached numbers (`~`) show their age next to the provider name (`~5m`, `~2h`); the error
  line under them no longer repeats it.
- `noble update` run from the notice's tab now says to quit that NOBLE window and start `noble` again.
- bash and zsh panes keep a folder reached through a symlink under its own name (`PWD` is passed on), and the
  outer terminal's `TERMINFO` / iTerm2 variables no longer leak into panes.
- The bash prompt hook works with bash 3.2 and never leaves the shell in the C locale.
- The minimum supported Rust is now 1.95 (`rust-version`). 1.88 was no longer true: `sysinfo` 0.39 already
  needs 1.95 to build.

### Fixed
- Two windows closing at the same moment no longer lose one window's tabs from the saved session: a window
  now waits for another's session lock as long as that window is running (up to 15 s) instead of saving
  without it after 2 s, and takes over a lock left by a window that crashed right away.

### Security
- Opening a file in a terminal editor (ctrl+click on a `file:line` link without a desktop, or the config file
  with `$EDITOR` set) quotes the path for the pane's shell: a file name such as `a$(cmd).rs`, `` a`cmd`.rs ``
  or `a&cmd.rs` could run commands in PowerShell, bash, zsh, fish or cmd. Under cmd a name containing `"`,
  `%` or `!` (which cmd cannot quote safely) is refused with a message.
- On Windows, VS Code (`code.cmd`) and other `.cmd` / `.bat` tools are started so that cmd.exe escapes their
  arguments: ctrl+clicking a `file:line` link whose file name contained `&` or `|` could run commands.
- `noble update` verifies the downloaded archive against the release's SHA-256 checksum before unpacking it.
  A mismatch, or a release without a checksum file (every release up to 1.4.0), stops the update with an error
  and leaves the installed binary untouched; download such a release by hand from the releases page.
- Release archives are published with a `<archive>.sha256` file next to each one (`sha256sum` format), so a
  manual download can be checked too. Updating from 1.4.0 or older still runs the old updater, which does not
  check it; every update from 1.5.0 on is verified.

### Development
- CI checks dependencies with cargo-deny (RustSec advisories, a license allow-list in `deny.toml`, crates.io
  as the only source) on every push, and the advisory check runs weekly as well (`audit.yml`).
- CI builds with the `rust-version` toolchain on Windows and Linux, so the declared minimum stays true.

## [1.4.0]

### Changed
- Settings: sections are regrouped (Display, Terminal, Keys, AI usage, General; the Claude Code hooks moved to
  Terminal). `←` / `→` turn a switch off / on instead of flipping it, `esc` returns to the page Settings was
  opened from, and the wheel scrolls the page with "more" markers when it does not fit. Rows that only matter
  under "Show AI usage" are indented and dimmed while it is off, Quick launch shows that it opens a popup,
  and the duplicate key hint inside the page is gone.
- Settings: the theme grid is now a single Theme row. `⏎` or a click opens a theme selector where the whole
  UI previews the theme under the cursor (`esc` or a click outside reverts), `←` / `→` on the row step
  through the themes directly.
- A terminal tab is named after the folder its focused pane is in now, so a tab opened with prefix `t` (which
  starts in the current folder) gets a new name after a `cd`. Settings → Tab name follows the folder
  (`terminal.tab_follows_cwd = false`) keeps the name of the folder the tab was opened in.
- Terminal tabs have no line on the window's left and right edges: the output uses the full width, and
  lines only run between split panes. Split panes share one border line instead of drawing two side by
  side; the lines meet in `┬ ├ ┤ ┴ ┼`. The focused pane's frame keeps its color all around. A horizontal
  border runs along the lower pane's title row: drag the line to resize, the title and buttons still click.

### Fixed
- Closing the terminal color selector by clicking outside it no longer leaves the previewed scheme on the open
  terminals.
- A setting that cannot be written to `config.toml` now shows an error instead of silently lasting only
  until NOBLE closes.

## [1.3.0]

### Added
- Apps in a pane can get NOBLE's own shortcuts (`alt+m`, `alt+z` …). Prefix `i` locks the pane's keys to its
  app (🔒 KEYS on the pane, prefix `i` again to unlock; the prefix keeps working). With `keys.passthrough =
  "once"` (Settings → Pass shortcuts to apps) prefix + a shortcut sends just that key and prefix `i` the next
  key. Also in the pane menu; new bindable action `passthrough`.

### Changed
- The direct shortcuts that are shell keys (`alt+.` last argument, `alt+t` transpose words, `alt+s` / `alt+p`
  fish's sudo and pager, `alt+,`) now go to the shell in a terminal and stay NOBLE's elsewhere; use the prefix
  there (`ctrl+a :` palette, `n` / `p` tabs). `keys.shell_first = false` (Settings → Leave shell keys to the
  shell) restores the old behavior; a key bound in `direct_bindings` is always NOBLE's.
- Closing a pane or tab (✕, keys, menus) asks first while something still runs in it: a full-screen app, a
  command started at the prompt or a quick-launch command.
- A paste with a line break asks first when the app has no bracketed paste (cmd, older PowerShell), since
  every line could run as a command.
- Several NOBLE windows no longer overwrite each other's session: each window merges its own tabs into the
  session file on exit, and the next launch restores the tabs of every window. Only the first window of a run
  restores; a window opened while another one is running starts empty instead of opening the same tabs again.
- Restored quick-launch tabs (and quick-launch panes in saved workspaces) run their command again, e.g. the AI
  agent starts in its folder. Session files from older versions still load.

### Fixed
- Link detection: URLs inside `( )` or `[ ]`, markdown links `[text](url)`, URLs glued to text
  (`url=https://…`), short URLs such as `http://a` and paths with combining accents are now recognised
  correctly.
- `noble update` never leaves you without a working binary: the new binary is staged next to the old one
  and swapped with renames, an empty binary in the archive is refused, and a leftover `*.old` that cannot
  be deleted no longer blocks the update.
- Better readability: One Dark's dim text and Solarized Light's dim text and accent are slightly darker to
  reach WCAG contrast (3:1 for dim text, 4.5:1 for the accent).
- After Claude exits, its pane and tab no longer keep saying "claude": the agent indicator and labels follow
  the program running now (another agent, or none back at the shell prompt), on Windows and Linux in every
  shell. Claude's `SessionEnd` hook clears the pane's state, and a quick-launch tab is named after its project
  once the launched command has exited.
- Claude hook state left behind by a crashed NOBLE can no longer show up in a new NOBLE that got the same
  process id.
- bash, zsh and fish now percent-encode the directory they report (OSC 7), so a directory whose name ends in a
  space keeps it (spaces, `%`, `;`, `#` and non-ASCII names round-trip exactly).
- A bash started as a login shell (`-l` / `--login` in `shell_args`) lost the cwd tracking: a login shell never
  reads the rc file. NOBLE now loads the login files itself (`/etc/profile`, then `~/.bash_profile`,
  `~/.bash_login` or `~/.profile`) and keeps the tracking.
- No more crashes when selecting text after a lost mouse release during a divider drag, or when a dialog is
  drawn in a tiny window. Editing `config.toml` from Settings keeps a ` #` inside quoted values and headers
  with a trailing comment intact, and a config file that is not valid UTF-8 is reported instead of being
  silently replaced. Corrupt data files with extreme timestamps no longer panic.
- Restoring a session or workspace no longer drops a tab whose folder cannot be entered, and no longer waits
  on a network share that stopped answering (Windows and Linux): after 2 seconds the pane opens in the home
  folder. A notice names the folders that were not available (also for deleted ones).
- Home no longer redraws about 8 times a second forever when a configured AI CLI is not installed or signed
  out: the loading spinner only runs for providers shown on the quota panel (idle Home CPU about 70% lower).

## [1.2.0]

### Added
- Keyboard ways to do what needed the mouse: prefix `<` / `>` moves the current tab, prefix `.` opens the pane
  menu (copy path, open folder, VS Code …), and the command palette offers **Update NOBLE** and **Dismiss
  Update Notice** while an update is shown. New bindable actions: `move_tab_left`, `move_tab_right`,
  `pane_menu`, `update`, `dismiss_update`.

### Changed
- The pin (★) and more (⋯) buttons now also show on the selected project, not only under the mouse. Press `→`
  to reach them from the keyboard, `←`/`→` to choose and `⏎` to pin the project or open its menu.

### Fixed
- A `git status` line starting with a non-ASCII character could crash NOBLE while reading a project's changes.
- Dragging a pane divider no longer flickers or lags: the shells are resized once on release instead of at
  every mouse step.
- Dragging a tab over a tab of a different width no longer makes the two swap back and forth.

## [1.1.0]

### Added
- Full Linux support, on par with Windows. bash, zsh and fish (Git Bash on Windows too) now report their
  working directory without any setup: your own `~/.bashrc`, `.zshrc` or `config.fish` loads first, then NOBLE
  adds a small prompt hook. Splits and restored sessions open in the right folder, git status refreshes after
  each command and finished commands in background tabs are marked, as with PowerShell.
- Linux release binaries are static (they run on any distribution) and are also built for ARM64.
- Copy and paste work on Wayland; over SSH or without a system clipboard, copied text reaches your own
  clipboard through the terminal (OSC 52).
- Without a graphical session (SSH, console), links are copied instead of opened, files and the config open in
  a terminal editor, and "open folder" opens a shell tab there.
- Settings offers pwsh and nu on Linux and Git Bash on Windows as shells.
- `install.sh` installs the working tree as `noble-dev` on Linux and macOS.
- Update check: once a day NOBLE looks for a new GitHub release and shows it at the bottom right. Click
  **update** or run `noble update` to download the prebuilt binary and replace the installed one
  (`noble update --check` only reports). Can be turned off in Settings or with `check_updates = false`.

### Fixed
- On X11, copied text could disappear right away when no clipboard manager was running.
- The Antigravity session is now found on Linux (Secret Service), so its quota is shown there too.
- A shell path containing backslashes chosen in Settings is saved as valid TOML.
- Symbols typed with AltGr (`\`, `@`, `{`, `|` … on many European layouts) were dropped in the search bar,
  project and process filters, the command palette and text prompts, so a path could not be typed.
- A window title with certain Unicode letters (e.g. `İ`, the Kelvin sign) or an OSC 7 / `file://` link with a
  `%` before a non-ASCII character could crash NOBLE.
- `settings.json` files starting with a UTF-8 BOM (as written by PowerShell 5 or Notepad) are now read; the
  Claude hooks setting no longer fails on them.
- Paths next to the home folder that share its name (`C:\Users\me2`) are no longer shortened to `~`.
- Turning the Claude hooks on or off keeps the key order of `~/.claude/settings.json`.
- The Claude Code hooks setting is hidden when Claude Code is not installed (it stays visible while the
  hooks are still set, so they can be removed).

## [1.0.0]

First public release.

### Terminals
- Real shells in tabs and splits (ConPTY on Windows): zoom, drag to resize, drag tabs to reorder, rename.
- Scrollback search, `ctrl+click` on URLs, OSC 8 hyperlinks and `file:line` paths.
- Working-directory tracking through OSC 7 / OSC 9;9 for PowerShell, cmd and OSC 7 prompts.
- Background tabs are marked when a long command finishes, the bell rings or an app sends a notification.
- Session restore and named workspaces.

### Home
- Git projects with branch, changes, commits to push or pull, and a card with recent commits and changed files.
- Quick launch for 13 AI CLIs (Claude Code, Codex, OpenCode, Copilot, Antigravity, Pi, oh-my-pi, Freebuff,
  Grok Build, Cursor, Command Code, Cline, Kilo Code). Only installed ones are shown, and each can be hidden or
  rebound in Settings.
- AI quota for Claude Code, Codex, Antigravity, OpenCode Go, Kilo Code and Command Code, with a pace warning.
- Optional Claude Code hooks that show each session as working, needs you or your turn.

### System
- CPU history and per-core load, memory, network, disks, battery and a sortable process table.

### Settings
- 20 themes, terminal color schemes read from Windows Terminal, live-reloaded `config.toml`.

### Development
- `install.cmd` installs the working tree as `noble-dev`, next to a stable `noble`.
- `cargo run --example screenshots` regenerates the README images.

[Unreleased]: https://github.com/MertSoylu/noble/compare/v1.16.3...HEAD
[1.16.3]: https://github.com/MertSoylu/noble/compare/v1.16.2...v1.16.3
[1.16.2]: https://github.com/MertSoylu/noble/compare/v1.16.1...v1.16.2
[1.16.1]: https://github.com/MertSoylu/noble/compare/v1.16.0...v1.16.1
[1.16.0]: https://github.com/MertSoylu/noble/compare/v1.15.0...v1.16.0
[1.15.0]: https://github.com/MertSoylu/noble/compare/v1.14.2...v1.15.0
[1.14.2]: https://github.com/MertSoylu/noble/compare/v1.14.1...v1.14.2
[1.14.1]: https://github.com/MertSoylu/noble/compare/v1.14.0...v1.14.1
[1.14.0]: https://github.com/MertSoylu/noble/compare/v1.13.0...v1.14.0
[1.13.0]: https://github.com/MertSoylu/noble/compare/v1.12.3...v1.13.0
[1.12.3]: https://github.com/MertSoylu/noble/compare/v1.12.2...v1.12.3
[1.12.2]: https://github.com/MertSoylu/noble/compare/v1.12.1...v1.12.2
[1.12.1]: https://github.com/MertSoylu/noble/compare/v1.12.0...v1.12.1
[1.12.0]: https://github.com/MertSoylu/noble/compare/v1.11.0...v1.12.0
[1.11.0]: https://github.com/MertSoylu/noble/compare/v1.10.2...v1.11.0
[1.10.2]: https://github.com/MertSoylu/noble/compare/v1.10.1...v1.10.2
[1.10.1]: https://github.com/MertSoylu/noble/compare/v1.10.0...v1.10.1
[1.10.0]: https://github.com/MertSoylu/noble/compare/v1.9.0...v1.10.0
[1.9.0]: https://github.com/MertSoylu/noble/compare/v1.8.0...v1.9.0
[1.8.0]: https://github.com/MertSoylu/noble/compare/v1.7.0...v1.8.0
[1.7.0]: https://github.com/MertSoylu/noble/compare/v1.6.0...v1.7.0
[1.6.0]: https://github.com/MertSoylu/noble/compare/v1.5.0...v1.6.0
[1.5.0]: https://github.com/MertSoylu/noble/compare/v1.4.0...v1.5.0
[1.4.0]: https://github.com/MertSoylu/noble/compare/v1.3.0...v1.4.0
[1.3.0]: https://github.com/MertSoylu/noble/compare/v1.2.0...v1.3.0
[1.2.0]: https://github.com/MertSoylu/noble/compare/v1.1.0...v1.2.0
[1.1.0]: https://github.com/MertSoylu/noble/compare/v1.0.0...v1.1.0
[1.0.0]: https://github.com/MertSoylu/noble/releases/tag/v1.0.0
