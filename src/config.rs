//! `config.toml`: loading, defaults, path resolution and small in-place edits.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub terminal: TerminalCfg,
    pub keys: KeysCfg,
    pub projects: ProjectsCfg,
    pub ai: AiCfg,
    pub launchers: Vec<Launcher>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct General {
    pub theme: String,
    pub transparent: bool,
    /// The startup animation: on the first launch and the first launch after an update (false: never).
    pub boot_animation: bool,
    /// Page transitions, pane zoom, fades and other small animations.
    pub animations: bool,
    /// Keep the animations while running on battery (laptops).
    pub animations_on_battery: bool,
    pub clock_24h: bool,
    pub show_seconds: bool,
    /// Name in the greeting text; the user name is used when empty.
    pub operator: String,
    /// Check GitHub once a day for a new release.
    pub check_updates: bool,
    /// Hints in the status bar, about the current screen (a new one with every screen change).
    pub show_tips: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TerminalCfg {
    /// Empty = automatic: pwsh → powershell → cmd (Windows), $SHELL (Unix).
    pub shell: String,
    pub shell_args: Vec<String>,
    pub scrollback: usize,
    pub restore_session: bool,
    /// Restored agent panes pick their conversation up again (`claude --resume <id>` and the like). false: a
    /// restored agent starts fresh.
    pub resume_agents: bool,
    /// Agents in the panes of one tab can message each other (`noble panes`, `noble send`; `mail.rs`).
    pub pane_messages: bool,
    pub copy_on_select: bool,
    /// Programs in a pane may set the system clipboard with OSC 52 (false: such requests are ignored).
    pub osc52_write: bool,
    /// A tab is named after the folder its focused pane is in now (false: the folder it opened in).
    pub tab_follows_cwd: bool,
    /// Pane color scheme: "windows-terminal" (the PowerShell profile's scheme), "theme"
    /// (follow the UI theme) or a scheme name ("dark-plus", "light-gray", "wt:<name>"…).
    pub colors: String,
    /// "#rrggbb" colors overriding the scheme's background/text (empty = the scheme's own).
    pub background: String,
    pub foreground: String,
    /// Show a notification when a background tab needs attention (+ bell to the outer terminal).
    pub notify: bool,
    /// Report the end of a background command that ran at least this many seconds (0 = off).
    pub notify_after: u64,
    /// In a split tab, the unfocused panes are drawn toward their background (their text fades).
    pub dim_inactive: bool,
    /// Terminal tabs show neither the top nor the bottom bar. This is the default preference; prefix f
    /// (and the Settings row) toggles the running app's own flag, which a config reload resets only when
    /// this value changes.
    pub focus_mode: bool,
    /// A new terminal tab or split asks which folder to open (`app/picker.rs`); false: it opens in the focused
    /// pane's folder (home outside a terminal) at once.
    pub project_picker: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct KeysCfg {
    pub prefix: String,
    /// Key pressed after the prefix → action (overrides the defaults).
    pub prefix_bindings: BTreeMap<String, String>,
    /// Global shortcuts without the prefix → action.
    pub direct_bindings: BTreeMap<String, String>,
    /// How keys NOBLE uses reach the app in a pane: "lock" (prefix i toggles a per-pane lock that sends every
    /// shortcut to the app) or "once" (prefix + a shortcut sends that key to the app, prefix i the next key).
    pub passthrough: String,
    /// In a terminal pane the shell keys among the direct shortcuts (`keys::SHELL_KEYS`) go to the app.
    pub shell_first: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ProjectsCfg {
    /// Empty = common folders are scanned automatically.
    pub roots: Vec<String>,
    pub max_depth: usize,
    pub exclude: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AiCfg {
    pub enabled: bool,
    pub refresh_minutes: u64,
    pub providers: Vec<String>,
    /// Warn when a quota window reaches this percent, and when that window resets (0 = off).
    pub warn_at: u8,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Launcher {
    pub key: String,
    pub name: String,
    pub command: String,
    /// Whether it shows as a button/shortcut on Home (already hidden when not installed).
    #[serde(default = "yes")]
    pub show: bool,
}

fn yes() -> bool {
    true
}

impl Default for General {
    fn default() -> Self {
        Self {
            theme: "amber".into(),
            transparent: false,
            boot_animation: true,
            animations: true,
            animations_on_battery: true,
            clock_24h: true,
            show_seconds: true,
            operator: String::new(),
            check_updates: true,
            show_tips: true,
        }
    }
}

impl Default for TerminalCfg {
    fn default() -> Self {
        Self {
            shell: String::new(),
            shell_args: Vec::new(),
            scrollback: 5000,
            restore_session: true,
            resume_agents: true,
            pane_messages: true,
            copy_on_select: true,
            osc52_write: true,
            tab_follows_cwd: true,
            colors: "windows-terminal".into(),
            background: String::new(),
            foreground: String::new(),
            notify: true,
            notify_after: 10,
            dim_inactive: true,
            focus_mode: false,
            project_picker: true,
        }
    }
}

/// `keys.passthrough` values; the first is the default.
pub const PASSTHROUGH_MODES: [&str; 2] = ["lock", "once"];

impl Default for KeysCfg {
    fn default() -> Self {
        Self {
            prefix: "ctrl+a".into(),
            prefix_bindings: BTreeMap::new(),
            direct_bindings: BTreeMap::new(),
            passthrough: PASSTHROUGH_MODES[0].into(),
            shell_first: true,
        }
    }
}

impl Default for ProjectsCfg {
    fn default() -> Self {
        Self { roots: Vec::new(), max_depth: 4, exclude: Vec::new() }
    }
}

impl Default for AiCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            refresh_minutes: 5,
            providers: ["claude", "codex", "antigravity", "opencode-go", "kilo", "command-code"]
                .iter()
                .map(|s| s.to_string())
                .collect(),
            warn_at: 90,
        }
    }
}

/// Home keys assignable to launchers: those that do not clash with Home's own
/// shortcuts (k j t m s p q w r a o).
pub const LAUNCH_KEYS: [&str; 15] = ["c", "x", "l", "g", "d", "e", "f", "b", "n", "u", "v", "y", "z", "i", "h"];

/// Default launchers (key, name, command). Those not installed stay hidden on Home.
const DEFAULT_LAUNCHERS: [(&str, &str, &str); 13] = [
    ("c", "claude", "claude"),
    ("x", "codex", "codex"),
    ("e", "opencode", "opencode"),
    ("i", "copilot", "copilot"),
    ("g", "antigravity", "agy"),
    ("v", "pi", "pi"),
    ("b", "oh-my-pi", "omp"),
    ("f", "freebuff", "freebuff"),
    ("z", "grok build", "grok"),
    ("u", "cursor", "cursor-agent"),
    // The `cmd` alias clashes with Windows' own cmd.exe.
    ("d", "command code", "command-code"),
    ("l", "cline", "cline"),
    ("n", "kilo code", "kilo"),
];

pub fn default_launchers() -> Vec<Launcher> {
    DEFAULT_LAUNCHERS
        .iter()
        .map(|(k, n, c)| Launcher { key: k.to_string(), name: n.to_string(), command: c.to_string(), show: true })
        .collect()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            general: General::default(),
            terminal: TerminalCfg::default(),
            keys: KeysCfg::default(),
            projects: ProjectsCfg::default(),
            ai: AiCfg::default(),
            launchers: default_launchers(),
        }
    }
}

/// The commented template written on the first run.
pub const DEFAULT_CONFIG: &str = r#"# NOBLE configuration — the app reloads itself when the file is saved.

[general]
theme = "amber"          # pickable from the Settings tab (22 themes)
transparent = false      # true: the terminal's own background (transparency) shows
boot_animation = true    # first launch and first launch after an update (false: never)
animations = true        # page transitions, zoom, fades and other small animations
animations_on_battery = true  # keep them while a laptop runs on battery (false: off on battery)
clock_24h = true
show_seconds = true
operator = ""            # greeting name; empty = user name
check_updates = true     # check once a day for a new release; notice appears bottom right
show_tips = true         # status bar tips about the current screen (changes with the screen)

[terminal]
shell = ""               # empty = automatic (pwsh → powershell → cmd | $SHELL)
shell_args = []
scrollback = 5000
restore_session = true   # save tabs on exit, restore them at startup
resume_agents = true     # restored agent panes resume their conversation (claude --resume, codex resume, copilot --resume=, opencode --session, agy --conversation)
pane_messages = true     # agents in one tab can message each other: `noble panes`, `noble send <pane> "<text>"`
# Claude Code started by NOBLE gets session hooks automatically (state, resume and peer notes without touching
# ~/.claude/settings.json); hand-typed `claude` reports state via OSC 7501, so global hooks in Settings are
# optional for Claude (needed only for resume and peer notes on hand-typed sessions, and for the other agents).
copy_on_select = true    # copy mouse-selected text to the clipboard
osc52_write = true       # programs in a pane may set the clipboard (OSC 52); false ignores them
tab_follows_cwd = true   # name a tab after its current folder (false: the folder it was opened in)
colors = "windows-terminal"  # pane colors: windows-terminal (your PowerShell scheme; the theme elsewhere) | theme | dark-plus | campbell | light-gray …
background = ""          # override the scheme background, e.g. '#c8c8c8' (empty = the scheme's own)
foreground = ""          # override the scheme text color, e.g. '#2e2e2e'
notify = true            # notify when a background tab needs attention (bell, app notification)
notify_after = 10        # report the end of a background command that took at least this many seconds (0 = off)
dim_inactive = true      # in a split tab, fade the text of the panes that do not have the focus
focus_mode = false       # hide NOBLE's top and bottom bars on terminal tabs (prefix f toggles it)
project_picker = true    # a new terminal tab or split asks which project to open (false: the current folder at once)

[keys]
prefix = "ctrl+a"        # prefix key; pressed twice it is sent to the shell
# Sending NOBLE's own shortcuts (alt+p, alt+m …) to the app in a pane:
# "lock" = prefix i locks the pane, every shortcut goes to the app until prefix i again
# "once" = prefix + a shortcut (e.g. ctrl+a alt+p) sends just that key; prefix i sends the next key
passthrough = "lock"
# alt+. alt+, alt+t alt+s alt+p are shell keys (last argument, transpose, sudo …): in a terminal
# they go to the shell/app, elsewhere they stay NOBLE's. false = NOBLE takes them everywhere.
shell_first = true
# Key pressed after the prefix → action. Example:
# [keys.prefix_bindings]
# "%" = "split_right"
# Shortcuts without the prefix. Example:
# [keys.direct_bindings]
# "alt+enter" = "zoom"

[projects]
roots = []               # empty = Desktop, Documents, source/repos, projects, Developer, code, dev ...
max_depth = 4
exclude = []

[ai]
enabled = true
refresh_minutes = 5      # only while Home is open; refreshed immediately when Home opens
providers = ["claude", "codex", "antigravity", "opencode-go", "kilo", "command-code"]
warn_at = 90             # warn when a quota window reaches this percent, and when it resets (0 = off)

# One-key commands for the selected project on Home. Only those found on PATH
# are visible; `show = false` hides one (Settings → Quick launch).
[[launchers]]
key = "c"
name = "claude"
command = "claude"

[[launchers]]
key = "x"
name = "codex"
command = "codex"

[[launchers]]
key = "e"
name = "opencode"
command = "opencode"

[[launchers]]
key = "i"
name = "copilot"
command = "copilot"

[[launchers]]
key = "g"
name = "antigravity"
command = "agy"

[[launchers]]
key = "v"
name = "pi"
command = "pi"

[[launchers]]
key = "b"
name = "oh-my-pi"
command = "omp"

[[launchers]]
key = "f"
name = "freebuff"
command = "freebuff"

[[launchers]]
key = "z"
name = "grok build"
command = "grok"

[[launchers]]
key = "u"
name = "cursor"
command = "cursor-agent"

[[launchers]]
key = "d"
name = "command code"
command = "command-code"

[[launchers]]
key = "l"
name = "cline"
command = "cline"

[[launchers]]
key = "n"
name = "kilo code"
command = "kilo"
"#;

/// The app's file paths. The `NOBLE_HOME` env var puts them all in one folder.
#[derive(Clone, Debug)]
pub struct Paths {
    pub config: PathBuf,
    pub data: PathBuf,
}

impl Paths {
    /// `None` when there is no folder for the files (no home folder and no `NOBLE_HOME`): the caller reports it.
    pub fn resolve(config_override: Option<PathBuf>) -> Option<Paths> {
        let base = std::env::var_os("NOBLE_HOME").filter(|v| !v.is_empty()).map(PathBuf::from);
        let config_dir = dirs::config_dir().map(|d| d.join("noble"));
        let data_dir = dirs::data_local_dir().map(|d| d.join("noble"));
        Paths::from_dirs(base, config_dir, data_dir, config_override)
    }

    /// The paths from the folders found; `base` (`NOBLE_HOME`) takes the place of both. A missing folder is
    /// `None`, never a relative one: `.noble` would be written wherever NOBLE was started from.
    fn from_dirs(
        base: Option<PathBuf>,
        config_dir: Option<PathBuf>,
        data_dir: Option<PathBuf>,
        config_override: Option<PathBuf>,
    ) -> Option<Paths> {
        let config = match config_override {
            Some(path) => path,
            None => base.clone().or(config_dir)?.join("config.toml"),
        };
        let data = base.or(data_dir)?;
        Some(Paths { config, data })
    }

    pub fn data_file(&self, name: &str) -> PathBuf {
        self.data.join(name)
    }
}

/// Load result: the config and (optionally) an error. The error is not fatal.
pub struct Loaded {
    pub config: Config,
    pub error: Option<ConfigError>,
    pub mtime: Option<SystemTime>,
    /// Keys and sections the config does not read (`unknown_keys`); empty when the file has an error.
    pub unknown: Vec<UnknownKey>,
}

/// A config that does not load: the message (one line, shown as a toast) and the 1-based line of the
/// mistake, which lets the toast open the file there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigError {
    pub text: String,
    pub line: Option<u32>,
}

/// The error for a TOML parse failure: `config line 5, column 3: <message>` (the position is
/// computed from the byte offset of the error, so it also works for text that is not one line).
fn parse_error(text: &str, e: &toml::de::Error) -> ConfigError {
    let message = e.message().split_whitespace().collect::<Vec<_>>().join(" ");
    let Some(span) = e.span() else {
        return ConfigError { text: format!("config: {message}"), line: None };
    };
    let bytes = text.as_bytes();
    let before = &bytes[..span.start.min(bytes.len())];
    let line = before.iter().filter(|&&b| b == b'\n').count() + 1;
    let line_start = before.iter().rposition(|&b| b == b'\n').map_or(0, |p| p + 1);
    let column = String::from_utf8_lossy(&before[line_start..]).chars().count() + 1;
    ConfigError { text: format!("config line {line}, column {column}: {message}"), line: Some(line as u32) }
}

pub fn parse(text: &str) -> Result<Config, ConfigError> {
    let mut cfg: Config = toml::from_str(text).map_err(|e| parse_error(text, &e))?;
    // Removed providers are dropped silently.
    cfg.ai.providers.retain(|p| {
        matches!(
            p.to_ascii_lowercase().as_str(),
            "claude" | "codex" | "antigravity" | "opencode-go" | "kilo" | "command-code"
        )
    });
    if cfg.launchers.is_empty() && !text.contains("[[launchers]]") {
        cfg.launchers = default_launchers();
    } else {
        add_missing_launchers(&mut cfg.launchers);
    }
    Ok(cfg)
}

/// Appends the default launchers missing from older configs (those whose command
/// is not in the list). A busy key gets the first free one. To hide a launcher you
/// use `show = false` instead of deleting it, so re-adding them is harmless.
fn add_missing_launchers(list: &mut Vec<Launcher>) {
    for d in default_launchers() {
        if list.iter().any(|l| l.command.eq_ignore_ascii_case(&d.command)) {
            continue;
        }
        let taken = |k: &str| list.iter().any(|l| l.key == k);
        let key = if taken(&d.key) {
            LAUNCH_KEYS.iter().find(|k| !taken(k)).map(|k| k.to_string())
        } else {
            Some(d.key.clone())
        };
        let Some(key) = key else { continue };
        list.push(Launcher { key, ..d });
    }
}

/// A key or section the config structs do not read (`unknown_keys`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnknownKey {
    /// As written: `terminal.scrolback`, `launchers[0].comand` (array indexes count from 0) or `termnal`.
    pub path: String,
    /// 1-based line of the key, or of the header of an unknown section; `None` when the text has no such line.
    pub line: Option<u32>,
}

/// Config paths that were removed. A key or section under one of them (`island.x`) is not reported.
const RETIRED: [&str; 1] = ["island"];

/// One step of a config path: a key of a table, or an element of an array of tables.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Seg {
    Key(String),
    Index(usize),
}

/// The keys and sections of `text` that the config structs do not read (a typo such as `scrolback`), in
/// line order. Free-form maps (`keys.prefix_bindings` …) take any key, so their keys are never reported. A text
/// that does not parse gives none: `parse` reports that error alone.
///
/// The known set is whatever the structs deserialize: serde_ignored reports every field they skip, and the
/// lines are found in the text afterwards (serde does not know them).
pub fn unknown_keys(text: &str) -> Vec<UnknownKey> {
    let Ok(de) = toml::Deserializer::parse(text) else { return Vec::new() };
    let mut skipped: Vec<Vec<Seg>> = Vec::new();
    let read: Result<Config, toml::de::Error> = serde_ignored::deserialize(de, |path| {
        let mut segs = Vec::new();
        push_segments(&path, &mut segs);
        skipped.push(segs);
    });
    // A value of the wrong type stops the read part way, so the reports so far are not the whole list.
    if read.is_err() {
        return Vec::new();
    }
    let mut found: Vec<UnknownKey> = skipped
        .iter()
        .map(|segs| UnknownKey { path: render_path(segs), line: locate(text, segs) })
        .filter(|k| !is_retired(&k.path))
        .collect();
    found.sort_by_key(|k| k.line.unwrap_or(u32::MAX));
    found
}

/// The toast text for `unknown_keys` results, with the line to open (`None` when there are none): the first
/// three keys, then `…`. The line is the first key's line, so a click opens the file there.
pub fn unknown_keys_warning(keys: &[UnknownKey]) -> Option<(String, Option<u32>)> {
    if keys.is_empty() {
        return None;
    }
    let items: Vec<String> = keys
        .iter()
        .take(3)
        .map(|k| match k.line {
            Some(line) => format!("{} (line {line})", k.path),
            None => k.path.clone(),
        })
        .collect();
    let more = if keys.len() > 3 { ", …" } else { "" };
    let text = if keys.len() == 1 {
        format!("config: unknown key {}", items[0])
    } else {
        format!("config: {} unknown keys: {}{more}", keys.len(), items.join(", "))
    };
    Some((text, keys.iter().find_map(|k| k.line)))
}

fn is_retired(path: &str) -> bool {
    RETIRED.iter().any(|r| path.strip_prefix(*r).is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '['])))
}

/// The path serde_ignored reports, as segments. Options and newtypes add no step (the config has none).
fn push_segments(path: &serde_ignored::Path, out: &mut Vec<Seg>) {
    match path {
        serde_ignored::Path::Root => {}
        serde_ignored::Path::Seq { parent, index } => {
            push_segments(parent, out);
            out.push(Seg::Index(*index));
        }
        serde_ignored::Path::Map { parent, key } => {
            push_segments(parent, out);
            out.push(Seg::Key(key.clone()));
        }
        serde_ignored::Path::Some { parent }
        | serde_ignored::Path::NewtypeStruct { parent }
        | serde_ignored::Path::NewtypeVariant { parent } => push_segments(parent, out),
    }
}

/// `launchers[0].comand`, `terminal.scrolback`.
fn render_path(segs: &[Seg]) -> String {
    let mut out = String::new();
    for seg in segs {
        match seg {
            Seg::Key(key) => {
                if !out.is_empty() {
                    out.push('.');
                }
                out.push_str(key);
            }
            Seg::Index(i) => out.push_str(&format!("[{i}]")),
        }
    }
    out
}

/// The dotted name of a table from its keys, and the element index when it is an element of an array of tables
/// (a trailing index). `None` for an index anywhere else.
fn table_of(segs: &[Seg]) -> Option<(String, Option<usize>)> {
    let (element, keys) = match segs.split_last() {
        Some((Seg::Index(i), rest)) => (Some(*i), rest),
        _ => (None, segs),
    };
    let names: Option<Vec<&str>> = keys
        .iter()
        .map(|seg| match seg {
            Seg::Key(key) => Some(key.as_str()),
            Seg::Index(_) => None,
        })
        .collect();
    names.map(|names| (names.join("."), element))
}

/// The 1-based line of an unknown key: its `key = …` line in the table it sits in, or else the header of a
/// table named by the path (an unknown section). Lines are read from the text, not from serde.
fn locate(text: &str, segs: &[Seg]) -> Option<u32> {
    let text = text.strip_prefix(BOM).unwrap_or(text);
    let (last, container) = segs.split_last()?;
    let Seg::Key(key) = last else { return None };
    let (table, element) = table_of(container)?;
    let whole: Vec<&str> = segs
        .iter()
        .filter_map(|seg| match seg {
            Seg::Key(k) => Some(k.as_str()),
            Seg::Index(_) => None,
        })
        .collect();
    let whole = whole.join(".");
    // The table each line is in: its dotted name and, inside an array of tables, the element's index.
    let mut current = (String::new(), None::<usize>);
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut header = None;
    // A line whose whole dotted key is the path (`terminal.scrolback = …` at the top), and one that holds
    // it inside an inline table or array (`launchers = [{ comand = … }]`): used when the key line is not found.
    let (mut exact, mut holder) = (None, None);
    // Brackets still open from earlier lines: their lines are values, never headers or keys.
    let mut depth = 0;
    for (n, line) in text.lines().enumerate() {
        if depth == 0 && line.trim().starts_with('[') {
            let array = array_header_name(line);
            let plain = header_name(line);
            if array.as_deref() == Some(whole.as_str()) || plain.as_deref() == Some(whole.as_str()) {
                header.get_or_insert(n + 1);
            }
            current = match array {
                Some(name) => {
                    let count = counts.entry(name.clone()).or_insert(0);
                    *count += 1;
                    (name, Some(*count - 1))
                }
                None => (plain.unwrap_or_default(), None),
            };
            continue;
        }
        if depth == 0 {
            if current.0 == table && current.1 == element && line_key(line).as_deref() == Some(key.as_str()) {
                return Some((n + 1) as u32);
            }
            // A value spread over lines (`scrolback = """`, `x = [`) is not one line for `line_key`; its key
            // is still read from the line itself.
            if let Some(path) = key_path(line) {
                let mut full: Vec<&str> = current.0.split('.').filter(|p| !p.is_empty()).collect();
                full.extend(path.iter().map(String::as_str));
                let full = full.join(".");
                if full == whole {
                    exact.get_or_insert(n + 1);
                } else if whole.strip_prefix(full.as_str()).is_some_and(|rest| rest.starts_with('.')) {
                    holder.get_or_insert(n + 1);
                }
            }
        }
        depth = bracket_depth(line, depth);
    }
    header.or(exact).or(holder).map(|n| n as u32)
}

/// The dotted key of a `key = value` line as its parts (`a."b.c" = 1` gives `a` and `b.c`); `None` for
/// comments, headers, blank lines and lines without a key. Read as TOML from the key alone, so the value
/// may continue on later lines.
fn key_path(line: &str) -> Option<Vec<String>> {
    let t = line.trim();
    if t.is_empty() || t.starts_with('#') || t.starts_with('[') {
        return None;
    }
    let rest = strip_value(t);
    if rest.len() == t.len() {
        return None;
    }
    let key = &t[..t.len() - rest.len() - 1];
    let table: toml::Table = toml::from_str(&format!("{key} = 0")).ok()?;
    let mut path = Vec::new();
    let mut node = &table;
    loop {
        if node.len() != 1 {
            return None;
        }
        let (name, value) = node.iter().next()?;
        path.push(name.clone());
        match value.as_table() {
            Some(inner) => node = inner,
            None => break,
        }
    }
    Some(path)
}

/// The dotted name of an array-of-tables header (`[[launchers]]`); `None` for other lines.
fn array_header_name(line: &str) -> Option<String> {
    let inner = strip_comment(line.trim()).trim().strip_prefix("[[")?.strip_suffix("]]")?;
    header_name(&format!("[{inner}]"))
}

/// The UTF-8 byte order mark some Windows editors put at the start of a file. `toml` skips it, the line-based
/// editors look through it and keep it.
const BOM: char = '\u{feff}';

/// Reads the config; writes the commented template when the file is missing.
pub fn load(path: &Path) -> Loaded {
    if !path.exists() {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        // Atomic like every config write: a crash while the template is written leaves no truncated file.
        let _ = crate::store::write_text(path, DEFAULT_CONFIG);
    }
    let mtime = mtime_of(path);
    match std::fs::read_to_string(path) {
        Ok(text) => match parse(&text) {
            Ok(config) => Loaded { config, error: None, mtime, unknown: unknown_keys(&text) },
            Err(error) => Loaded { config: Config::default(), error: Some(error), mtime, unknown: Vec::new() },
        },
        // A dangling link (its target is missing): the link is not replaced, so it is reported, not silently defaulted.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && std::fs::symlink_metadata(path).is_ok() => {
            let error = ConfigError {
                text: format!("config: {} is a link to a missing file", crate::util::tilde(path)),
                line: None,
            };
            Loaded { config: Config::default(), error: Some(error), mtime, unknown: Vec::new() }
        }
        // No file (and none could be written, e.g. a read-only home): the defaults, silently.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Loaded { config: Config::default(), error: None, mtime, unknown: Vec::new() }
        }
        // Unreadable, or not UTF-8 (e.g. saved in a legacy code page): report it instead of hiding it.
        Err(e) => {
            let error = ConfigError { text: format!("config: {e}"), line: None };
            Loaded { config: Config::default(), error: Some(error), mtime, unknown: Vec::new() }
        }
    }
}

/// The config text to rewrite from the Settings screen: the template when the file is missing,
/// an error when it exists but cannot be read (it is then left untouched rather than replaced).
pub fn read_for_edit(path: &Path) -> Result<String, String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(DEFAULT_CONFIG.into()),
        Err(e) => Err(format!("config not saved: {e}")),
    }
}

/// The text a Settings change is written into. A file that does not parse is refused: NOBLE runs on the
/// defaults then, and a rewrite built from them would wipe the user's `[[launchers]]` blocks and the rest of the
/// broken text. The error carries the line to open (`read_for_edit` errors have none).
pub fn read_for_settings(path: &Path) -> Result<String, ConfigError> {
    let text = read_for_edit(path).map_err(|text| ConfigError { text, line: None })?;
    if let Err(e) = parse(&text) {
        return Err(ConfigError {
            text: format!("settings not saved: fix config.toml first ({})", e.text),
            line: e.line,
        });
    }
    Ok(text)
}

/// Byte index of the `#` that starts a line's comment; a `#` inside a "basic" or 'literal'
/// string does not count.
fn comment_start(line: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (i, c) in line.char_indices() {
        match quote {
            Some('"') if escaped => escaped = false,
            Some('"') if c == '\\' => escaped = true,
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '#' => return Some(i),
            None => {}
        }
    }
    None
}

/// A line without its comment.
fn strip_comment(line: &str) -> &str {
    comment_start(line).map_or(line, |i| &line[..i])
}

pub fn mtime_of(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The part of a `key = value` line after the first `=` outside quotes (the whole line when none).
fn strip_value(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (i, c) in line.char_indices() {
        match quote {
            Some('"') if escaped => escaped = false,
            Some('"') if c == '\\' => escaped = true,
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if c == '=' => return &line[i + 1..],
            None => {}
        }
    }
    line
}

/// Bracket depth (`[` / `{`) after `line`, starting from `depth`; brackets inside strings and
/// comments do not count. Multi-line strings are not supported (the quote state resets per line).
fn bracket_depth(line: &str, mut depth: usize) -> usize {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for c in line.chars() {
        match quote {
            Some('"') if escaped => escaped = false,
            Some('"') if c == '\\' => escaped = true,
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None => match c {
                '"' | '\'' => quote = Some(c),
                '#' => break,
                '[' | '{' => depth += 1,
                ']' | '}' => depth = depth.saturating_sub(1),
                _ => {}
            },
        }
    }
    depth
}

/// Brackets a line opens and leaves open (`x = [` gives 1): what the next lines continue. Comments, blank and
/// header lines open none (a header starting a line is never a continuation).
fn value_depth(line: &str) -> usize {
    let t = line.trim();
    if t.is_empty() || t.starts_with('#') || t.starts_with('[') {
        return 0;
    }
    bracket_depth(strip_value(t), 0)
}

/// The delimiter of the multi-line string (`"""` or `'''`) still open after `line`, given the one open before it.
/// Quotes of single-line strings and comments are skipped, so a `"""` inside them does not count.
fn multiline_after(line: &str, open: Option<&'static str>) -> Option<&'static str> {
    let mut open = open;
    let mut rest = line;
    loop {
        if let Some(delim) = open {
            // Inside a basic string a backslash escapes the next character (`\"""`); a literal one has no escapes.
            let mut skip = false;
            let mut end = None;
            for (i, c) in rest.char_indices() {
                if skip {
                    skip = false;
                } else if delim == "\"\"\"" && c == '\\' {
                    skip = true;
                } else if rest[i..].starts_with(delim) {
                    end = Some(i + delim.len());
                    break;
                }
            }
            match end {
                Some(e) => {
                    open = None;
                    rest = &rest[e..];
                }
                None => return Some(delim),
            }
        } else {
            let mut quote: Option<char> = None;
            let mut escaped = false;
            let mut start = None;
            for (i, c) in rest.char_indices() {
                match quote {
                    Some('"') if escaped => escaped = false,
                    Some('"') if c == '\\' => escaped = true,
                    Some(q) if c == q => quote = None,
                    Some(_) => {}
                    None if rest[i..].starts_with("\"\"\"") => {
                        start = Some((i + 3, "\"\"\""));
                        break;
                    }
                    None if rest[i..].starts_with("'''") => {
                        start = Some((i + 3, "'''"));
                        break;
                    }
                    None if c == '"' || c == '\'' => quote = Some(c),
                    None if c == '#' => return None,
                    None => {}
                }
            }
            match start {
                Some((e, delim)) => {
                    open = Some(delim);
                    rest = &rest[e..];
                }
                None => return None,
            }
        }
    }
}

/// The key of an assignment line, also when its value goes on over several lines (`keys = [`). The text before
/// the first `=` outside quotes is parsed as TOML, so `"theme" = …` gives `theme`; `None` for comments, headers,
/// blank lines and dotted keys.
fn assignment_key(line: &str) -> Option<String> {
    let t = line.trim();
    if t.is_empty() || t.starts_with('#') || t.starts_with('[') {
        return None;
    }
    let value = strip_value(t);
    if value.len() == t.len() {
        return None;
    }
    let lhs = &t[..t.len() - value.len() - 1];
    let table: toml::Table = toml::from_str(&format!("{lhs} = 0")).ok()?;
    let mut keys = table.iter();
    let (key, v) = keys.next()?;
    (keys.next().is_none() && !v.is_table()).then(|| key.clone())
}

/// The line ending of a text: CRLF when it has any (Notepad on Windows), otherwise LF. `lines()` drops the `\r`,
/// so a rewrite joins with this to keep the file's endings.
fn eol_of(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

/// Updates a `key = value` line in a section preserving its comments; appends the
/// line at the end of the section when missing, and creates the section at the end
/// of the file when it does not exist. The section header is read like `edit_binding` does (`[ general ]`
/// counts), the key through its TOML form (`"theme"` counts), lines inside multi-line strings are left alone and
/// the file keeps its line endings. Use `set_value_checked` to write the result to disk.
pub fn set_value(text: &str, section: &str, key: &str, value_toml: &str) -> String {
    // A UTF-8 BOM (Notepad's "UTF-8 with BOM") would hide the first header: edit the rest, keep the BOM.
    if let Some(rest) = text.strip_prefix(BOM) {
        return format!("{BOM}{}", set_value(rest, section, key, value_toml));
    }
    let header = format!("[{section}]");
    let mut out: Vec<String> = Vec::new();
    let mut in_section = false;
    let mut section_seen = false;
    let mut done = false;
    let mut string_open: Option<&'static str> = None;
    // Brackets of a multi-line array still open: its lines are values, so `[1],` is no header.
    let mut depth = 0;
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        let inside_string = string_open.is_some();
        string_open = multiline_after(line, string_open);
        if inside_string {
            out.push(line.to_string());
            continue;
        }
        if depth > 0 {
            depth = bracket_depth(line, depth);
            out.push(line.to_string());
            continue;
        }
        if trimmed.starts_with('[') {
            if in_section && !done {
                // Append at the end of the section (before the trailing blank lines).
                let mut tail = Vec::new();
                while let Some(l) = out.pop_if(|l| l.trim().is_empty()) {
                    tail.push(l);
                }
                out.push(format!("{key} = {value_toml}"));
                out.extend(tail);
                done = true;
            }
            in_section = header_name(line).as_deref() == Some(section);
            section_seen |= in_section;
        } else if in_section && !done && assignment_key(line).as_deref() == Some(key) {
            let comment = comment_start(line).map(|i| &line[i..]).unwrap_or("");
            let new_line = format!("{key} = {value_toml}");
            let padded = if comment.is_empty() {
                new_line
            } else {
                let pad = 25usize.saturating_sub(new_line.len()).max(1);
                format!("{new_line}{}{}", " ".repeat(pad), comment.trim_start())
            };
            out.push(padded);
            done = true;
            // A multi-line value: drop its continuation lines too (an array/table, or a multi-line string).
            let mut depth = bracket_depth(strip_value(line), 0);
            while depth > 0 || string_open.is_some() {
                let Some(next) = lines.next() else { break };
                if string_open.is_some() {
                    string_open = multiline_after(next, string_open);
                } else {
                    depth = bracket_depth(next, depth);
                }
            }
            continue;
        }
        depth = value_depth(line);
        out.push(line.to_string());
    }
    if !done {
        if in_section {
            out.push(format!("{key} = {value_toml}"));
        } else if !section_seen {
            out.push(String::new());
            out.push(header);
            out.push(format!("{key} = {value_toml}"));
        }
    }
    let eol = eol_of(text);
    let mut s = out.join(eol);
    s.push_str(eol);
    s
}

/// `set_value` for a file that is going to be written: refuses a section written in another form (inline table
/// or dotted keys: a header would duplicate it) and checks the result, which must parse as a config and hold
/// exactly `value_toml` at `[section] key`. The error says that nothing was saved.
pub fn set_value_checked(text: &str, section: &str, key: &str, value_toml: &str) -> Result<String, String> {
    if defined_without_header(text, section) {
        return Err(format!(
            "not saved: {section} is written in another form in config.toml (inline or dotted keys): edit it by hand"
        ));
    }
    let refused = |why: &str| format!("not saved, the change would break config.toml ({why}): edit it by hand");
    let wanted = toml::from_str::<toml::Table>(&format!("v = {value_toml}"))
        .ok()
        .and_then(|mut t| t.remove("v"))
        .ok_or_else(|| refused("the value is not valid TOML"))?;
    let updated = set_value(text, section, key, value_toml);
    if let Err(e) = parse(&updated) {
        return Err(refused(&e.text));
    }
    let doc: toml::Table = updated.parse().map_err(|_| refused("it does not parse"))?;
    let mut node = Some(&doc);
    for part in section.split('.') {
        node = node.and_then(|t| t.get(part)).and_then(toml::Value::as_table);
    }
    if node.and_then(|t| t.get(key)) != Some(&wanted) {
        return Err(refused("the line could not be placed"));
    }
    Ok(updated)
}

/// What an old `[[launchers]]` block held besides the keys NOBLE writes; it stays with the launcher of the same
/// command.
#[derive(Default)]
struct OldLauncher {
    command: Option<String>,
    /// Comment lines above its header, after the launcher block before it.
    lead: Vec<String>,
    /// The block's own comments.
    notes: Vec<String>,
    /// Its other keys, with the lines of their values.
    keys: Vec<String>,
    /// Its lines, for reading `command`.
    body: String,
}

/// Replaces every `[[launchers]]` block (also spelled `[[ launchers ]]`) with the given list; everything else
/// (comments included) is preserved, and so are the file's line endings. The blocks go where the first one was,
/// or at the end. A block's comments and other keys stay with the launcher of the same command, the comments of a
/// removed launcher after the blocks.
pub fn set_launchers(text: &str, list: &[Launcher]) -> String {
    if let Some(rest) = text.strip_prefix(BOM) {
        return format!("{BOM}{}", set_launchers(rest, list));
    }
    let mut out: Vec<String> = Vec::new();
    let mut insert_at = None;
    let mut old: Vec<OldLauncher> = Vec::new();
    let mut in_block = false;
    // Comment and blank lines in a block, not placed yet: after its last key they belong to what follows.
    let mut pending: Vec<String> = Vec::new();
    let mut string_open: Option<&'static str> = None;
    let mut depth = 0;
    // The assignment whose value goes on is one NOBLE writes.
    let mut ours = false;
    for line in text.lines() {
        let trimmed = line.trim();
        let (in_string, inside) = (string_open.is_some(), string_open.is_some() || depth > 0);
        string_open = multiline_after(line, string_open);
        depth = match (inside, in_string) {
            (false, _) => value_depth(line),
            (true, true) => depth,
            (true, false) => bracket_depth(line, depth),
        };
        if !inside && trimmed.starts_with('[') {
            in_block = array_header_name(line).as_deref() == Some("launchers");
            if in_block {
                insert_at.get_or_insert(out.len());
                let mut block = OldLauncher::default();
                let first = pending.iter().position(|l| !l.trim().is_empty());
                let last = pending.iter().rposition(|l| !l.trim().is_empty());
                if let (Some(first), Some(last)) = (first, last) {
                    block.lead = pending[first..=last].to_vec();
                }
                pending.clear();
                block.notes.extend(comment_start(line).map(|i| line[i..].to_string()));
                old.push(block);
            } else {
                out.append(&mut pending);
                out.push(line.to_string());
            }
            continue;
        }
        let Some(block) = old.last_mut().filter(|_| in_block) else {
            out.push(line.to_string());
            continue;
        };
        block.body.push_str(line);
        block.body.push('\n');
        if inside {
            if !ours {
                block.keys.push(line.to_string());
            }
        } else if trimmed.is_empty() || trimmed.starts_with('#') {
            pending.push(line.to_string());
        } else {
            block.notes.extend(pending.drain(..).filter(|l| !l.trim().is_empty()));
            ours = matches!(assignment_key(line).as_deref(), Some("key" | "name" | "command" | "show"));
            if !ours {
                block.keys.push(line.to_string());
            } else {
                block.notes.extend(comment_start(line).map(|i| line[i..].to_string()));
            }
        }
    }
    out.append(&mut pending);
    for block in &mut old {
        let table = toml::from_str::<toml::Table>(&block.body).ok();
        block.command = table.and_then(|t| t.get("command")?.as_str().map(str::to_string));
    }
    let quote = |s: &str| toml::Value::String(s.to_string()).to_string();
    let mut blocks = Vec::new();
    for (i, l) in list.iter().enumerate() {
        if i > 0 {
            blocks.push(String::new());
        }
        let found = old.iter().position(|o| o.command.as_deref() == Some(l.command.as_str()));
        let mut kept = found.map(|at| old.remove(at)).unwrap_or_default();
        blocks.append(&mut kept.lead);
        blocks.push("[[launchers]]".into());
        blocks.append(&mut kept.notes);
        blocks.push(format!("key = {}", quote(&l.key)));
        blocks.push(format!("name = {}", quote(&l.name)));
        blocks.push(format!("command = {}", quote(&l.command)));
        if !l.show {
            blocks.push("show = false".into());
        }
        blocks.append(&mut kept.keys);
    }
    for gone in old {
        let comments: Vec<String> = gone.lead.into_iter().chain(gone.notes).collect();
        if !comments.is_empty() {
            blocks.push(String::new());
            blocks.extend(comments);
        }
    }
    let at = insert_at.unwrap_or_else(|| {
        if out.last().is_some_and(|l| !l.trim().is_empty()) {
            out.push(String::new());
        }
        out.len()
    });
    // Leave a blank line when another section follows.
    if at < out.len() && !out[at].trim().is_empty() {
        blocks.push(String::new());
    }
    out.splice(at..at, blocks);
    let eol = eol_of(text);
    let mut s = out.join(eol);
    s.push_str(eol);
    s
}

/// `set_launchers` for a file that is going to be written: the result must parse as a config and hold exactly
/// the given launchers (read from the raw TOML, since `parse` adds missing default launchers). Otherwise the
/// error says that nothing was saved.
pub fn set_launchers_checked(text: &str, list: &[Launcher]) -> Result<String, String> {
    let refused = |why: &str| format!("not saved, the change would break config.toml ({why}): edit it by hand");
    let updated = set_launchers(text, list);
    if let Err(e) = parse(&updated) {
        return Err(refused(&e.text));
    }
    let doc: toml::Table = updated.parse().map_err(|_| refused("it does not parse"))?;
    let written: Option<Vec<Launcher>> = match doc.get("launchers") {
        None => Some(Vec::new()),
        Some(toml::Value::Array(a)) => a.iter().map(|v| v.clone().try_into().ok()).collect(),
        Some(_) => None,
    };
    if written.as_deref() != Some(list) {
        return Err(refused("the launchers could not be placed"));
    }
    Ok(updated)
}

/// The key of a `key = value` line, `None` for comments, headers, blank lines and anything that is not
/// one single-line pair. Parsed as TOML, so quoted keys such as `"="` or `"\""` come out right.
fn line_key(line: &str) -> Option<String> {
    let t = line.trim();
    if t.is_empty() || t.starts_with('#') || t.starts_with('[') {
        return None;
    }
    let table: toml::Table = toml::from_str(t).ok()?;
    let mut keys = table.keys();
    let key = keys.next()?.clone();
    keys.next().is_none().then_some(key)
}

/// Two spellings of one key chord (`ctrl+a` and `Ctrl+A`) are the same entry.
fn same_chord(a: &str, b: &str) -> bool {
    match (crate::keys::Chord::parse(a), crate::keys::Chord::parse(b)) {
        (Some(x), Some(y)) => x == y,
        _ => a == b,
    }
}

/// A TOML string literal (quoted and escaped).
fn quoted(s: &str) -> String {
    toml::Value::String(s.to_string()).to_string()
}

/// Adds `entry` at the end of the table in `out`: before its trailing blank lines, and before a comment
/// that sits right above the next header (with no blank line in between) because that comment titles the
/// next table.
fn push_at_table_end(out: &mut Vec<String>, entry: &str) {
    let mut tail = Vec::new();
    while let Some(l) = out.pop_if(|l| l.trim().is_empty() || l.trim().starts_with('#')) {
        tail.push(l);
    }
    tail.reverse();
    // With a blank line in the run, the entry goes before the first one (comments above it belong to the
    // table); without one, before the whole run.
    let at = tail.iter().position(|l| l.trim().is_empty()).unwrap_or(0);
    out.extend(tail.drain(..at));
    out.push(entry.to_string());
    out.extend(tail);
}

/// The dotted name of the table a header line opens (`[keys.prefix_bindings]`, also spelled
/// `[ keys . "prefix_bindings" ]`); `None` for other lines and for arrays of tables (`[[launchers]]`).
fn header_name(line: &str) -> Option<String> {
    let inner = strip_comment(line.trim()).trim().strip_prefix('[')?.strip_suffix(']')?;
    if inner.starts_with('[') || inner.ends_with(']') {
        return None;
    }
    let parts: Vec<&str> = inner.split('.').map(|p| p.trim().trim_matches(|c| c == '"' || c == '\'')).collect();
    Some(parts.join("."))
}

/// Whether `table` exists in the text without a header line for it: an inline table
/// (`prefix_bindings = { … }`) or dotted keys (`prefix_bindings."x" = …`). Adding a header for it
/// would then make a duplicate table, so the edit is refused instead.
fn defined_without_header(text: &str, table: &str) -> bool {
    let text = text.strip_prefix(BOM).unwrap_or(text);
    let Ok(doc) = text.parse::<toml::Table>() else { return false };
    let mut node: Option<&toml::Table> = Some(&doc);
    for part in table.split('.') {
        node = node.and_then(|t| t.get(part)).and_then(toml::Value::as_table);
    }
    node.is_some() && !text.lines().any(|l| header_name(l).as_deref() == Some(table))
}

/// The one edit behind `set_binding` and `remove_binding`: `Some(value)` writes `"chord" = "value"` in
/// `[table]` (in place of the line of that chord, its comment kept; else at the end of the table; the
/// table is created at the end of the file when missing), `None` deletes the chord's line. Everything
/// else stays as it is; a file without a change is returned untouched. The result must parse as a
/// config: otherwise nothing is written and the error says why. A table written in another form
/// (see `defined_without_header`) is refused rather than duplicated.
fn edit_binding(text: &str, table: &str, chord: &str, value: Option<&str>) -> Result<String, String> {
    if let Some(rest) = text.strip_prefix(BOM) {
        return edit_binding(rest, table, chord, value).map(|s| format!("{BOM}{s}"));
    }
    if defined_without_header(text, table) {
        return Err(format!(
            "{table} is written in another form in config.toml (inline or dotted keys): edit it by hand"
        ));
    }
    let header = format!("[{table}]");
    let entry = value.map(|v| format!("{} = {}", quoted(chord), quoted(v)));
    let mut out: Vec<String> = Vec::new();
    let mut in_table = false;
    let mut seen_table = false;
    let mut done = false;
    let mut changed = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            if in_table && !done {
                if let Some(e) = &entry {
                    push_at_table_end(&mut out, e);
                    changed = true;
                }
                done = true;
            }
            in_table = header_name(line).as_deref() == Some(table);
            seen_table |= in_table;
        } else if in_table && line_key(line).is_some_and(|k| same_chord(&k, chord)) {
            // The first line of the chord is replaced (or dropped); any later duplicate is dropped.
            if !done {
                if let Some(e) = &entry {
                    let comment = comment_start(line).map(|i| format!("  {}", &line[i..])).unwrap_or_default();
                    out.push(format!("{e}{comment}"));
                }
                done = true;
            }
            changed = true;
            continue;
        }
        out.push(line.to_string());
    }
    if !done && let Some(e) = &entry {
        if in_table {
            push_at_table_end(&mut out, e);
            changed = true;
        } else if !seen_table {
            out.push(String::new());
            out.push(header);
            out.push(e.clone());
            changed = true;
        }
    }
    let updated = if changed {
        // `lines()` dropped the `\r` of a CRLF file (Notepad on Windows): the file keeps its line endings.
        let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let mut s = out.join(eol);
        s.push_str(eol);
        s
    } else {
        text.to_string()
    };
    match parse(&updated) {
        Ok(_) => Ok(updated),
        Err(e) => Err(format!("not saved, the edit would break config.toml: {}", e.text)),
    }
}

/// Sets `"chord" = "value"` in the `[table]` of the config text (`value` "none" unbinds the chord),
/// preserving the comments and every other line.
pub fn set_binding(text: &str, table: &str, chord: &str, value: &str) -> Result<String, String> {
    edit_binding(text, table, chord, Some(value))
}

/// Removes the `chord` line from the `[table]` of the config text, so the default binding applies again.
pub fn remove_binding(text: &str, table: &str, chord: &str) -> Result<String, String> {
    edit_binding(text, table, chord, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OSC 52 clipboard writes from programs are on by default (as before the setting) and can be turned off.
    #[test]
    fn resume_agents_defaults_on_and_can_be_turned_off() {
        assert!(Config::default().terminal.resume_agents);
        assert!(parse(DEFAULT_CONFIG).unwrap().terminal.resume_agents);
        assert!(!parse("[terminal]\nresume_agents = false\n").unwrap().terminal.resume_agents);
        // A config written before the key existed keeps the default.
        assert!(parse("[terminal]\nshell = \"\"\n").unwrap().terminal.resume_agents);
    }

    #[test]
    fn osc52_write_defaults_on_and_can_be_turned_off() {
        assert!(Config::default().terminal.osc52_write);
        assert!(parse(DEFAULT_CONFIG).unwrap().terminal.osc52_write);
        assert!(!parse("[terminal]\nosc52_write = false\n").unwrap().terminal.osc52_write);
    }

    /// Without a folder for the files there is no `Paths` at all: never a relative `.noble` in the working folder.
    #[test]
    fn paths_never_fall_back_to_the_working_folder() {
        let home = PathBuf::from("noble-home");
        let p = Paths::from_dirs(Some(home.clone()), None, None, None).unwrap();
        assert_eq!((p.config.clone(), p.data.clone()), (home.join("config.toml"), home.clone()));
        let split = Paths::from_dirs(None, Some("cfg".into()), Some("data".into()), None).unwrap();
        assert_eq!((split.config, split.data), (PathBuf::from("cfg").join("config.toml"), PathBuf::from("data")));
        // A config file named on the command line needs no config folder, but the data still needs one.
        let named = Paths::from_dirs(None, None, Some("data".into()), Some("my.toml".into())).unwrap();
        assert_eq!(named.config, PathBuf::from("my.toml"));
        assert!(Paths::from_dirs(None, None, Some("data".into()), None).is_none());
        assert!(Paths::from_dirs(None, Some("cfg".into()), None, None).is_none());
        assert!(Paths::from_dirs(None, None, None, Some("my.toml".into())).is_none());
    }

    /// The provider list is spelled out in several places; all of them must match the `ai::providers` registry
    /// (a new provider added to one place only would silently vanish from config, Settings or the defaults).
    #[test]
    fn provider_lists_match_the_registry() {
        let ids: Vec<&str> = crate::ai::providers::registry().iter().map(|p| p.id).collect();
        fn owned(v: &[String]) -> Vec<&str> {
            v.iter().map(String::as_str).collect()
        }
        // `AiCfg::default`
        assert_eq!(owned(&AiCfg::default().providers), ids);
        // `DEFAULT_CONFIG`
        assert_eq!(owned(&parse(DEFAULT_CONFIG).unwrap().ai.providers), ids);
        // The Settings rows (`app::PROVIDER_KEYS`)
        let keys: Vec<&str> = crate::app::PROVIDER_KEYS.iter().map(|k| k.provider_id()).collect();
        assert_eq!(keys, ids);
        // The allow-list in `parse` keeps every registry id and drops unknown ones.
        let quoted: Vec<String> = ids.iter().map(|i| format!("\"{i}\"")).collect();
        let text = format!(
            "[ai]
providers = [{}, \"bogus\"]
",
            quoted.join(", ")
        );
        assert_eq!(owned(&parse(&text).unwrap().ai.providers), ids);
    }

    #[test]
    fn default_template_parses() {
        let cfg = parse(DEFAULT_CONFIG).unwrap();
        assert_eq!(cfg.general.theme, "amber");
        assert_eq!(cfg.launchers.len(), DEFAULT_LAUNCHERS.len());
        assert_eq!(cfg.keys.prefix, "ctrl+a");
        assert_eq!(cfg, Config::default());
    }

    #[test]
    fn partial_config_uses_defaults() {
        let cfg = parse("[general]\ntheme = \"ice\"\n").unwrap();
        assert_eq!(cfg.general.theme, "ice");
        assert!(cfg.general.boot_animation);
        assert_eq!(cfg.terminal.scrollback, 5000);
        assert_eq!(cfg.launchers.len(), DEFAULT_LAUNCHERS.len());
    }

    #[test]
    fn set_launchers_rewrites_blocks() {
        let mut list = default_launchers();
        list[1].show = false;
        list[0].key = "l".into();
        let out = set_launchers(DEFAULT_CONFIG, &list);
        let cfg = parse(&out).unwrap();
        assert_eq!(cfg.launchers, list);
        assert_eq!(out.matches("[[launchers]]").count(), list.len());
        assert!(out.contains("show = false") && out.contains("# One-key commands for the selected project"));
        // Blocks sitting before another section are changed correctly too.
        let text = "[[launchers]]\nkey = \"c\"\nname = \"a\"\ncommand = \"a\"\n\n[general]\ntheme = \"ice\"\n";
        let cfg = parse(&set_launchers(text, &list)).unwrap();
        assert_eq!(cfg.launchers, list);
        assert_eq!(cfg.general.theme, "ice");
    }

    #[test]
    fn old_config_gets_new_launchers() {
        // Old config: only claude/codex, "e" on another command, codex hidden.
        let text = "[[launchers]]
key = \"c\"
name = \"claude\"
command = \"claude\"

                    [[launchers]]
key = \"x\"
name = \"codex\"
command = \"codex\"
show = false

                    [[launchers]]
key = \"e\"
name = \"aider\"
command = \"aider\"
";
        let cfg = parse(text).unwrap();
        let names: Vec<_> = cfg.launchers.iter().map(|l| (l.key.as_str(), l.name.as_str())).collect();
        assert_eq!(names[..5], [("c", "claude"), ("x", "codex"), ("e", "aider"), ("l", "opencode"), ("i", "copilot")]);
        assert_eq!(cfg.launchers.len(), DEFAULT_LAUNCHERS.len() + 1);
        // The keys do not clash.
        let mut keys: Vec<_> = cfg.launchers.iter().map(|l| l.key.clone()).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), cfg.launchers.len());
        assert!(!cfg.launchers[1].show);
        // The provider list stays as the user chose it.
        let cfg = parse(
            "[ai]
providers = [\"claude\", \"gemini\"]
",
        )
        .unwrap();
        assert_eq!(cfg.ai.providers, ["claude"]);
    }

    #[test]
    fn bad_config_reports_error() {
        assert!(parse("[general\ntheme=").is_err());
    }

    /// Broken files never crash: every unreadable or invalid file yields the defaults plus an error
    /// (shown as a toast), and a missing file gets the template.
    #[test]
    fn load_reports_broken_files() {
        let dir = std::env::temp_dir().join(format!("noble-cfg-load-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let cases: [(&[u8], bool); 7] = [
            (b"[general\ntheme=", true),
            (b"[general]\ntheme = 5\n", true),
            (b"[general]\ntheme = \"\xff\xfe\"\n", true),
            (b"\xef\xbb\xbf[general]\ntheme = \"ice\"\n", false),
            (b"[general]\ntheme = \"ice\"\n[general]\n", true),
            (b"\0\0\0", true),
            (b"", false),
        ];
        for (bytes, broken) in cases {
            std::fs::write(&path, bytes).unwrap();
            let loaded = load(&path);
            assert_eq!(loaded.error.is_some(), broken, "{:?}: {:?}", String::from_utf8_lossy(bytes), loaded.error);
        }
        // The line (and column) of a TOML mistake stay in the message, so the toast can open the file there.
        let at = |text: &str| parse(text).err().map(|e| (e.line, e.text));
        assert_eq!(
            at("[general]\ntheme = \"ice\"\n\n[ai]\nenabled = \"yes\"\n"),
            Some((Some(5), "config line 5, column 11: invalid type: string \"yes\", expected a boolean".into()))
        );
        let (line, text) = at("[general\ntheme=").unwrap();
        assert_eq!(line, Some(1));
        assert!(text.starts_with("config line 1, column ") && !text.contains('\n'), "{text}");
        std::fs::remove_file(&path).unwrap();
        let loaded = load(&path);
        assert!(loaded.error.is_none() && path.is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A " #" inside a quoted value is not a comment: the old value must not leak into the new line.
    #[test]
    fn set_value_hash_inside_quotes() {
        let text = "[general]\noperator = \"team #1\"   # greeting name\nshell = 'C:\\x #y'\n";
        let out = set_value(text, "general", "operator", "\"bob\"");
        assert!(out.contains("operator = \"bob\""), "{out}");
        assert!(out.contains("# greeting name") && !out.contains("#1"), "{out}");
        assert_eq!(parse(&out).unwrap().general.operator, "bob");
        let out = set_value(text, "general", "shell", "\"sh\"");
        assert!(!out.contains("#y"), "{out}");
        assert_eq!(parse(&out).unwrap().terminal.shell, "", "shell lives in [terminal]");
        // No comment at all: only the new value remains.
        let out = set_value("[general]\noperator = \"a #b\"\n", "general", "operator", "\"c\"");
        assert_eq!(out, "[general]\noperator = \"c\"\n");
    }

    #[test]
    fn set_launchers_keeps_comments_and_other_keys() {
        let tail = "# my note about codex\n\n# ── My projects ──\n# keep these roots in sync\n[projects]\nroots = []\n";
        let text = format!(
            "# mine\n[[launchers]] # main\nkey = \"c\"\nname = \"claude\"\ncommand = \"claude\" # careful\n\
             extra = [\n  1,\n]\n\n# aider below\n[[launchers]]\n# work account\nkey = \"a\"\nname = \"aider\"\n\
             command = \"aider\"\n{tail}"
        );
        let mut list = parse(&text).unwrap().launchers;
        list[0].show = false;
        let out = set_launchers_checked(&text, &list).unwrap();
        assert!(out.ends_with(tail), "what follows the blocks stays before the next section:\n{out}");
        assert!(out.contains("# mine\n[[launchers]]\n# main\n# careful\nkey = \"c\""), "{out}");
        assert!(out.contains("show = false\nextra = [\n  1,\n]\n"), "{out}");
        assert!(out.contains("# aider below\n[[launchers]]\n# work account\nkey = \"a\""), "{out}");
        assert_eq!(set_launchers(&out, &list), out, "a second save changes nothing");
        // A removed launcher leaves its comments behind, and they join no other block's keys.
        list.retain(|l| l.command != "aider");
        let out = set_launchers_checked(&out, &list).unwrap();
        assert!(out.contains("# aider below\n# work account\n") && !out.contains("name = \"aider\""), "{out}");
        assert!(out.ends_with(tail), "{out}");
    }

    /// A section header with a trailing comment is still the section (no duplicate table).
    #[test]
    fn set_value_header_with_comment() {
        let text = "[general]   # look\ntheme = \"ice\"\n\n[ai]\n";
        let out = set_value(text, "general", "theme", "\"synth\"");
        assert_eq!(parse(&out).map(|c| c.general.theme), Ok("synth".into()), "{out}");
        assert_eq!(out.matches("[general]").count(), 1, "{out}");
        let out = set_value(text, "general", "clock_24h", "false");
        assert!(parse(&out).is_ok_and(|c| !c.general.clock_24h), "{out}");
        // The same for launcher blocks: the commented block is replaced, not kept next to the new ones.
        let text = "[[launchers]]  # mine\nkey = \"c\"\nname = \"a\"\ncommand = \"a\"\n";
        let list = default_launchers();
        let out = set_launchers(text, &list);
        assert_eq!(parse(&out).map(|c| c.launchers), Ok(list), "{out}");
    }

    #[test]
    fn read_for_edit_never_replaces_unreadable_files() {
        let dir = std::env::temp_dir().join(format!("noble-cfg-edit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        assert_eq!(read_for_edit(&path).as_deref(), Ok(DEFAULT_CONFIG));
        std::fs::write(&path, b"# caf\xe9\n[general]\n").unwrap();
        assert!(read_for_edit(&path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A Settings change is refused while config.toml does not parse, so a rewrite never rebuilds the broken
    /// file from the defaults (and wipes its `[[launchers]]` blocks). The refusal names the line to open.
    #[test]
    fn settings_are_refused_while_config_is_broken() {
        let dir = std::env::temp_dir().join(format!("noble-cfg-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        let broken = concat!(
            "[general]\ntheme = \"dark\"\n\n",
            "[[launchers]]\nkey = \"c\"\nname = \"Claude\"\ncommand = \"claude\"\n\n",
            "[terminal\n",
        );
        std::fs::write(&path, broken).unwrap();
        let err = read_for_settings(&path).unwrap_err();
        assert!(err.text.starts_with("settings not saved: fix config.toml first"), "{}", err.text);
        assert_eq!(err.line, Some(9), "{err:?}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), broken, "the file is not touched");
        // A valid file (and a missing one, which gets the template) is read as before.
        std::fs::write(&path, "[general]\ntheme = \"dark\"\n").unwrap();
        assert!(read_for_settings(&path).is_ok());
        std::fs::remove_file(&path).unwrap();
        assert_eq!(read_for_settings(&path).as_deref(), Ok(DEFAULT_CONFIG));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Random config texts: `set_value` never panics, and a file that parsed before still parses after.
    #[test]
    fn set_value_fuzz_keeps_valid_files_valid() {
        const LINES: [&str; 18] = [
            "[general]",
            "[general] # c",
            "[terminal]",
            "[keys]",
            "[keys.prefix_bindings]",
            "# comment with = sign",
            "",
            "   ",
            "theme = \"ice\"",
            "theme = \"a #b\" # c",
            "operator = 'x # y'",
            "operator = \"é日🙂\"   # ünïcode",
            "shell = \"\"",
            "\"%\" = \"split_right\"",
            "notify_after = 10",
            "clock_24h = true#tight",
            "\t theme = \"tab\"",
            "[[launchers]]",
        ];
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let targets = [("general", "theme"), ("general", "operator"), ("terminal", "shell"), ("keys", "prefix")];
        for _ in 0..3000 {
            let n = next() % 8;
            let text: Vec<&str> = (0..n).map(|_| LINES[(next() % LINES.len() as u64) as usize]).collect();
            let text = text.join("\n");
            let (section, key) = targets[(next() % targets.len() as u64) as usize];
            let out = set_value(&text, section, key, "\"v #1\"");
            if parse(&text).is_ok() {
                assert!(parse(&out).is_ok(), "{text:?}\n→\n{out}");
            }
        }
    }

    /// The checked edit ends in a file that parses and holds the value, or in a refusal.
    fn checked_theme(text: &str) -> Result<String, String> {
        set_value_checked(text, "general", "theme", "\"ice\"")
    }

    fn theme_of(text: &str) -> String {
        let doc: toml::Table = text.parse().unwrap();
        doc["general"]["theme"].as_str().unwrap().to_string()
    }

    /// A spaced header, a quoted key and a commented line are found, not duplicated.
    #[test]
    fn set_value_finds_spaced_headers_and_quoted_keys() {
        let out = checked_theme("[ general ]\ntheme = \"amber\"\n").unwrap();
        assert_eq!(theme_of(&out), "ice");
        assert_eq!(out.matches("general").count(), 1, "{out}");
        let out = checked_theme("[general]\n\"theme\" = \"amber\" # keep\n").unwrap();
        assert_eq!(theme_of(&out), "ice");
        assert!(out.contains("# keep") && out.matches("theme").count() == 1, "{out}");
        let out = checked_theme("[ \"general\" ]\n").unwrap();
        assert_eq!(theme_of(&out), "ice");
    }

    /// A section written as dotted keys or an inline table is refused with the file untouched.
    #[test]
    fn set_value_checked_refuses_other_forms() {
        for text in ["general.theme = \"amber\"\n", "general = { theme = \"amber\" }\n"] {
            let e = checked_theme(text).unwrap_err();
            assert!(e.contains("not saved") && e.contains("by hand"), "{e}");
        }
    }

    /// A leading UTF-8 BOM does not hide the first header from the line editors; it is kept.
    #[test]
    fn bom_file_is_edited_in_place() {
        let bom = "\u{feff}";
        for eol in ["\n", "\r\n"] {
            let text = format!("{bom}[general]{eol}theme = \"a\"{eol}");
            let out = set_value_checked(&text, "general", "theme", "\"b\"").unwrap();
            assert_eq!(out, format!("{bom}[general]{eol}theme = \"b\"{eol}"));
            let text = format!("{bom}[keys.prefix_bindings]{eol}\"v\" = \"help\"{eol}");
            let out = set_binding(&text, "keys.prefix_bindings", "v", "split_right").unwrap();
            assert_eq!(out, format!("{bom}[keys.prefix_bindings]{eol}\"v\" = \"split_right\"{eol}"));
            let text = format!("{bom}[[launchers]]{eol}key = \"x\"{eol}name = \"X\"{eol}command = \"x\"{eol}");
            let l = Launcher { key: "y".into(), name: "Y".into(), command: "y".into(), show: true };
            let out = set_launchers_checked(&text, std::slice::from_ref(&l)).unwrap();
            assert!(out.starts_with(bom) && out.matches("[[launchers]]").count() == 1, "{out:?}");
        }
    }

    #[test]
    fn unknown_keys_line_with_bom() {
        let keys = unknown_keys("\u{feff}[general]\nthemee = \"a\"\n");
        assert_eq!(keys.len(), 1);
        assert_eq!(keys[0].line, Some(2));
        let keys = unknown_keys("\u{feff}[generall]\nx = 1\n");
        assert_eq!(keys[0].line, Some(1), "{keys:?}");
    }

    /// A line inside a multi-line string is not a header and not the key: the real value is replaced.
    #[test]
    fn set_value_skips_multiline_strings() {
        let text = "[general]\noperator = \"\"\"\n[x]\ntheme = \"fake\"\n\"\"\"\ntheme = \"amber\"\n";
        let out = checked_theme(text).unwrap();
        assert_eq!(theme_of(&out), "ice");
        assert!(out.contains("theme = \"fake\""), "the string is untouched: {out}");
        // The replaced value itself is a multi-line string.
        let text = "[general]\ntheme = \"\"\"\n[x]\n\"\"\"\noperator = \"o\"\n";
        let out = checked_theme(text).unwrap();
        assert_eq!(theme_of(&out), "ice");
        assert!(!out.contains("[x]") && out.contains("operator"), "{out}");
    }

    /// A continuation line of a multi-line array that starts with `[` is a value, not a header: the key goes
    /// into its own section, once, and the file still parses.
    #[test]
    fn set_value_ignores_nested_array_lines() {
        let nested = "[general]\nx = [\n  [1],\n  [2]\n]\ntheme = \"amber\"\n";
        let out = checked_theme(nested).unwrap();
        assert_eq!(theme_of(&out), "ice");
        assert_eq!(out.matches("theme").count(), 1, "{out}");
        // The key is missing from the section that follows the array: it is added to that section.
        let text = "[general]\nx = [\n  [1],\n  [2]\n]\n\n[other]\ny = 1\n";
        let out = checked_theme(text).unwrap();
        assert_eq!(theme_of(&out), "ice");
        assert_eq!(out.matches("theme").count(), 1, "{out}");
        assert!(out.find("theme").unwrap() < out.find("[other]").unwrap(), "{out}");
        // An array of strings whose element line starts with `[`, and a header-looking line after it.
        let text = "[general]\ntheme = \"amber\"\nnotes = [\n  \"[a]\",\n  [\"b\"],\n]\n[other]\ny = 1\n";
        let out = checked_theme(text).unwrap();
        assert_eq!(theme_of(&out), "ice");
        assert_eq!(out.matches("theme").count(), 1, "{out}");
        // The replaced value is itself a nested array.
        let text = "[general]\ntheme = [\n  [1],\n]\n[other]\ny = 1\n";
        let out = checked_theme(text).unwrap();
        assert_eq!(theme_of(&out), "ice");
        assert!(!out.contains("[1]"), "{out}");
    }

    /// The check refuses a result that does not hold the value, whatever the reason.
    #[test]
    fn set_value_checked_refuses_unparsable_values() {
        let text = "[general]\ntheme = \"amber\"\n";
        assert!(set_value_checked(text, "general", "theme", "\"unterminated").is_err());
        assert!(set_value_checked(text, "general", "theme", "").is_err());
        // The file did not parse before: nothing sensible can be written.
        assert!(checked_theme("[general\ntheme = 1\n").is_err());
    }

    /// A CRLF file stays CRLF through both rewrites.
    #[test]
    fn set_value_and_launchers_keep_crlf() {
        let text = "[general]\r\ntheme = \"amber\"\r\n\r\n[terminal]\r\nscrollback = 100\r\n";
        let out = checked_theme(text).unwrap();
        assert!(!out.replace("\r\n", "").contains('\n'), "{out:?}");
        let out = set_launchers_checked(&out, &default_launchers()).unwrap();
        assert!(!out.replace("\r\n", "").contains('\n'), "{out:?}");
        let lf = checked_theme("[general]\ntheme = \"amber\"\n").unwrap();
        assert!(!lf.contains('\r'));
    }

    /// `[[ launchers ]]` (spaced) is replaced like `[[launchers]]`, not kept and written a second time.
    #[test]
    fn set_launchers_replaces_spaced_headers() {
        let text = "[general]\ntheme = \"amber\"\n\n[[ launchers ]]\nkey = \"x\"\nname = \"OldX\"\ncommand = \"oldx\"\n\n[[launchers]] # c\nkey = \"y\"\nname = \"OldY\"\ncommand = \"oldy\"\n";
        let mut list = default_launchers();
        list.truncate(2);
        let out = set_launchers_checked(text, &list).unwrap();
        let doc: toml::Table = out.parse().unwrap();
        assert_eq!(doc["launchers"].as_array().unwrap().len(), 2, "{out}");
        assert!(!out.contains("OldX") && !out.contains("OldY"), "{out}");
        assert_eq!(theme_of(&out), "amber");
    }

    /// An empty list leaves no launcher block; the check accepts it.
    #[test]
    fn set_launchers_checked_accepts_an_empty_list() {
        let out = set_launchers_checked("[general]\ntheme = \"amber\"\n", &[]).unwrap();
        assert!(!out.contains("launchers"), "{out}");
    }

    /// A multi-line array value is replaced as a whole: no orphan continuation lines stay behind.
    #[test]
    fn set_value_replaces_multiline_arrays() {
        let text = "[projects]
roots = [
  \"~/a\",   # first ] tricky
  \"~/b]\",
]  # tail
max_depth = 3

[general]
theme = \"ice\"
";
        let out = set_value(text, "projects", "roots", "[\"~/x\"]");
        assert_eq!(out.matches("~/a").count(), 0, "{out}");
        assert!(out.contains("roots = [\"~/x\"]") && out.contains("max_depth = 3"), "{out}");
        assert_eq!(parse(&out).map(|c| c.projects.max_depth), Ok(3), "{out}");
        assert_eq!(strip_value("roots = [\"a=b\"]"), " [\"a=b\"]");
    }

    /// A CRLF file stays CRLF, and a comment titling the next table stays with that table.
    #[test]
    fn set_binding_keeps_line_endings_and_next_section_comment() {
        let crlf = "[keys.prefix_bindings]\r\n\"v\" = \"zoom\"\r\n\r\n[terminal]\r\n";
        let out = set_binding(crlf, "keys.prefix_bindings", "%", "help").unwrap();
        assert_eq!(out.matches('\n').count(), out.matches("\r\n").count(), "{out:?}");
        assert!(out.contains("\"%\" = \"help\"\r\n\r\n[terminal]"), "{out:?}");
        let text = "[keys.prefix_bindings]\n\"v\" = \"zoom\"\n# --- terminal ---\n[terminal]\n";
        let out = set_binding(text, "keys.prefix_bindings", "%", "help").unwrap();
        assert!(out.contains("\"%\" = \"help\"\n# --- terminal ---\n[terminal]"), "{out}");
    }

    #[test]
    fn set_binding_writes_into_its_table_and_keeps_the_rest() {
        let text = "[keys]\nprefix = \"ctrl+a\"   # the prefix\n\n[keys.prefix_bindings]\n# \"%\" = \"zoom\"\n\"v\" = \"split_right\"  # old\n\n[terminal]\nscrollback = 5000\n";
        // A chord with a line is rewritten in place, its comment kept.
        let out = set_binding(text, "keys.prefix_bindings", "v", "none").unwrap();
        assert!(out.contains("\"v\" = \"none\"  # old\n"), "{out}");
        assert!(out.contains("prefix = \"ctrl+a\"   # the prefix\n"), "{out}");
        assert!(out.contains("# \"%\" = \"zoom\"\n"), "a commented example stays: {out}");
        assert!(out.contains("scrollback = 5000\n"), "{out}");
        // A new chord goes to the end of its table, before the blank line that separates the next one.
        let out = set_binding(&out, "keys.prefix_bindings", "%", "split_right").unwrap();
        assert!(out.contains("\"v\" = \"none\"  # old\n\"%\" = \"split_right\"\n\n[terminal]"), "{out}");
        // Another spelling of a line's chord ("Ctrl+A" for "ctrl+a") replaces that line.
        let with_line = "[keys.prefix_bindings]\n\"ctrl+a\" = \"zoom\"\n";
        let out2 = set_binding(with_line, "keys.prefix_bindings", "Ctrl+A", "help").unwrap();
        assert_eq!(out2, "[keys.prefix_bindings]\n\"Ctrl+A\" = \"help\"\n", "{out2}");
        // A missing table is created at the end of the file.
        let out = set_binding("[general]\ntheme = \"amber\"\n", "keys.direct_bindings", "alt+t", "new_tab").unwrap();
        assert_eq!(out, "[general]\ntheme = \"amber\"\n\n[keys.direct_bindings]\n\"alt+t\" = \"new_tab\"\n");
        // Keys that TOML would read as syntax are quoted properly and read back.
        let out = set_binding("", "keys.prefix_bindings", "=", "zoom").unwrap();
        let out = set_binding(&out, "keys.prefix_bindings", "\"", "help").unwrap();
        let parsed = parse(&out).expect("valid config");
        assert_eq!(parsed.keys.prefix_bindings.get("="), Some(&"zoom".to_string()));
        assert_eq!(parsed.keys.prefix_bindings.get("\""), Some(&"help".to_string()));
        // Writing the value a line already has changes nothing.
        assert_eq!(set_binding(text, "keys.prefix_bindings", "v", "split_right").unwrap(), text);
    }

    #[test]
    fn remove_binding_restores_the_default_line_away() {
        let text = "[keys.direct_bindings]\n\"alt+t\" = \"zoom\"\n\"alt+x\" = \"none\"\n\n[ai]\nenabled = true\n";
        let out = remove_binding(text, "keys.direct_bindings", "alt+t").unwrap();
        assert_eq!(out, "[keys.direct_bindings]\n\"alt+x\" = \"none\"\n\n[ai]\nenabled = true\n");
        // Nothing to remove: the text is returned as it was (line endings included).
        let crlf = "[keys.direct_bindings]\r\n\"alt+x\" = \"none\"\r\n";
        assert_eq!(remove_binding(crlf, "keys.direct_bindings", "alt+t").unwrap(), crlf);
        assert_eq!(remove_binding(crlf, "keys.prefix_bindings", "alt+t").unwrap(), crlf);
    }

    #[test]
    fn binding_edits_accept_spaced_headers_and_refuse_other_forms() {
        // Whitespace around the brackets and the dots names the same table.
        let spaced = "[ keys . prefix_bindings ]\n\"v\" = \"zoom\"\n";
        assert_eq!(
            set_binding(spaced, "keys.prefix_bindings", "v", "none").unwrap(),
            "[ keys . prefix_bindings ]\n\"v\" = \"none\"\n"
        );
        // An inline table or dotted keys already hold the table: a second header would duplicate it.
        let inline = "[keys]\nprefix_bindings = { v = \"zoom\" }\n";
        assert!(set_binding(inline, "keys.prefix_bindings", "x", "zoom").is_err());
        let dotted = "[keys]\nprefix_bindings.\"v\" = \"zoom\"\n";
        assert!(remove_binding(dotted, "keys.prefix_bindings", "v").is_err());
        let root_dotted = "keys.direct_bindings.\"alt+t\" = \"zoom\"\n";
        assert!(set_binding(root_dotted, "keys.direct_bindings", "alt+x", "zoom").is_err());
        // An edit that leaves an invalid config is not returned: `keys` is an inline table here.
        let inline_keys = "keys = { prefix = \"ctrl+a\" }\n";
        assert!(set_binding(inline_keys, "keys.prefix_bindings", "v", "zoom").is_err());
        // A file that does not parse is refused too.
        assert!(set_binding("[keys\n", "keys.prefix_bindings", "v", "zoom").is_err());
    }

    /// A misspelled key is reported with the line it is on.
    #[test]
    fn misspelled_key_is_reported_with_its_line() {
        let text = "[general]\ntheme = \"ice\"\n\n[terminal]\nshell = \"\"\nscrolback = 10000\n";
        assert_eq!(unknown_keys(text), vec![UnknownKey { path: "terminal.scrolback".into(), line: Some(6) }]);
    }

    /// The same key name in two tables is found in the table it is written in.
    #[test]
    fn same_key_name_in_two_tables_gets_its_own_line() {
        let found = unknown_keys("[general]\nscrolback = 1\n[terminal]\nscrolback = 2\n");
        assert_eq!(
            found,
            vec![
                UnknownKey { path: "general.scrolback".into(), line: Some(2) },
                UnknownKey { path: "terminal.scrolback".into(), line: Some(4) },
            ]
        );
    }

    /// A misspelled section is reported at its header line.
    #[test]
    fn misspelled_section_is_reported_at_its_header() {
        let found = unknown_keys("[general]\ntheme = \"ice\"\n\n[termnal]\nshell = \"\"\n");
        assert_eq!(found, vec![UnknownKey { path: "termnal".into(), line: Some(4) }]);
    }

    /// A table the structs do not have inside a known section is reported at its own header.
    #[test]
    fn unknown_table_inside_a_section_is_reported_at_its_header() {
        let found = unknown_keys("[terminal]\nshell = \"\"\n\n[terminal.foo]\nx = 1\n");
        assert_eq!(found, vec![UnknownKey { path: "terminal.foo".into(), line: Some(4) }]);
    }

    /// An unknown key inside a `[[launchers]]` block: the index counts the blocks from 0.
    #[test]
    fn unknown_key_inside_a_launcher_block() {
        let text = "[[launchers]]\nkey = \"c\"\nname = \"claude\"\ncommand = \"claude\"\n\n\
                    [[launchers]]\nkey = \"x\"\nname = \"codex\"\ncomand = \"codex\"\ncommand = \"codex\"\n";
        assert_eq!(unknown_keys(text), vec![UnknownKey { path: "launchers[1].comand".into(), line: Some(9) }]);
    }

    /// A value spread over lines still gives its key's line (the key line is not one TOML line).
    #[test]
    fn key_with_a_multi_line_value_gets_its_line() {
        let text = "[terminal]\nshell = \"\"\nscrolback = \"\"\"\nten thousand\n\"\"\"\n";
        assert_eq!(unknown_keys(text), vec![UnknownKey { path: "terminal.scrolback".into(), line: Some(3) }]);
        let text = "[terminal]\nshell = \"\"\nscrolback = [\n  1,\n  2,\n]\n";
        assert_eq!(unknown_keys(text), vec![UnknownKey { path: "terminal.scrolback".into(), line: Some(3) }]);
    }

    /// A dotted key written at the top of the file is found by its whole dotted name.
    #[test]
    fn dotted_top_level_key_gets_its_line() {
        assert_eq!(
            unknown_keys("terminal.scrolback = 1\n"),
            vec![UnknownKey { path: "terminal.scrolback".into(), line: Some(1) }]
        );
    }

    /// A key inside an inline array of tables has no line of its own: the line that holds the array is given.
    #[test]
    fn key_inside_an_inline_array_gets_the_holding_line() {
        let text = "\nlaunchers = [{ key = \"c\", name = \"x\", command = \"y\", comand = \"z\" }]\n";
        assert_eq!(unknown_keys(text), vec![UnknownKey { path: "launchers[0].comand".into(), line: Some(2) }]);
    }

    /// `load` fills `unknown` for a file that parses, and leaves it empty for a file that does not.
    #[test]
    fn load_fills_unknown_keys_only_for_a_file_that_parses() {
        let dir = std::env::temp_dir().join(format!("noble-cfg-unknown-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        std::fs::write(&path, "[terminal]\nscrolback = 1\n").unwrap();
        let loaded = load(&path);
        assert!(loaded.error.is_none());
        assert_eq!(loaded.unknown, vec![UnknownKey { path: "terminal.scrolback".into(), line: Some(2) }]);
        std::fs::write(&path, "[terminal\nscrolback = 1\n").unwrap();
        let loaded = load(&path);
        assert!(loaded.error.is_some());
        assert!(loaded.unknown.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The free-form binding maps take any key, so nothing in them is reported.
    #[test]
    fn binding_maps_never_report_keys() {
        let text = "[keys.prefix_bindings]\n\"x\" = \"split_v\"\n\"typo\" = \"nope\"\n\n\
                    [keys.direct_bindings]\n\"ctrl+q\" = \"quit\"\n";
        assert!(unknown_keys(text).is_empty());
    }

    /// `[island]` was removed: it is ignored without a warning, and so is a key with that name at the top.
    #[test]
    fn retired_island_section_is_ignored() {
        assert!(unknown_keys("[island]\nenabled = true\nx = 1\n").is_empty());
        assert!(unknown_keys("island = 1\n").is_empty());
    }

    /// The template NOBLE writes has nothing to warn about.
    #[test]
    fn default_template_has_no_unknown_keys() {
        assert!(unknown_keys(DEFAULT_CONFIG).is_empty());
    }

    /// A file that does not read gives no unknown keys: the parse error is the report.
    #[test]
    fn a_file_that_does_not_read_reports_no_extra_keys() {
        assert!(unknown_keys("[terminal\nscrolback = 1\n").is_empty());
        // A wrong value type stops the read after the typo, so the typo is not reported on its own.
        let text = "[terminal]\nscrolback = 1\nscrollback = \"ten\"\n";
        assert!(parse(text).is_err());
        assert!(unknown_keys(text).is_empty());
    }

    /// The warning names the keys and their lines, then stops after three with an ellipsis.
    #[test]
    fn warning_names_the_keys_and_caps_the_list() {
        assert_eq!(unknown_keys_warning(&[]), None);
        let one = [UnknownKey { path: "terminal.scrolback".into(), line: Some(12) }];
        assert_eq!(
            unknown_keys_warning(&one),
            Some(("config: unknown key terminal.scrolback (line 12)".into(), Some(12)))
        );
        let three = [
            UnknownKey { path: "terminal.scrolback".into(), line: Some(12) },
            UnknownKey { path: "termnal".into(), line: None },
            UnknownKey { path: "launchers[1].comand".into(), line: Some(40) },
        ];
        assert_eq!(
            unknown_keys_warning(&three),
            Some((
                "config: 3 unknown keys: terminal.scrolback (line 12), termnal, launchers[1].comand (line 40)".into(),
                Some(12)
            ))
        );
        let mut four = three.to_vec();
        four.push(UnknownKey { path: "ai.x".into(), line: Some(50) });
        let (text, line) = unknown_keys_warning(&four).expect("a warning");
        assert_eq!(
            text,
            "config: 4 unknown keys: terminal.scrolback (line 12), termnal, launchers[1].comand (line 40), …"
        );
        assert_eq!(line, Some(12));
    }

    #[test]
    fn set_value_keeps_comments() {
        let out = set_value(DEFAULT_CONFIG, "general", "theme", "\"synth\"");
        assert!(out.contains("theme = \"synth\""));
        assert!(out.contains("# pickable from the Settings tab"));
        assert_eq!(parse(&out).unwrap().general.theme, "synth");
        let added = set_value("[general]\nclock_24h = true\n\n[ai]\n", "general", "theme", "\"ice\"");
        assert_eq!(parse(&added).unwrap().general.theme, "ice");
        let created = set_value("", "general", "theme", "\"ice\"");
        assert_eq!(parse(&created).unwrap().general.theme, "ice");
    }
}
