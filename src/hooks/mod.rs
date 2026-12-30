//! Agent hooks. An agent's hooks run `noble hook <event> [--agent <id>]`, which writes the pane's state to a small
//! file in the data folder; an open NOBLE reads those files and shows the session's real state (working, waiting
//! for you, finished, failed). Each agent has a module (`claude`) that knows where its hooks are configured and how
//! they are installed; this module holds what they share: the record files, the `noble hook` command and its shape.
//! Hooks are added to an agent's settings only when the user turns them on in Settings; the settings file is backed
//! up the first time.

pub mod antigravity;
pub mod claude;
pub mod codex;
pub mod copilot;
pub mod cursor;
pub mod opencode;
pub mod resume;

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::term::layout::PaneId;

/// The agents NOBLE reads hook records from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Agent {
    Claude,
    Codex,
    Copilot,
    OpenCode,
    Antigravity,
    Cursor,
}

impl Agent {
    /// Every agent, in the order Settings lists them.
    pub const ALL: [Agent; 6] =
        [Agent::Claude, Agent::Codex, Agent::Copilot, Agent::OpenCode, Agent::Antigravity, Agent::Cursor];

    /// The id of `noble hook --agent <id>`, the record's `agent` field and the pane's agent name (the same
    /// names `ai::agent_kind` gives the agent's command).
    pub fn id(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
            Agent::Copilot => "copilot",
            Agent::OpenCode => "opencode",
            Agent::Antigravity => "antigravity",
            Agent::Cursor => "cursor",
        }
    }

    /// The agent's name as its product writes it.
    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "Claude Code",
            Agent::Codex => "Codex",
            Agent::Copilot => "GitHub Copilot",
            Agent::OpenCode => "OpenCode",
            Agent::Antigravity => "Antigravity CLI",
            Agent::Cursor => "Cursor CLI",
        }
    }

    /// The agent with this id; `None` for an unknown one.
    pub fn from_id(id: &str) -> Option<Agent> {
        Agent::ALL.into_iter().find(|a| a.id() == id)
    }
}

/// The environment variables that move an agent's settings folder. `from_process` reads them for the running
/// app; `noble doctor` gets them through its `Scope`, so its tests never read the real environment.
#[derive(Clone, Debug, Default)]
pub struct HookEnv {
    pub claude_config_dir: Option<OsString>,
    pub codex_home: Option<OsString>,
    pub copilot_home: Option<OsString>,
    pub xdg_config_home: Option<OsString>,
}

impl HookEnv {
    pub fn from_process() -> HookEnv {
        HookEnv {
            claude_config_dir: std::env::var_os("CLAUDE_CONFIG_DIR"),
            codex_home: std::env::var_os("CODEX_HOME"),
            copilot_home: std::env::var_os("COPILOT_HOME"),
            xdg_config_home: std::env::var_os("XDG_CONFIG_HOME"),
        }
    }
}

/// Where each agent keeps its hooks and how they are written. The agent modules do the work.
impl Agent {
    /// The agent's hook settings file (OpenCode's is its plugin file); `None` when `ai::isolated` is set or there
    /// is no home folder.
    pub fn settings_path(self) -> Option<PathBuf> {
        match self {
            Agent::Claude => claude::settings_path(),
            Agent::Codex => codex::settings_path(),
            Agent::Copilot => copilot::settings_path(),
            Agent::OpenCode => opencode::settings_path(),
            Agent::Antigravity => antigravity::settings_path(),
            Agent::Cursor => cursor::settings_path(),
        }
    }

    /// The settings file for a given home folder and environment (the isolation check is left to the caller).
    pub fn settings_path_in(self, env: &HookEnv, home: Option<PathBuf>) -> Option<PathBuf> {
        match self {
            Agent::Claude => claude::settings_file(false, env.claude_config_dir.as_deref(), home),
            Agent::Codex => codex::settings_file(false, env.codex_home.as_deref(), home),
            Agent::Copilot => copilot::settings_file(false, env.copilot_home.as_deref(), home),
            Agent::OpenCode => opencode::settings_file(false, env.xdg_config_home.as_deref(), home),
            Agent::Antigravity => antigravity::settings_file(false, home),
            Agent::Cursor => cursor::settings_file(false, home),
        }
    }

    /// Whether the agent's command is on PATH, which is how NOBLE tells the agent is installed here. Antigravity's
    /// command is `agy` (its id is not a program name, and `antigravity` is the desktop IDE), and the Windows
    /// installer may leave `agy` out of PATH (see `ai::providers::agy_program`). Cursor's command is `cursor-agent`:
    /// `cursor` is the Cursor IDE's own launcher, so the id would find the wrong program (see `cursor::program`).
    pub fn on_path(self) -> bool {
        match self {
            Agent::Antigravity => crate::ai::providers::agy_program().is_some(),
            Agent::Cursor => cursor::program().is_some(),
            _ => crate::util::which(self.id()).is_some(),
        }
    }

    /// Whether every hook is installed in `path`; a file that cannot be read or parsed is an error.
    pub fn installed_state(self, path: &Path) -> Result<bool, String> {
        match self {
            Agent::Claude => claude::installed_state(path),
            Agent::Codex => codex::installed_state(path),
            Agent::Copilot => copilot::installed_state(path),
            Agent::OpenCode => opencode::installed_state(path),
            Agent::Antigravity => antigravity::installed_state(path),
            Agent::Cursor => cursor::installed_state(path),
        }
    }

    /// Adds the missing hooks to `path`; each runs `<base> hook <arg>` (see [`command_base`]).
    pub fn install(self, path: &Path, base: &str) -> Result<(), String> {
        match self {
            Agent::Claude => claude::install(path, base),
            Agent::Codex => codex::install(path, base),
            Agent::Copilot => copilot::install(path, base),
            Agent::OpenCode => opencode::install(path, base),
            Agent::Antigravity => antigravity::install(path, base),
            Agent::Cursor => cursor::install(path, base),
        }
    }

    /// Removes NOBLE's hooks from `path` and nothing else.
    pub fn uninstall(self, path: &Path) -> Result<(), String> {
        match self {
            Agent::Claude => claude::uninstall(path),
            Agent::Codex => codex::uninstall(path),
            Agent::Copilot => copilot::uninstall(path),
            Agent::OpenCode => opencode::uninstall(path),
            Agent::Antigravity => antigravity::uninstall(path),
            Agent::Cursor => cursor::uninstall(path),
        }
    }

    /// Gives the hooks of an older NOBLE the events added since (with the same command) and drops the events it
    /// no longer uses; does nothing when no NOBLE hook is installed.
    pub fn upgrade(self, path: &Path) -> Result<(), String> {
        match self {
            Agent::Claude => claude::upgrade(path),
            Agent::Codex => codex::upgrade(path),
            Agent::Copilot => copilot::upgrade(path),
            Agent::OpenCode => opencode::upgrade(path),
            Agent::Antigravity => antigravity::upgrade(path),
            Agent::Cursor => cursor::upgrade(path),
        }
    }
}

/// Startup: every agent whose hooks are installed gets the events added since (see [`Agent::upgrade`]).
pub fn upgrade_installed() {
    for agent in Agent::ALL {
        if let Some(path) = agent.settings_path() {
            let _ = agent.upgrade(&path);
        }
    }
}

// The `noble hook` arguments. Every agent maps its own event names to these (see each agent module's table).

pub const PROMPT: &str = "prompt";
pub const STOP: &str = "stop";
/// The agent's turn ended with an error (Claude's `StopFailure`): the session is not working any more.
pub const STOP_FAILURE: &str = "stop-failure";
pub const NOTIFICATION: &str = "notification";
/// The agent asks for permission to run a tool, before its dialog is shown.
pub const PERMISSION_REQUEST: &str = "permission-request";
pub const SESSION_START: &str = "session-start";
/// The session is over (the agent exited, or `/clear` right before a new `session-start`).
pub const SESSION_END: &str = "session-end";
/// A subagent started / finished. Claude's `Stop` fires when the main answer ends, even while background
/// subagents keep working, so NOBLE counts the running ones: each has a marker file next to the pane's record
/// (`<instance>-<pane>.<agent_id>.sub`).
pub const SUBAGENT_START: &str = "subagent-start";
pub const SUBAGENT_STOP: &str = "subagent-stop";
/// The agent ran a tool (a shell command, an edit, any other tool call) in the middle of a turn: it is working.
pub const TOOL_USE: &str = "tool-use";

/// Every argument `noble hook` takes; a hook command with any other one is not NOBLE's.
pub const HOOK_ARGS: [&str; 10] = [
    PROMPT,
    STOP,
    STOP_FAILURE,
    NOTIFICATION,
    PERMISSION_REQUEST,
    SESSION_START,
    SESSION_END,
    SUBAGENT_START,
    SUBAGENT_STOP,
    TOOL_USE,
];

/// A subagent marker older than this no longer counts, in case the agent never reported the end (a crash, a
/// killed process), so a session cannot stay "working" forever.
const SUBAGENT_MAX_AGE_SECS: u64 = 3 * 3600;

/// The shared marker used to recognize our hook commands.
const MARKER: &str = " hook ";

/// The last event for a pane.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HookRecord {
    /// The `noble hook` argument (one of the constants above).
    pub event: String,
    #[serde(default)]
    pub message: Option<String>,
    pub ts: i64,
    /// The agent that wrote the record. A record without one (written before other agents had hooks) is Claude's.
    #[serde(default)]
    pub agent: Option<Agent>,
    /// The agent's session id from the payload (see [`resume::session_id`]), kept so the pane can pick the
    /// conversation up again. Records written before it existed have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// Subagents of the session still running (counted from the marker files, not stored).
    #[serde(skip)]
    pub subagents: usize,
}

impl HookRecord {
    /// The agent this record belongs to.
    pub fn agent(&self) -> Agent {
        self.agent.unwrap_or(Agent::Claude)
    }
}

/// The folder of the record files (`<instance>-<pane>.json` and the subagent markers).
pub fn agents_dir(data: &Path) -> PathBuf {
    data.join("agents")
}

/// Base of the hook command: `noble` from PATH if present, else the running file's path as one word for the shell
/// that runs hooks (see [`quote_for_shell`]; the path is `program_path`).
pub fn command_base() -> String {
    if crate::util::which("noble").is_some() {
        return "noble".into();
    }
    match std::env::current_exe() {
        Ok(p) => quote_for_shell(&program_path(&p)),
        Err(_) => "noble".into(),
    }
}

/// The executable's path as the hook command names it. On Windows the folder gets its 8.3 short name when the volume
/// has one (it has no spaces, so the path needs no quotes). The file keeps its own name, which `noble_base` reads:
/// a short name would turn `noble-dev.exe` into `NOBLE-~1.EXE`. Unix: the path itself.
fn program_path(exe: &Path) -> String {
    match (exe.parent(), exe.file_name()) {
        (Some(dir), Some(name)) => {
            short_path(dir).unwrap_or_else(|| dir.to_path_buf()).join(name).display().to_string()
        }
        _ => exe.display().to_string(),
    }
}

/// The 8.3 short name of an existing path (`GetShortPathNameW`). `None` when the lookup fails. A volume with no short
/// names (they can be turned off) gets the long name back from the call, which is then used as it is.
#[cfg(windows)]
fn short_path(path: &Path) -> Option<PathBuf> {
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use windows_sys::Win32::Storage::FileSystem::GetShortPathNameW;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let mut buf = vec![0u16; 32_768];
    // SAFETY: `wide` is NUL-terminated, and `buf` holds the `buf.len()` UTF-16 units the call is told it has.
    let len = unsafe { GetShortPathNameW(wide.as_ptr(), buf.as_mut_ptr(), buf.len() as u32) } as usize;
    // 0 is a failure; a length at or past the buffer size means the buffer was too small.
    (len > 0 && len < buf.len()).then(|| PathBuf::from(OsString::from_wide(&buf[..len])))
}

/// Unix has no 8.3 names: the path is used as it is (Windows: see the function above).
#[cfg(not(windows))]
fn short_path(_path: &Path) -> Option<PathBuf> {
    None
}

/// `text` as one word for the shell an agent runs hook commands with. Unix (`sh`): single quotes, so nothing in the
/// path expands (`$`, backticks, `\`); a `'` is closed, escaped and reopened. Windows: see `windows_word`.
pub fn quote_for_shell(text: &str) -> String {
    if cfg!(windows) {
        // Windows: a plain path runs unquoted in Git Bash, cmd.exe and PowerShell alike; any other is double-quoted.
        windows_word(text)
    } else {
        // Unix: single quotes, where nothing expands (Windows: see `windows_word`).
        format!("'{}'", text.replace('\'', r"'\''"))
    }
}

/// The Windows form of [`quote_for_shell`], a plain function so every platform's tests can check it. Forward slashes,
/// since a backslash is an escape in bash and PowerShell reads a quoted string as a value. A path of letters, digits
/// and `_ - . : / ~` (no space, no shell syntax) is written as it is, which bash, cmd.exe and PowerShell all run. Any
/// other is double-quoted: bash and cmd.exe run that, PowerShell needs the `&` call operator in front (Copilot's
/// `powershell` entries add it).
fn windows_word(text: &str) -> String {
    let slashed = text.replace('\\', "/");
    let plain = !slashed.is_empty() && slashed.chars().all(|c| c.is_ascii_alphanumeric() || "_-.:/~".contains(c));
    if plain { slashed } else { format!("\"{slashed}\"") }
}

/// Is `command` NOBLE's own hook command (see [`noble_base`])?
pub(crate) fn is_noble_command(command: &str) -> bool {
    noble_base(command).is_some()
}

/// The base of NOBLE's hook command `<base> hook <arg> [--agent <id>]` (the `--agent` part is left out for
/// Claude): `<arg>` is one of [`HOOK_ARGS`] and `<base>` is `noble`, `noble-dev` or a (possibly quoted) path to a
/// `noble` executable or wrapper script (`noble.exe`, `.cmd`, `.bat`, `.ps1`). `None` for any other command.
pub(crate) fn noble_base(command: &str) -> Option<String> {
    // The last " hook " is ours: the executable's path may contain one too (`/opt/my hook tools/noble`).
    let (base, rest) = command.rsplit_once(MARKER)?;
    let mut words = rest.split_whitespace();
    if !HOOK_ARGS.contains(&words.next()?) {
        return None;
    }
    let tail: Vec<&str> = words.collect();
    let tail_ok = match tail.as_slice() {
        [] => true,
        ["--agent", id] => Agent::from_id(id).is_some(),
        _ => false,
    };
    if !tail_ok {
        return None;
    }
    let base = base.trim();
    // The program is one word: a quoted path (spaces allowed) or an unquoted one without whitespace, after
    // PowerShell's call operator when there is one. `python /opt/noble hook stop` runs another program.
    let program = base.strip_prefix("& ").unwrap_or(base).trim_start();
    let quote = program.chars().next().filter(|c| matches!(c, '"' | '\''));
    let one_word = match quote {
        Some(q) => program.len() > 1 && program.ends_with(q),
        None => !program.is_empty() && !program.contains(char::is_whitespace),
    };
    if !one_word {
        return None;
    }
    let name = program.trim_matches(['"', '\'']);
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name).to_lowercase();
    // `noble.exe` is the binary; `.cmd`, `.bat` and `.ps1` are the wrappers some installs put on PATH instead.
    let stem = [".exe", ".cmd", ".bat", ".ps1"].iter().find_map(|ext| file.strip_suffix(ext)).unwrap_or(&file);
    (stem == "noble" || stem == "noble-dev").then(|| base.to_string())
}

/// Is this one hook (`{"type": "command", "command": …}`) NOBLE's?
fn is_noble_command_hook(hook: &Value) -> bool {
    hook.get("command").and_then(Value::as_str).is_some_and(is_noble_command)
}

/// Does this matcher group hold one of NOBLE's hooks?
fn is_noble_hook(entry: &Value) -> bool {
    entry.get("hooks").and_then(Value::as_array).is_some_and(|hooks| hooks.iter().any(is_noble_command_hook))
}

/// A file of matcher groups (`{"hooks": {"<Event>": [{"hooks": [{"type": "command", "command": …}]}]}}`), as
/// Claude's `settings.json` and Codex's `hooks.json` are. `events` pairs each native event name with its hook
/// argument. Is every event installed with one of NOBLE's hooks?
pub(crate) fn groups_installed(path: &Path, events: &[(&str, &str)]) -> Result<bool, String> {
    let v = read_settings(path)?;
    Ok(events.iter().all(|(event, _)| {
        v.pointer(&format!("/hooks/{event}")).and_then(Value::as_array).is_some_and(|l| l.iter().any(is_noble_hook))
    }))
}

/// Adds NOBLE's hook for every event that lacks one; `hook` builds the hook object from the native event and its
/// argument. Other settings, the user's own hooks and groups that hold them are kept.
pub(crate) fn groups_install(
    path: &Path,
    events: &[(&str, &str)],
    hook: impl Fn(&str, &str) -> Value,
) -> Result<(), String> {
    let mut v = read_settings(path)?;
    let root = v.as_object_mut().ok_or("the file is not a JSON object")?;
    let hooks = root.entry("hooks").or_insert_with(|| json!({}));
    let hooks = hooks.as_object_mut().ok_or("\"hooks\" is not an object")?;
    for &(event, arg) in events {
        let list = hooks.entry(event).or_insert_with(|| json!([]));
        let list = list.as_array_mut().ok_or(format!("hooks.{event} is not a list"))?;
        if !list.iter().any(is_noble_hook) {
            list.push(json!({ "hooks": [ hook(event, arg) ] }));
        }
    }
    write_settings(path, &v)
}

/// Removes NOBLE's hooks from a file of matcher groups and writes it back when it has a `hooks` object. A group
/// that also holds the user's own hook keeps it: only NOBLE's entry leaves it, and the group goes when nothing
/// is left in it. Lists emptied this way are removed, and so is `hooks` when nothing is left in it.
pub(crate) fn groups_uninstall(path: &Path, events: &[(&str, &str)]) -> Result<(), String> {
    let mut v = read_settings(path)?;
    let Some(hooks) = v.get_mut("hooks").and_then(Value::as_object_mut) else { return Ok(()) };
    let mut changed = false;
    for (event, _) in events {
        if let Some(list) = hooks.get_mut(*event).and_then(Value::as_array_mut) {
            let before = list.len();
            list.retain_mut(|group| {
                if !is_noble_hook(group) {
                    return true;
                }
                match group.get_mut("hooks").and_then(Value::as_array_mut) {
                    Some(inner) => {
                        let len = inner.len();
                        inner.retain(|h| !is_noble_command_hook(h));
                        changed |= inner.len() != len;
                        !inner.is_empty()
                    }
                    None => true,
                }
            });
            changed |= list.len() != before;
            if list.is_empty() && list.len() != before {
                hooks.remove(*event);
            }
        }
    }
    // Nothing of NOBLE's was there: the user's file is left as it is (not reformatted, no backup taken).
    if !changed {
        return Ok(());
    }
    if hooks.is_empty()
        && let Some(root) = v.as_object_mut()
    {
        root.remove("hooks");
    }
    write_settings(path, &v)
}

/// The base of the first NOBLE hook in a file of matcher groups (`None` when there is none): an upgrade reuses it.
pub(crate) fn groups_base(path: &Path, events: &[(&str, &str)]) -> Result<Option<String>, String> {
    let v = read_settings(path)?;
    Ok(events.iter().find_map(|(event, _)| {
        let list = v.pointer(&format!("/hooks/{event}"))?.as_array()?;
        let entry = list.iter().find(|e| is_noble_hook(e))?;
        entry.pointer("/hooks")?.as_array()?.iter().find_map(|h| noble_base(h.get("command")?.as_str()?))
    }))
}

/// The message of an agent whose payload has no special fields: its `message`, cut to 120 characters.
pub(crate) fn plain_message(input: &Value) -> Option<Option<String>> {
    Some(field(input, "message").filter(|m| !m.is_empty()).map(|m| crate::util::truncate(m, 120)))
}

/// The JSON of a settings file. Agents read their files as JSONC too, and people edit them by hand, so comments and
/// trailing commas are accepted (a strict parse comes first, which leaves a plain file untouched). A file that was
/// JSONC is written back as plain JSON (`write_settings`), after its backup.
fn parse_json(text: &str) -> Result<Value, serde_json::Error> {
    let text = crate::util::strip_bom(text);
    serde_json::from_str(text).or_else(|e| serde_json::from_str(&crate::util::strip_jsonc(text)).map_err(|_| e))
}

/// Reads a JSON settings file of an agent; a missing or empty file is an empty object.
fn read_settings(path: &Path) -> Result<Value, String> {
    match std::fs::read_to_string(path) {
        Ok(text) if crate::util::strip_bom(&text).trim().is_empty() => Ok(json!({})),
        Ok(text) => parse_json(&text).map_err(|e| format!("cannot parse {}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(json!({})),
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

/// Writes a JSON settings file, keeping a backup (`<name>.json.noble-bak`) of the file as it was first.
fn write_settings(path: &Path, value: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    // The backup keeps the file as it was before NOBLE first touched it; later writes must not
    // overwrite it with an already edited copy. A backup that is damaged (cut short by an older build's
    // plain copy) is taken again: the file is still the original while nothing was written yet.
    // A file that did not exist yet gets an empty backup, so the next write does not copy NOBLE's own edits.
    let backup = path.with_extension("json.noble-bak");
    if !backup_is_intact(&backup) {
        let original =
            if path.is_file() { std::fs::read(path).map_err(|e| format!("backup failed: {e}"))? } else { Vec::new() };
        crate::store::write_bytes(&backup, original).map_err(|e| format!("backup failed: {e}"))?;
    }
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    // Atomic, through a symlinked file, keeping its permissions; no temp file is left on failure.
    crate::store::write_text(path, &(text + "\n")).map_err(|e| e.to_string())
}

/// Is the backup there and usable: it exists and is empty (an empty settings file was backed up) or holds
/// JSON (comments allowed). A missing backup, or one cut short by a plain copy that was interrupted, is not.
fn backup_is_intact(backup: &Path) -> bool {
    std::fs::read_to_string(backup).is_ok_and(|text| {
        // A backup of a hand-edited file holds its comments: it counts as long as it reads as JSONC.
        text.trim().is_empty() || parse_json(&text).is_ok()
    })
}

/// The `noble hook` arguments of `noble hook <event> [--agent <id>]` (`args` are the words after the event):
/// Claude without a `--agent` (hooks installed before other agents existed have none); `None` for an unknown
/// id, which records nothing.
pub fn agent_arg(args: &[String]) -> Option<Agent> {
    match args.iter().position(|a| a == "--agent") {
        None => Some(Agent::Claude),
        Some(i) => args.get(i + 1).and_then(|id| Agent::from_id(id)),
    }
}

/// A string field of a hook's JSON payload, trimmed.
fn field<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input.get(key).and_then(Value::as_str).map(str::trim)
}

/// Whether the environment shows that a hook runs under another terminal application than a NOBLE pane, so that it
/// belongs to no pane. A pane has `TERM_PROGRAM=NOBLE` and none of the outer terminal's variables
/// (`pane::is_outer_terminal_var`). Any other `TERM_PROGRAM` or such a variable means a terminal around the process:
/// `code .` run in a pane starts VS Code with NOBLE's `NOBLE_INSTANCE` and `NOBLE_PANE`, and an agent in VS Code's
/// terminal (`TERM_PROGRAM=vscode`) would otherwise report to that pane. VS Code is told by `TERM_PROGRAM` alone: a
/// pane started from VS Code's terminal keeps the `VSCODE_*` variables (`pane::is_outer_terminal_var` does not match
/// them), so they say nothing about where the hook runs.
pub fn started_in_other_terminal(vars: impl IntoIterator<Item = (OsString, OsString)>) -> bool {
    // Not a terminal: a path a user may set in a pane, tmux's own variables (tmux runs inside a pane too), and
    // `TERM_PROGRAM_VERSION`, which comes with `TERM_PROGRAM`. `tmux` is accepted as a `TERM_PROGRAM` value too, since
    // a multiplexer inside a pane may set it.
    const NOT_A_TERMINAL: [&str; 4] = ["TERMINFO", "TERM_PROGRAM_VERSION", "TMUX", "TMUX_PANE"];
    vars.into_iter().any(|(name, value)| {
        let Some(name) = name.to_str() else { return false };
        if name.eq_ignore_ascii_case("TERM_PROGRAM") {
            let value = value.to_string_lossy();
            return !value.is_empty() && value != "NOBLE" && value != "tmux";
        }
        crate::term::pane::is_outer_terminal_var(name) && !NOT_A_TERMINAL.iter().any(|n| name.eq_ignore_ascii_case(n))
    })
}

/// `noble hook <event>`: takes the message from the JSON the agent passes on stdin and writes the pane's state
/// file. Does nothing when run outside NOBLE. Errors never surface to the agent (always silent).
pub fn run_cli(agent: Agent, event: &str, stdin: &str, data: &Path, instance: Option<&str>, pane: Option<&str>) {
    let (Some(instance), Some(pane)) = (instance, pane) else { return };
    if !instance.bytes().all(|b| b.is_ascii_digit()) || !pane.bytes().all(|b| b.is_ascii_digit()) {
        return;
    }
    let dir = agents_dir(data);
    let file = dir.join(format!("{instance}-{pane}.json"));
    let input = serde_json::from_str::<Value>(stdin).unwrap_or(Value::Null);
    // OpenCode's plugin forwards its own event names with the event as JSON; they become hook arguments here, and
    // a name with no state (or one that is not forwarded) records nothing.
    let event = match agent {
        Agent::OpenCode => match opencode::hook_arg(event, &input) {
            Some(arg) => arg,
            None => return,
        },
        // Antigravity's and Cursor's Stop carry their error in the payload: an errored Stop is a failed turn.
        Agent::Antigravity => antigravity::hook_arg(event, &input),
        Agent::Cursor => cursor::hook_arg(event, &input),
        _ => event,
    };
    // The session is over (the agent exited, or `/clear` right before a new `session-start`):
    // the pane no longer runs the agent, so its record and subagent markers go.
    if event == SESSION_END {
        remove_pane_files(&dir, instance, pane);
        return;
    }
    if event == SUBAGENT_START || event == SUBAGENT_STOP {
        // Only file-name-safe characters of the id; without an id the subagent is not tracked (Copilot's payloads
        // have none that pair, so it has no subagent events).
        let id: String = field(&input, "agent_id")
            .unwrap_or("")
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
            .take(64)
            .collect();
        if id.is_empty() {
            return;
        }
        let marker = dir.join(format!("{instance}-{pane}.{id}.sub"));
        if event == SUBAGENT_START {
            let _ = crate::util::create_private_dir(&dir);
            let _ = crate::store::create_new_file(&marker, "");
        } else {
            let _ = std::fs::remove_file(marker);
        }
        return;
    }
    // OpenCode 1.x ends a failed turn with `session.error` and then `session.status` idle: the failure stays.
    if agent == Agent::OpenCode && event == STOP && failed_turn(&file, resume::session_id(agent, &input)) {
        return;
    }
    // Reminders that ask nothing of the user leave the state as it is (`None`).
    let message = match agent {
        Agent::Claude => claude::record_message(event, &input),
        Agent::Codex => codex::record_message(event, &input),
        Agent::Copilot => copilot::record_message(event, &input),
        Agent::OpenCode => opencode::record_message(event, &input),
        Agent::Antigravity => antigravity::record_message(event, &input),
        Agent::Cursor => cursor::record_message(event, &input),
    };
    let Some(message) = message else { return };
    let rec = HookRecord {
        event: event.to_string(),
        message,
        ts: crate::util::unix_now(),
        agent: Some(agent),
        session: resume::session_id(agent, &input),
        subagents: 0,
    };
    let _ = crate::util::create_private_dir(&dir);
    if let Ok(text) = serde_json::to_string(&rec) {
        // The process id is part of the name: hooks of one pane that run at the same time (parallel tool events)
        // each have a temp file of their own, so none deletes another's before its rename.
        let tmp = dir.join(format!("{instance}-{pane}.{}.tmp", std::process::id()));
        // A stale temp file (a crash, a reused process id) is replaced: the record is written as a new file each time.
        let _ = std::fs::remove_file(&tmp);
        // Windows: the reader may have the record open, so the rename is retried (`replace_file`).
        if crate::store::create_new_file(&tmp, &text).and_then(|()| crate::store::replace_file(&tmp, &file)).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

/// Whether the record in `file` is a failed turn of `session` (a record without a session id counts for any). Its
/// next prompt replaces it, so no prompt came since.
fn failed_turn(file: &Path, session: Option<String>) -> bool {
    let record = std::fs::read_to_string(file).ok().and_then(|text| serde_json::from_str::<HookRecord>(&text).ok());
    record
        .is_some_and(|r| r.event == STOP_FAILURE && (r.session.is_none() || session.is_none() || r.session == session))
}

/// What `noble hook` prints on stdout for an event, for an agent that reads a reply (Antigravity, Cursor): `None`
/// for the agents whose hooks print nothing. It is printed whether or not NOBLE runs the pane, so the reply is
/// always valid.
pub fn hook_reply(agent: Agent, arg: &str) -> Option<&'static str> {
    match agent {
        Agent::Antigravity => Some(antigravity::reply(arg)),
        Agent::Cursor => Some(cursor::reply(arg)),
        _ => None,
    }
}

/// The argument OpenCode's plugin passes to `noble hook` for the note about the other agents (`context_note`): it is
/// asked before every model request and records nothing. No settings file names it, so it is not in `HOOK_ARGS`.
pub const CONTEXT: &str = "context";

/// When an event's reply may carry the note about the other agents of the pane's tab (`context_note`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoteAt {
    /// A conversation starts (new, resumed, cleared or compacted): told whenever another agent runs in the tab.
    Start,
    /// Later in a conversation (a prompt, a model call, a tool result): told when the other agents changed since the
    /// pane was last told, and once when they are all gone or messages were turned off.
    Update,
    /// Every model request (OpenCode's system prompt, which is not kept in the conversation): the current note,
    /// nothing remembered.
    Each,
}

/// The events whose reply an agent reads as context, per agent (each verified in the agent's own documentation):
/// Claude and Codex `SessionStart` and `UserPromptSubmit` (`hookSpecificOutput.additionalContext`), Copilot
/// `sessionStart` and `userPromptSubmitted` (`additionalContext`), Cursor `sessionStart` and `postToolUse`
/// (`additional_context`; its `beforeSubmitPrompt` takes none), Antigravity `SessionStart` and `PreInvocation`
/// (`injectSteps`), and OpenCode 1.x's `experimental.chat.system.transform`, which its plugin asks with [`CONTEXT`].
fn note_at(agent: Agent, event: &str, input: &str) -> Option<NoteAt> {
    match (agent, event) {
        (Agent::OpenCode, CONTEXT) => Some(NoteAt::Each),
        (Agent::OpenCode, _) => None,
        (_, SESSION_START) => Some(NoteAt::Start),
        (Agent::Claude | Agent::Codex | Agent::Copilot | Agent::Antigravity, PROMPT) => Some(NoteAt::Update),
        (Agent::Cursor, TOOL_USE) if cursor::is_post_tool_use(input) => Some(NoteAt::Update),
        _ => None,
    }
}

/// The note `noble hook` hands an agent about the other agents of its pane's tab, so it knows `noble panes` and
/// `noble send` without being introduced (`mail::context_text`). `None` when there is nothing to say: outside NOBLE
/// (no pane ids), for an event whose reply the agent does not read as context ([`note_at`]), while the window's pane
/// list does not name this pane yet, in an agent duel's tab, or when no other agent runs in the tab.
///
/// What a pane's agent was told is `<instance>-<pane>.told` next to its record (`mail::beside_key`; deleted with the
/// record: the session ended, the agent exited, the pane closed). A conversation start always tells; a later event
/// tells only on a change (an agent opened, exited, changed or moved, a pane moved in or out of the tab), says once
/// that the others are gone (`mail::alone_text`) or that messages were turned off (`mail::off_text`, the pane list
/// was removed), and says nothing while the list cannot be read.
pub fn context_note(
    agent: Agent,
    event: &str,
    input: &str,
    data: &Path,
    instance: Option<&str>,
    pane: Option<&str>,
) -> Option<String> {
    let at = note_at(agent, event, input)?;
    let (instance, pane) = (instance?, pane?);
    if !instance.bytes().all(|b| b.is_ascii_digit()) || !pane.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let instance_id: u32 = instance.parse().ok()?;
    let me: PaneId = pane.parse().ok()?;
    let cli = crate::mail::cli_name();
    let dir = agents_dir(data);
    let told = dir.join(format!("{instance}-{pane}.told"));
    let was_told = || std::fs::read_to_string(&told).is_ok_and(|k| !k.is_empty());
    let peers = match std::fs::read_to_string(crate::mail::peers_file(data, instance_id)) {
        Ok(text) => serde_json::from_str::<crate::mail::PeerList>(&text).ok()?,
        // No list: messages are off (`share_peers` removed it). An agent that was told hears so once.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let off = at == NoteAt::Update && was_told();
            let _ = std::fs::remove_file(&told);
            return off.then(|| crate::mail::off_text(&cli));
        }
        // A list that cannot be read now (Windows: being replaced) changes nothing.
        Err(_) => return None,
    };
    // A pane opened a moment ago is listed within a second; until then nothing is known about it.
    let mine = peers.get(me)?;
    if mine.duel {
        return None;
    }
    let others = crate::mail::agents_beside(&peers, me);
    if at == NoteAt::Each {
        return (!others.is_empty()).then(|| crate::mail::context_text(me, &others, &cli));
    }
    if others.is_empty() {
        let gone = at == NoteAt::Update && was_told();
        let _ = std::fs::remove_file(&told);
        return gone.then(|| crate::mail::alone_text(me));
    }
    let key = crate::mail::beside_key(&others);
    if at == NoteAt::Update && std::fs::read_to_string(&told).is_ok_and(|k| k == key) {
        return None;
    }
    let _ = crate::util::create_private_dir(&dir);
    let _ = crate::store::write_text(&told, &key);
    Some(crate::mail::context_text(me, &others, &cli))
}

/// Everything `noble hook` prints on stdout for an event: the reply an agent reads ([`hook_reply`], printed outside
/// NOBLE too) with the note from [`context_note`] merged in, in the form that agent reads, as one JSON object (Copilot
/// fails a hook that prints two). OpenCode's plugin takes the note as plain text. `None`: print nothing.
pub fn hook_stdout(agent: Agent, event: &str, note: Option<&str>) -> Option<String> {
    let reply = hook_reply(agent, event);
    let Some(note) = note else { return reply.map(str::to_string) };
    let mut out = reply.and_then(|r| serde_json::from_str::<Value>(r).ok()).unwrap_or_else(|| json!({}));
    match agent {
        Agent::Claude | Agent::Codex => {
            let name = if event == SESSION_START { "SessionStart" } else { "UserPromptSubmit" };
            out["hookSpecificOutput"] = json!({ "hookEventName": name, "additionalContext": note });
        }
        Agent::Copilot => out["additionalContext"] = json!(note),
        Agent::Cursor => out["additional_context"] = json!(note),
        Agent::Antigravity => out["injectSteps"] = json!([{ "systemMessage": { "systemMessage": note } }]),
        Agent::OpenCode => return Some(note.to_string()),
    }
    Some(out.to_string())
}

/// Deletes a pane's record, its subagent markers, what its agent was told (`.told`) and the temp files of hooks that
/// were writing it (a hook that crashed leaves one; `prune` removes the rest after a day).
fn remove_pane_files(dir: &Path, instance: impl std::fmt::Display, pane: impl std::fmt::Display) {
    let _ = std::fs::remove_file(dir.join(format!("{instance}-{pane}.json")));
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let prefix = format!("{instance}-{pane}.");
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with(&prefix) && [".sub", ".tmp", ".told"].iter().any(|s| name.ends_with(s)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// Records belonging to this NOBLE instance (pane → last event and running subagents). A record of an agent this
/// build does not know is skipped.
pub fn read_records(data: &Path, instance: u32) -> HashMap<PaneId, HookRecord> {
    let mut out = HashMap::new();
    let Ok(entries) = std::fs::read_dir(agents_dir(data)) else { return out };
    let prefix = format!("{instance}-");
    let mut subagents: HashMap<PaneId, usize> = HashMap::new();
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some(rest) = name.strip_prefix(&prefix) else { continue };
        if let Some(marker) = rest.strip_suffix(".sub") {
            let fresh = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_none_or(|age| age.as_secs() < SUBAGENT_MAX_AGE_SECS);
            if let Some(Ok(pane)) = marker.split_once('.').map(|(p, _)| p.parse::<PaneId>())
                && fresh
            {
                *subagents.entry(pane).or_default() += 1;
            }
            continue;
        }
        let Some(pane) = rest.strip_suffix(".json") else { continue };
        let Ok(pane) = pane.parse::<PaneId>() else { continue };
        if let Ok(text) = std::fs::read_to_string(e.path())
            && let Ok(rec) = serde_json::from_str::<HookRecord>(&text)
        {
            out.insert(pane, rec);
        }
    }
    for (pane, rec) in &mut out {
        rec.subagents = subagents.get(pane).copied().unwrap_or(0);
    }
    out
}

/// Age after which a file of the agents folder goes when its instance is not running (a crashed or killed NOBLE
/// leaves its records behind).
const STALE_FILE_SECS: u64 = 86_400;

/// Clock slack when a process start is compared with a file's write time. Starts are whole seconds, Linux derives
/// them from the boot time (which can drift by a second or two), and some file systems keep modified times to 2 s
/// (FAT), so a start can look a little later than the write it owns. A reused pid starting this soon after the old
/// owner's last write is vanishingly rare.
const START_SLACK_SECS: u64 = 5;

/// Startup cleanup of the agents folder. A file named after this `instance` goes: no pane of this instance exists
/// yet, so it can only come from an earlier process that had the same id (process ids are reused) and would
/// otherwise mark a fresh pane as running an agent. A file of another instance stays while that instance runs,
/// whatever its age (see [`started_before_write`]). Every other file goes once it is a day old: the files of an
/// instance that crashed or was killed, and files whose name has no instance prefix.
pub fn prune(data: &Path, instance: u32) {
    // Each pid is looked up once for the whole pass, not once per file.
    let started = RefCell::new(HashMap::new());
    prune_with(data, instance, SystemTime::now(), |pid, written| owner_running(&started, pid, written));
}

/// [`prune`] with the clock and the owner check passed in, so tests can run a pass a day later and without real
/// processes. `alive(pid, written)` tells whether the instance `pid` is running and owns a file written at `written`.
pub(crate) fn prune_with(data: &Path, instance: u32, now: SystemTime, alive: impl Fn(u32, SystemTime) -> bool) {
    let Ok(entries) = std::fs::read_dir(agents_dir(data)) else { return };
    let prefix = format!("{instance}-");
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with(&prefix) {
            let _ = std::fs::remove_file(e.path());
            continue;
        }
        // Without a modified time neither rule can apply, so the file stays.
        let Ok(written) = e.metadata().and_then(|m| m.modified()) else { continue };
        if owner_pid(&name).is_some_and(|pid| alive(pid, written)) {
            continue;
        }
        if now.duration_since(written).is_ok_and(|age| age.as_secs() > STALE_FILE_SECS) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// The instance a file belongs to, read from the `<digits>-` prefix of its name (records, subagent markers and temp
/// files all have one). `None` for any other name.
fn owner_pid(name: &str) -> Option<u32> {
    let (pid, _) = name.split_once('-')?;
    if pid.is_empty() || !pid.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    pid.parse().ok()
}

/// Whether instance `pid` is running and owns a file written at `written`: the process exists and started before
/// the write. `started` caches the process lookups of one pass.
fn owner_running(started: &RefCell<HashMap<u32, Option<u64>>>, pid: u32, written: SystemTime) -> bool {
    let start = *started.borrow_mut().entry(pid).or_insert_with(|| crate::util::process_start(pid));
    start.is_some_and(|start| started_before_write(start, written))
}

/// Whether a process that started at `start` (seconds since the epoch) started before a file was written at
/// `written`, within `START_SLACK_SECS`. A process that started after the write got its pid later (the pid was
/// reused), so the file is not its own.
fn started_before_write(start: u64, written: SystemTime) -> bool {
    let written = written.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    start <= written + START_SLACK_SECS
}

/// Deletes a pane's record, its subagent markers and the temp files of hooks that were writing it (a hook that
/// crashed leaves one; `prune` removes the rest after a day).
pub fn remove_record(data: &Path, instance: u32, pane: PaneId) {
    remove_pane_files(&agents_dir(data), instance, pane);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("noble-hooks-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn env_of(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        pairs.iter().map(|(k, v)| (OsString::from(k), OsString::from(v))).collect()
    }

    /// A hook started in a NOBLE pane is told from one started by another terminal that inherited the pane's ids.
    #[test]
    fn a_hook_from_another_terminal_belongs_to_no_pane() {
        let pane =
            [("TERM_PROGRAM", "NOBLE"), ("TERM", "xterm-256color"), ("NOBLE_INSTANCE", "42"), ("NOBLE_PANE", "3")];
        let in_pane = |extra: &[(&str, &str)]| {
            let mut all = pane.to_vec();
            all.extend_from_slice(extra);
            env_of(&all)
        };
        assert!(!started_in_other_terminal(in_pane(&[("SSH_CONNECTION", "10.0.0.2 50000 10.0.0.1 22")])));
        assert!(!started_in_other_terminal(in_pane(&[("LC_ALL", "en_US.UTF-8"), ("TERMINFO", "/home/u/.terminfo")])));
        // tmux runs inside a pane: its variables, and a TERM_PROGRAM of its own, do not make it another terminal.
        assert!(!started_in_other_terminal(in_pane(&[("TMUX", "/tmp/tmux-1000/default,1,0"), ("TMUX_PANE", "%1")])));
        assert!(!started_in_other_terminal(env_of(&[
            ("TERM_PROGRAM", "tmux"),
            ("TERM_PROGRAM_VERSION", "3.4"),
            ("TMUX", "/tmp/tmux-1000/default,1,0"),
            ("NOBLE_INSTANCE", "42"),
            ("NOBLE_PANE", "3"),
        ])));
        assert!(!started_in_other_terminal(env_of(&[])), "outside NOBLE, nothing to tell");
        // VS Code (its terminal sets TERM_PROGRAM=vscode), Windows Terminal, kitty: the ids came along from a pane.
        assert!(started_in_other_terminal(env_of(&[
            ("TERM_PROGRAM", "vscode"),
            ("TERM_PROGRAM_VERSION", "1.96.0"),
            ("NOBLE_INSTANCE", "42"),
            ("NOBLE_PANE", "3"),
        ])));
        // A pane started from VS Code's terminal keeps VS Code's variables, but its TERM_PROGRAM is NOBLE: a pane.
        assert!(!started_in_other_terminal(in_pane(&[
            ("VSCODE_INJECTION", "1"),
            ("VSCODE_IPC_HOOK_CLI", "/run/user/1000/vscode-ipc.sock"),
            ("VSCODE_GIT_ASKPASS_MAIN", "/usr/share/code/askpass-main.js"),
        ])));
        assert!(started_in_other_terminal(env_of(&[("WT_SESSION", "9b3c2f0e"), ("NOBLE_PANE", "3")])));
        assert!(started_in_other_terminal(env_of(&[("KITTY_WINDOW_ID", "1"), ("NOBLE_PANE", "3")])));
        // Windows environment names are case-insensitive.
        assert!(started_in_other_terminal(env_of(&[("term_program", "vscode")])));
    }

    /// Only NOBLE's own command shape counts: another tool that merely mentions "noble" and " hook " does not.
    #[test]
    fn noble_command_shape_is_strict() {
        for ok in [
            "noble hook stop",
            "noble-dev hook prompt",
            "noble hook permission-request",
            "noble hook stop-failure",
            "noble hook stop --agent codex",
            "noble hook subagent-stop --agent copilot", // an older build's entry: upgrade removes it
            "noble hook prompt --agent antigravity",
            "noble hook tool-use --agent cursor",
            "noble hook stop --agent cursor",
            "\"C:/Users/me/.cargo/bin/noble.exe\" hook session-end",
            "C:/Users/MERTSO~1/.cargo/bin/noble.exe hook session-end",
            "\"/opt/my hook tools/noble\" hook notification",
            "& \"C:/Users/me/.cargo/bin/noble.exe\" hook session-end --agent copilot",
            // Wrapper scripts named noble, with any directory, quoted or not.
            "noble.cmd hook stop",
            "noble.bat hook stop --agent codex",
            "noble.ps1 hook prompt",
            "C:/tools/noble.cmd hook stop",
            "\"C:/my tools/noble.BAT\" hook stop",
            "\"C:/my tools/noble.ps1\" hook stop --agent copilot",
            "& \"C:/my tools/noble.ps1\" hook stop --agent copilot",
            "'/opt/my tools/noble' hook stop",
            "'/o/it'\\''s/noble' hook stop",
            "/usr/local/bin/noble hook stop",
            "\"C:/tools/noble-dev.cmd\" hook stop",
        ] {
            assert!(is_noble_command(ok), "{ok}");
        }
        for bad in [
            "my-noble-notifier hook stop",
            "noblex hook stop",
            "noble hook unknown-event",
            "noble hook stop --agent zed",
            "noble hook stop --agent",
            "noble hook stop --verbose",
            "noble hook stop --agent codex extra",
            "echo noble hook stop; rm -rf ~",
            "python noble.py hook stop",
            "noble stop",
            "noble-foo hook stop",
            "xnoble hook stop",
            "/usr/bin/xnoble hook stop",
            "noble.txt hook stop",
            "noble.cmd.old hook stop",
            "python /opt/noble hook stop",
            "node \"C:/tools/noble.cmd\" hook stop",
            "\"C:/tools/noble.cmd hook stop",
            "/opt/my tools/noble hook stop",
            "foo.cmd noble hook stop",
        ] {
            assert!(!is_noble_command(bad), "{bad}");
        }
    }

    /// The Windows form: a plain path is written with forward slashes and no quotes, which Git Bash, cmd.exe and
    /// PowerShell all run; a path with a space or shell syntax is double-quoted. Plain string work, so every
    /// platform checks it. Both forms are NOBLE's hook commands (`noble_base` reads them).
    #[test]
    fn windows_words_are_plain_when_they_can_be() {
        assert_eq!(windows_word(r"C:\Users\Mert\.cargo\bin\noble.exe"), "C:/Users/Mert/.cargo/bin/noble.exe");
        assert_eq!(windows_word(r"C:\Users\MERTSO~1\noble.exe"), "C:/Users/MERTSO~1/noble.exe");
        assert_eq!(windows_word(r"C:\my tools\noble.exe"), r#""C:/my tools/noble.exe""#);
        assert_eq!(windows_word(r"C:\Program Files (x86)\noble.exe"), r#""C:/Program Files (x86)/noble.exe""#);
        assert_eq!(windows_word(r"C:\a&b\noble.exe"), r#""C:/a&b/noble.exe""#);
        assert_eq!(windows_word(r"C:\it's\noble.exe"), r#""C:/it's/noble.exe""#);
        assert_eq!(windows_word(r"C:\$x\noble.exe"), r#""C:/$x/noble.exe""#);
        // A plain word holds nothing a shell would read as quoting, escaping or expansion.
        for plain in [r"C:\Users\x\noble.exe", "C:/Users/x/noble.exe"] {
            let word = windows_word(plain);
            assert!(!word.contains(['"', '\'', '\\', '$', '&', ' ', '%', '!', '`']), "{word}");
        }
        for base in [r"C:\Users\Mert\.cargo\bin\noble.exe", r"C:\my tools\noble.exe"] {
            assert!(is_noble_command(&format!("{} hook stop", windows_word(base))), "{base}");
        }
    }

    /// The folder of the hook command gets its 8.3 short name when the volume has one, so a folder with a space in its
    /// name loses the space. Where there are no short names the long name comes back, and Unix has none at all; the
    /// test then checks nothing more.
    #[test]
    fn short_path_has_no_spaces() {
        if !cfg!(windows) {
            assert!(short_path(Path::new("/tmp")).is_none(), "Unix has no short names");
            return;
        }
        let dir = temp("short name");
        if let Some(short) = short_path(&dir)
            && short != dir
        {
            let text = short.display().to_string();
            assert!(!text.contains(' '), "{text}");
            assert!(short.is_dir(), "{text}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The file keeps its name in the hook command. Shortened, `noble-dev.exe` would become `NOBLE-~1.EXE`, which
    /// `noble_base` does not know as NOBLE's; the hook command must still read as NOBLE's on every platform.
    #[test]
    fn program_path_keeps_the_file_name() {
        let dir = temp("program name");
        let exe = dir.join("noble-dev.exe");
        let program = program_path(&exe);
        assert!(program.ends_with("noble-dev.exe"), "{program}");
        let command = format!("{} hook stop", quote_for_shell(&program));
        assert!(is_noble_command(&command), "{command}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A failed write leaves no temporary file next to the settings (a directory in the way
    /// makes the rename fail on every platform).
    #[test]
    fn write_settings_cleans_up_its_temp_file() {
        let dir = temp("tmp");
        let blocked = dir.join("settings.json");
        std::fs::create_dir_all(blocked.join("inside")).unwrap();
        assert!(write_settings(&blocked, &serde_json::json!({})).is_err());
        assert!(blocked.is_dir(), "the directory in the way is untouched");
        // The (empty) backup written before the failed rename is not a temp file.
        let left: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name())
            .filter(|n| !n.to_string_lossy().ends_with(".noble-bak"))
            .collect();
        assert_eq!(left, vec![std::ffi::OsString::from("settings.json")], "temp file left behind");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A pane of tab 7 for the note tests.
    fn note_peer(pane: PaneId, agent: Option<&str>) -> crate::mail::Peer {
        crate::mail::Peer {
            pane,
            tab: 7,
            tab_title: "t".into(),
            agent: agent.map(str::to_string),
            state: None,
            label: "pwsh".into(),
            folder: "~/p".into(),
            neighbors: crate::mail::Neighbors::default(),
            duel: false,
            draft: false,
        }
    }

    /// The note follows the tab through what a user does: an agent opens next to this one, nothing changes, another
    /// one opens, one moves, they close, the session ends and a new one starts, messages are turned off and on.
    #[test]
    fn context_note_follows_the_tab() {
        use crate::mail::{PeerList, peers_file, write_peers};
        let data = temp("context");
        let note = |agent, event| context_note(agent, event, "{}", &data, Some("42"), Some("1"));
        let write = |panes: Vec<crate::mail::Peer>| write_peers(&data, 42, &PeerList { panes, ..Default::default() });
        let mut me = note_peer(1, Some("claude"));
        me.neighbors.left = Some(2);
        assert_eq!(note(Agent::Claude, SESSION_START), None, "no pane list: messages off");
        write(vec![note_peer(2, Some("codex"))]);
        assert_eq!(note(Agent::Claude, SESSION_START), None, "this pane is not listed yet");
        write(vec![me.clone(), note_peer(3, None)]);
        assert_eq!(note(Agent::Claude, SESSION_START), None, "a shell is no agent: alone");
        assert_eq!(note(Agent::Claude, PROMPT), None, "alone and never told: nothing to take back");
        write(vec![me.clone(), note_peer(2, Some("codex"))]);
        assert_eq!(context_note(Agent::Claude, PROMPT, "{}", &data, None, None), None, "outside NOBLE");
        assert_eq!(note(Agent::Claude, STOP), None, "a stop's reply is not read as context");
        let first = note(Agent::Claude, PROMPT).expect("an agent opened next to it: told on the next prompt");
        assert!(first.contains("pane 2 (codex) in ~/p, left of you") && first.contains("send left"), "{first}");
        assert_eq!(note(Agent::Claude, PROMPT), None, "nothing changed");
        assert!(note(Agent::Claude, SESSION_START).is_some(), "a new, cleared or compacted conversation is told");
        let mut moved = me.clone();
        moved.neighbors = crate::mail::Neighbors { right: Some(2), ..Default::default() };
        write(vec![moved, note_peer(2, Some("codex"))]);
        assert!(note(Agent::Claude, PROMPT).unwrap().contains("right of you"), "the panes were swapped");
        write(vec![me.clone(), note_peer(2, Some("codex")), note_peer(4, Some("claude"))]);
        assert!(note(Agent::Claude, PROMPT).unwrap().contains("pane 4 (claude)"), "another agent opened");
        write(vec![me.clone(), note_peer(2, Some("codex"))]);
        assert!(note(Agent::Claude, PROMPT).is_some(), "one closed");
        remove_record(&data, 42, 1);
        assert!(note(Agent::Claude, PROMPT).is_some(), "the session ended (record gone): told again");
        write(vec![me.clone()]);
        let alone = note(Agent::Claude, PROMPT).expect("the others are gone: said once");
        assert!(alone.contains("No other agent runs in your terminal tab now"), "{alone}");
        assert_eq!(note(Agent::Claude, PROMPT), None);
        write(vec![me.clone(), note_peer(2, Some("codex"))]);
        assert!(note(Agent::Claude, PROMPT).is_some(), "back again");
        std::fs::remove_file(peers_file(&data, 42)).unwrap();
        let off = note(Agent::Claude, PROMPT).expect("messages turned off: said once");
        assert!(off.contains("turned off"), "{off}");
        assert_eq!(note(Agent::Claude, PROMPT), None);
        write(vec![me.clone(), note_peer(2, Some("codex"))]);
        assert!(note(Agent::Claude, PROMPT).is_some(), "turned on again");
        let mut duel = vec![me.clone(), note_peer(2, Some("codex"))];
        duel.iter_mut().for_each(|p| p.duel = true);
        write(duel);
        assert_eq!(note(Agent::Claude, SESSION_START), None, "a duel's agents work on their own");
        let _ = std::fs::remove_dir_all(&data);
    }

    /// Each agent gets the note where it reads context, and only on the events that read it.
    #[test]
    fn context_note_reaches_every_agent_in_its_form() {
        let data = temp("context-forms");
        let mut me = note_peer(1, None);
        me.neighbors.right = Some(2);
        crate::mail::write_peers(
            &data,
            42,
            &crate::mail::PeerList { panes: vec![me, note_peer(2, Some("claude"))], ..Default::default() },
        );
        let note = |agent, event, input: &str| {
            let _ = std::fs::remove_file(agents_dir(&data).join("42-1.told"));
            context_note(agent, event, input, &data, Some("42"), Some("1"))
        };
        let out = |agent, event, input: &str| -> Value {
            let text = hook_stdout(agent, event, note(agent, event, input).as_deref()).expect("printed");
            serde_json::from_str(&text).unwrap_or_else(|e| panic!("{agent:?} {event}: {e}: {text}"))
        };
        let has = |v: &Value, ptr: &str| v.pointer(ptr).and_then(Value::as_str).is_some_and(|t| t.contains("pane 2"));
        for agent in [Agent::Claude, Agent::Codex] {
            let v = out(agent, SESSION_START, "{}");
            assert_eq!(v["hookSpecificOutput"]["hookEventName"], "SessionStart");
            assert!(has(&v, "/hookSpecificOutput/additionalContext"), "{v}");
            assert_eq!(out(agent, PROMPT, "{}")["hookSpecificOutput"]["hookEventName"], "UserPromptSubmit");
        }
        for event in [SESSION_START, PROMPT] {
            assert!(has(&out(Agent::Copilot, event, "{}"), "/additionalContext"));
            let v = out(Agent::Antigravity, event, "{}");
            assert!(has(&v, "/injectSteps/0/systemMessage/systemMessage"), "{v}");
        }
        assert!(has(&out(Agent::Cursor, SESSION_START, "{}"), "/additional_context"));
        let post = r#"{"hook_event_name":"postToolUse","tool_name":"Shell"}"#;
        assert!(has(&out(Agent::Cursor, TOOL_USE, post), "/additional_context"));
        assert!(has(&out(Agent::Cursor, TOOL_USE, r#"{"tool_output":"{}"}"#), "/additional_context"));
        let shell = r#"{"hook_event_name":"afterShellExecution","command":"ls"}"#;
        assert_eq!(note(Agent::Cursor, TOOL_USE, shell), None, "only postToolUse adds context");
        let v = out(Agent::Cursor, PROMPT, "{}");
        assert_eq!(v, json!({ "continue": true }), "beforeSubmitPrompt takes no context and still lets it through");
        assert_eq!(note(Agent::Antigravity, STOP, "{}"), None);
        assert_eq!(hook_stdout(Agent::Antigravity, STOP, None).as_deref(), Some(r#"{"decision":"allow"}"#));
        let text = note(Agent::OpenCode, CONTEXT, "").expect("OpenCode's system prompt note");
        assert_eq!(hook_stdout(Agent::OpenCode, CONTEXT, Some(&text)), Some(text.clone()), "plain text");
        assert!(note(Agent::OpenCode, CONTEXT, "").is_some(), "asked again: the system prompt is built each time");
        assert_eq!(note(Agent::OpenCode, PROMPT, "{}"), None);
        assert_eq!(note(Agent::OpenCode, SESSION_START, "{}"), None);
        assert_eq!(hook_stdout(Agent::Claude, PROMPT, None), None, "no note: Claude's hook prints nothing");
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn agent_arg_reads_the_agent_flag() {
        let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(agent_arg(&args(&[])), Some(Agent::Claude), "hooks without a flag are Claude's");
        assert_eq!(agent_arg(&args(&["--agent", "codex"])), Some(Agent::Codex));
        assert_eq!(agent_arg(&args(&["--agent", "opencode"])), Some(Agent::OpenCode));
        assert_eq!(agent_arg(&args(&["--agent", "antigravity"])), Some(Agent::Antigravity));
        assert_eq!(agent_arg(&args(&["--agent", "cursor"])), Some(Agent::Cursor));
        assert_eq!(agent_arg(&args(&["--agent"])), None, "a flag without an id");
        assert_eq!(agent_arg(&args(&["--agent", "zed"])), None, "an unknown agent records nothing");
        for agent in Agent::ALL {
            assert_eq!(Agent::from_id(agent.id()), Some(agent));
        }
    }

    #[test]
    fn records_name_their_agent() {
        let data = temp("agent");
        run_cli(Agent::Codex, PROMPT, "{}", &data, Some("42"), Some("3"));
        run_cli(Agent::Claude, STOP, "{}", &data, Some("42"), Some("4"));
        let recs = read_records(&data, 42);
        assert_eq!(recs[&3].agent(), Agent::Codex);
        assert_eq!(recs[&4].agent(), Agent::Claude);
        // A record written before other agents existed has no agent: it is Claude's.
        std::fs::write(agents_dir(&data).join("42-5.json"), r#"{"event":"prompt","ts":1}"#).unwrap();
        assert_eq!(read_records(&data, 42)[&5].agent(), Agent::Claude);
        // A record of an agent this build does not know is not read.
        std::fs::write(agents_dir(&data).join("42-6.json"), r#"{"event":"prompt","ts":1,"agent":"zed"}"#).unwrap();
        assert!(!read_records(&data, 42).contains_key(&6));
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn cli_writes_records_only_inside_noble() {
        let data = temp("cli");
        run_cli(Agent::Claude, "stop", "{}", &data, None, Some("3"));
        assert!(read_records(&data, 42).is_empty());
        run_cli(
            Agent::Claude,
            "notification",
            r#"{"message":"Claude needs your permission to use Bash"}"#,
            &data,
            Some("42"),
            Some("3"),
        );
        run_cli(Agent::Claude, "prompt", "", &data, Some("7"), Some("1"));
        let recs = read_records(&data, 42);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[&3].event, "notification");
        assert_eq!(recs[&3].message.as_deref(), Some("Claude needs your permission to use Bash"));
        remove_record(&data, 42, 3);
        assert!(read_records(&data, 42).is_empty());
        let _ = std::fs::remove_dir_all(&data);
    }

    /// `session-end` clears the pane's record instead of leaving a state behind;
    /// `/clear` (session-end, then session-start) ends with a fresh record.
    #[test]
    fn session_end_clears_the_record() {
        let data = temp("end");
        run_cli(Agent::Claude, "prompt", "{}", &data, Some("42"), Some("3"));
        run_cli(Agent::Claude, "prompt", "{}", &data, Some("42"), Some("4"));
        run_cli(Agent::Claude, SESSION_END, "{}", &data, Some("42"), Some("3"));
        let recs = read_records(&data, 42);
        assert!(!recs.contains_key(&3), "{recs:?}");
        assert_eq!(recs[&4].event, "prompt", "other panes keep their record");
        // Ending a session that has no record is harmless.
        run_cli(Agent::Claude, SESSION_END, "{}", &data, Some("42"), Some("9"));
        run_cli(Agent::Claude, "session-start", "{}", &data, Some("42"), Some("3"));
        assert_eq!(read_records(&data, 42)[&3].event, "session-start");
        let names: Vec<String> = std::fs::read_dir(agents_dir(&data))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(names.iter().all(|n| n.ends_with(".json")), "no temp files left: {names:?}");
        let _ = std::fs::remove_dir_all(&data);
    }

    /// A compaction (`source` "compact") can come in the middle of a turn: the pane keeps its record, state and
    /// time alike, and a pane without one gets none. The other sources still record `session-start`.
    #[test]
    fn compaction_keeps_the_record() {
        let data = temp("compact");
        let hook = |event: &str, stdin: &str| run_cli(Agent::Claude, event, stdin, &data, Some("42"), Some("3"));
        hook("prompt", r#"{"session_id":"s-1"}"#);
        let before = read_records(&data, 42)[&3].clone();
        hook(SESSION_START, r#"{"source":"compact","session_id":"s-1"}"#);
        assert_eq!(read_records(&data, 42)[&3], before, "still working after a mid-turn compaction");
        run_cli(Agent::Claude, SESSION_START, r#"{"source":"compact"}"#, &data, Some("42"), Some("9"));
        assert!(!read_records(&data, 42).contains_key(&9));
        hook(SESSION_START, r#"{"source":"startup","session_id":"s-1"}"#);
        assert_eq!(read_records(&data, 42)[&3].event, SESSION_START);
        let _ = std::fs::remove_dir_all(&data);
    }

    /// Running subagents are counted from `subagent-start` until `subagent-stop`, per pane;
    /// markers of subagents that never reported their end stop counting after a while, and
    /// `session-end` removes them with the record.
    #[test]
    fn subagents_are_counted_until_they_stop() {
        let data = temp("subagents");
        let hook = |event: &str, stdin: &str| run_cli(Agent::Claude, event, stdin, &data, Some("42"), Some("3"));
        let count = || read_records(&data, 42).get(&3).map(|r| (r.event.clone(), r.subagents));
        hook("prompt", "{}");
        hook(SUBAGENT_START, r#"{"agent_id":"agent-001","agent_type":"Explore"}"#);
        hook(SUBAGENT_START, r#"{"agent_id":"agent-002","agent_type":"general-purpose"}"#);
        hook(SUBAGENT_START, r#"{"agent_id":"agent-001"}"#); // reported twice: still one
        hook(SUBAGENT_START, "{}"); // no id: not tracked
        hook(SUBAGENT_START, r#"{"agent_id":"../.."}"#); // nothing file-name-safe left
        run_cli(Agent::Claude, SUBAGENT_START, r#"{"agent_id":"agent-009"}"#, &data, Some("42"), Some("4")); // another pane
        hook("stop", "{}");
        assert_eq!(count(), Some(("stop".into(), 2)), "the main answer ended, two subagents run");
        hook(SUBAGENT_STOP, r#"{"agent_id":"agent-001","last_assistant_message":"done"}"#);
        assert_eq!(count(), Some(("stop".into(), 1)));
        // A marker left behind hours ago (the agent killed) no longer counts.
        let marker = agents_dir(&data).join("42-3.agent-002.sub");
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(SUBAGENT_MAX_AGE_SECS + 60);
        std::fs::File::options().write(true).open(&marker).unwrap().set_modified(old).unwrap();
        assert_eq!(count(), Some(("stop".into(), 0)));
        hook(SUBAGENT_START, r#"{"agent_id":"agent-003"}"#);
        hook(SESSION_END, "{}");
        let names: Vec<String> = std::fs::read_dir(agents_dir(&data))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["42-4.agent-009.sub".to_string()], "only the other pane's marker is left");
        remove_record(&data, 42, 4);
        assert!(std::fs::read_dir(agents_dir(&data)).unwrap().next().is_none());
        let _ = std::fs::remove_dir_all(&data);
    }

    /// Startup cleanup: leftovers of an earlier process with this instance's id go, and so do
    /// records a day old whose instance is not running (crashed); a running instance's records
    /// stay, and so does a file with no instance prefix that is not a day old. Liveness is
    /// injected here (only instance 420 runs); `prune_keeps_old_records_of_a_running_instance`
    /// checks the real process table.
    #[test]
    fn prune_removes_stale_and_reused_instance_records() {
        let data = temp("prune");
        run_cli(Agent::Claude, "prompt", "{}", &data, Some("42"), Some("1")); // an earlier process with our id
        run_cli(Agent::Claude, "stop", "{}", &data, Some("420"), Some("1")); // running instance, shares the digits
        run_cli(Agent::Claude, "notification", "{}", &data, Some("7"), Some("2")); // crashed long ago
        let dir = agents_dir(&data);
        std::fs::write(dir.join("42-5.4711.tmp"), "{").unwrap(); // write cut short by a crash
        std::fs::write(dir.join("notes.json"), "{}").unwrap(); // no instance prefix
        let day_old = SystemTime::now() - std::time::Duration::from_secs(2 * STALE_FILE_SECS);
        for name in ["7-2.json", "notes.json"] {
            std::fs::File::options().write(true).open(dir.join(name)).unwrap().set_modified(day_old).unwrap();
        }
        prune_with(&data, 42, SystemTime::now(), |pid, _| pid == 420);
        assert!(read_records(&data, 42).is_empty());
        assert!(!dir.join("42-5.4711.tmp").exists());
        assert!(read_records(&data, 7).is_empty(), "day-old record of a crashed instance");
        assert!(!dir.join("notes.json").exists(), "no instance prefix: only the day limit applies");
        assert_eq!(read_records(&data, 420)[&1].event, "stop", "another running instance is untouched");
        // Without an agents folder there is nothing to do.
        prune(&data.join("missing"), 42);
        let _ = std::fs::remove_dir_all(&data);
    }

    /// A temp file of a hook that is still writing (or crashed) is never read as a record, goes with its pane's
    /// files, and a stale one of a crashed instance goes after the day limit.
    #[test]
    fn temp_files_are_not_records_and_go_with_the_pane() {
        let data = temp("tmpfiles");
        run_cli(Agent::Claude, "prompt", "{}", &data, Some("42"), Some("1"));
        let dir = agents_dir(&data);
        std::fs::write(dir.join("42-1.9001.tmp"), r#"{"event":"stop"}"#).unwrap();
        std::fs::write(dir.join("42-10.9001.tmp"), "{").unwrap();
        let records = read_records(&data, 42);
        assert_eq!(records.len(), 1);
        assert_eq!(records[&1].event, "prompt", "the temp file is not the record");
        // The hook leaves no temp file of its own behind.
        let own = format!(".{}.tmp", std::process::id());
        assert!(!std::fs::read_dir(&dir).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(&own)));
        remove_pane_files(&dir, 42, 1);
        assert!(!dir.join("42-1.json").exists() && !dir.join("42-1.9001.tmp").exists());
        assert!(dir.join("42-10.9001.tmp").exists(), "another pane's temp file stays (prefix `42-1.` only)");
        // A crashed instance's temp file is stale after a day.
        std::fs::write(dir.join("7-3.55.tmp"), "{").unwrap();
        let later = SystemTime::now() + std::time::Duration::from_secs(2 * STALE_FILE_SECS);
        prune_with(&data, 99, later, |_, _| false);
        assert!(!dir.join("7-3.55.tmp").exists());
        let _ = std::fs::remove_dir_all(&data);
    }

    /// A record of a running instance is kept past the day limit (checked against the real process
    /// table); once that process has exited the same record goes.
    #[test]
    fn prune_keeps_old_records_of_a_running_instance() {
        let data = temp("prune-live");
        let mut child = long_lived_child();
        let pid = child.id();
        // Written after the child started, so the child owns it.
        run_cli(Agent::Claude, "prompt", "{}", &data, Some(&pid.to_string()), Some("1"));
        let later = SystemTime::now() + std::time::Duration::from_secs(2 * STALE_FILE_SECS);
        let cache = RefCell::new(HashMap::new());
        prune_with(&data, std::process::id(), later, |p, w| owner_running(&cache, p, w));
        assert_eq!(read_records(&data, pid)[&1].event, "prompt", "a running instance's record is kept");
        let _ = child.kill();
        let _ = child.wait();
        let cache = RefCell::new(HashMap::new());
        prune_with(&data, std::process::id(), later, |p, w| owner_running(&cache, p, w));
        assert!(read_records(&data, pid).is_empty(), "the instance has exited: the day limit applies");
        let _ = std::fs::remove_dir_all(&data);
    }

    /// A process that started after a file was written got its pid later: the file is not its own.
    #[test]
    fn owner_must_have_started_before_the_write() {
        let written = UNIX_EPOCH + std::time::Duration::from_secs(1_000);
        assert!(started_before_write(900, written), "started long before the write");
        assert!(started_before_write(1_005, written), "within the clock slack");
        assert!(!started_before_write(1_006, written), "started after the write: the pid was reused");
    }

    #[test]
    fn owner_pid_reads_the_instance_prefix() {
        assert_eq!(owner_pid("42-5.4711.tmp"), Some(42));
        assert_eq!(owner_pid("420-1.agent-002.sub"), Some(420));
        assert_eq!(owner_pid("notes.json"), None, "no prefix");
        assert_eq!(owner_pid("-1.json"), None, "empty instance");
        assert_eq!(owner_pid("42x-1.json"), None, "not digits");
    }

    /// A child process that runs about 30 seconds (the test kills it earlier).
    fn long_lived_child() -> std::process::Child {
        let mut cmd = if cfg!(windows) {
            // `ping` waits without reading input (`timeout` fails when stdin is not a console).
            let mut cmd = std::process::Command::new("ping");
            cmd.args(["-n", "30", "127.0.0.1"]);
            cmd
        } else {
            // Unix and macOS: `sleep`.
            let mut cmd = std::process::Command::new("sleep");
            cmd.arg("30");
            cmd
        };
        cmd.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap()
    }
}
