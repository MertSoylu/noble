//! Claude Code's hooks: `~/.claude/settings.json` (or `$CLAUDE_CONFIG_DIR/settings.json`) gets one command per event
//! that runs `noble hook <arg>`. When global hooks are off, NOBLE also writes a session-only settings file into its own
//! data folder (`claude-hooks.json`) and passes it with `claude --settings <file>` when starting Claude itself.
//! This module also reads Claude's payloads (the JSON it passes on stdin) into the pane's record.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{
    NOTIFICATION, PERMISSION_REQUEST, PROMPT, SESSION_START, STOP, STOP_FAILURE, SUBAGENT_START, SUBAGENT_STOP, field,
    groups_base, groups_install, groups_installed, groups_uninstall, quote_for_shell,
};

/// Claude Code event → `noble hook` argument. The events added since the first release come last, so an older
/// install lacks only the tail (see [`upgrade`]).
pub const EVENTS: [(&str, &str); 9] = [
    ("UserPromptSubmit", PROMPT),
    ("Stop", STOP),
    ("Notification", NOTIFICATION),
    ("SessionStart", SESSION_START),
    ("SessionEnd", super::SESSION_END),
    ("SubagentStart", SUBAGENT_START),
    ("SubagentStop", SUBAGENT_STOP),
    ("PermissionRequest", PERMISSION_REQUEST),
    ("StopFailure", STOP_FAILURE),
];

/// The `notification_type` values that ask the user to act: a permission prompt, an MCP server's question or URL to
/// open, and an agent waiting for input. Every other type is quiet, known or not (`record_message` drops it): the
/// idle reminder (Claude is already "your turn", and it also comes while background subagents still run), a
/// background subagent finishing (the subagent hooks track that), auth, quota and elicitation results, plugin notices.
const NEEDS_USER: [&str; 4] =
    ["permission_prompt", "elicitation_dialog", "elicitation_url_dialog", "agent_needs_input"];
/// The idle reminder's text, for Claude versions that do not send `notification_type`.
const IDLE_MESSAGE: &str = "Claude is waiting for your input";

/// The folder Claude Code keeps its config in: `CLAUDE_CONFIG_DIR` when it is set (and non-empty),
/// else `~/.claude`. `None` without a home folder.
pub fn config_dir(env: Option<&OsStr>, home: Option<PathBuf>) -> Option<PathBuf> {
    match env.filter(|d| !d.to_string_lossy().trim().is_empty()) {
        Some(dir) => Some(PathBuf::from(dir)),
        None => home.map(|h| h.join(".claude")),
    }
}

/// `settings.json` in Claude's config folder (`$CLAUDE_CONFIG_DIR`, else `~/.claude`); `None` without a home folder
/// or when `ai::ISOLATED_ENV` is set (tests that run the real binary must never install, upgrade or remove the user's
/// hooks).
pub fn settings_path() -> Option<PathBuf> {
    settings_file(crate::ai::isolated(), std::env::var_os("CLAUDE_CONFIG_DIR").as_deref(), dirs::home_dir())
}

pub(super) fn settings_file(isolated: bool, env: Option<&OsStr>, home: Option<PathBuf>) -> Option<PathBuf> {
    if isolated {
        return None;
    }
    config_dir(env, home).map(|dir| dir.join("settings.json"))
}

/// Session-only hooks file in NOBLE's data folder (`<data>/claude-hooks.json`), passed to Claude with `--settings`.
pub fn session_hooks_path(data: &Path) -> PathBuf {
    data.join("claude-hooks.json")
}

/// The JSON content of NOBLE's session-only Claude hooks file: the same events and `noble hook <arg>` commands as
/// [`install`] writes.
pub fn session_hooks_content(base: &str) -> String {
    let mut hooks = serde_json::Map::new();
    for &(event, arg) in &EVENTS {
        hooks.insert(
            event.to_string(),
            json!([{ "hooks": [{ "type": "command", "command": format!("{base} hook {arg}") }] }]),
        );
    }
    let text = serde_json::to_string_pretty(&json!({ "hooks": hooks })).unwrap_or_default();
    text + "\n"
}

/// Ensures `<data>/claude-hooks.json` holds the current session hooks, rewriting it only when its content changed.
/// Written through `store::write_text` (private 0700 folder, 0600 file on Unix, atomic rename).
pub fn write_session_hooks(data: &Path, base: &str) -> Result<PathBuf, String> {
    let path = session_hooks_path(data);
    let content = session_hooks_content(base);
    if std::fs::read_to_string(&path).ok().as_deref() == Some(content.as_str()) {
        return Ok(path);
    }
    crate::store::write_text(&path, &content).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Known `claude` subcommands that do not start a normal interactive session with `--settings`.
const SUBCOMMANDS: &[&str] = &[
    "accept-program",
    "agents",
    "attach",
    "auth",
    "auto-mode",
    "config",
    "doctor",
    "gateway",
    "import",
    "install",
    "kill",
    "login",
    "logout",
    "logs",
    "mcp",
    "migrate-installer",
    "plugin",
    "plugins",
    "purge",
    "remote-control",
    "respawn",
    "rm",
    "setup-token",
    "stop",
    "ultrareview",
    "update",
    "upgrade",
];

/// Splits a command line into its first word (preserving quotes around a path with spaces, and an optional leading
/// `& ` from PowerShell) and the rest of the line after it.
fn split_program_token(command: &str) -> (&str, &str) {
    let s = command.trim();
    let bytes = s.as_bytes();
    let mut i = 0;
    if s.starts_with('&') && bytes.get(1).is_some_and(u8::is_ascii_whitespace) {
        i = 1;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
    }
    if let Some(&q) = bytes.get(i).filter(|&&b| b == b'\'' || b == b'"') {
        i += 1;
        while i < bytes.len() {
            if bytes[i] == q {
                if q == b'\'' && bytes.get(i + 1) == Some(&b'\'') {
                    i += 2;
                    continue;
                }
                i += 1;
                break;
            }
            i += 1;
        }
    } else {
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
    }
    (&s[..i], s[i..].trim_start())
}

/// Whether `command`'s program word really is the `claude` executable (`claude`, `/usr/bin/claude`, `claude.exe`,
/// `claude.cmd`), not a wrapper script or a shell line that merely mentions `claude`.
pub fn is_claude_program(command: &str) -> bool {
    let program = crate::ai::program_word(command);
    let Some(name) = program.rsplit(['/', '\\']).next() else { return false };
    let lower = name.to_ascii_lowercase();
    let stem =
        [".exe", ".cmd", ".bat", ".com", ".ps1"].iter().find_map(|ext| lower.strip_suffix(ext)).unwrap_or(&lower);
    stem == "claude"
}

/// Whether `command` can safely take `--settings <file>` for session hooks:
/// - the program word really is `claude`;
/// - there is no subcommand (`claude attach`, `claude doctor`, …);
/// - it does not already pass `--settings`, `--bare`, `--safe-mode`, `--help`/`-h` or `--version`/`-v`.
pub fn eligible_for_session_hooks(command: &str) -> bool {
    if !is_claude_program(command) {
        return false;
    }
    let (_, rest) = split_program_token(command);
    if rest.is_empty() {
        return true;
    }
    let words: Vec<&str> = rest.split_whitespace().collect();
    if !words[0].starts_with('-') {
        return false;
    }
    let mut prev_takes_value = false;
    for &word in &words {
        if word == "--" {
            break;
        }
        let flag = word.split('=').next().unwrap_or(word);
        if matches!(flag, "--settings" | "--bare" | "--safe-mode" | "-h" | "--help" | "-v" | "--version") {
            return false;
        }
        if !word.starts_with('-') && !prev_takes_value && SUBCOMMANDS.contains(&word) {
            return false;
        }
        prev_takes_value = word.starts_with('-')
            && !word.contains('=')
            && !matches!(
                word,
                "-c" | "--continue"
                    | "--verbose"
                    | "--dangerously-skip-permissions"
                    | "--allow-dangerously-skip-permissions"
                    | "--brief"
                    | "--chrome"
                    | "--tmux"
                    | "--restricted"
                    | "--bg"
                    | "--background"
            );
    }
    true
}

/// Inserts `--settings <file>` (quoted for `shell`) right after the `claude` program word so it comes before any
/// options and any positional duel prompt (`--settings` takes exactly one value). `None` when `command` is not
/// eligible or `shell` cannot pass the path safely (e.g. `%` in cmd.exe, or WSL).
pub fn with_session_hooks(command: &str, settings_file: &Path, shell: &crate::term::pane::ShellSpec) -> Option<String> {
    if !eligible_for_session_hooks(command) || shell.is_wsl() {
        return None;
    }
    let path = settings_file.to_str()?;
    let quoted = shell.quote_arg(path)?;
    let (program, rest) = split_program_token(command);
    if rest.is_empty() {
        Some(format!("{program} --settings {quoted}"))
    } else {
        Some(format!("{program} --settings {quoted} {rest}"))
    }
}

/// The message a Claude payload leaves on the pane's record: `None` when the event is not recorded at all (the
/// reminders that ask nothing of the user). A permission prompt names its tool ("Claude asks to run Bash"), a
/// question is "Claude asks a question", a failed turn says why; other texts are kept as Claude wrote them.
pub fn record_message(event: &str, input: &Value) -> Option<Option<String>> {
    let text = field(input, "message");
    let message = match event {
        NOTIFICATION => {
            let kind = field(input, "notification_type");
            // A payload without a type (older Claude) is quiet only when its text is the idle reminder's.
            let quiet = match kind {
                Some(k) => !NEEDS_USER.contains(&k),
                None => text == Some(IDLE_MESSAGE),
            };
            if quiet {
                return None;
            }
            match kind {
                Some("permission_prompt") => Some(match tool_name(input, text) {
                    Some(tool) => format!("Claude asks to run {tool}"),
                    None => text.unwrap_or_default().to_string(),
                })
                .filter(|m| !m.is_empty()),
                Some("elicitation_dialog") => Some("Claude asks a question".to_string()),
                _ => text.map(str::to_string),
            }
        }
        PERMISSION_REQUEST => Some(match tool_name(input, text) {
            Some(tool) => format!("Claude asks to run {tool}"),
            None => "Claude asks for permission".to_string(),
        }),
        STOP_FAILURE => {
            field(input, "error").filter(|e| !e.is_empty()).map(|e| format!("Claude stopped with an error: {e}"))
        }
        // A compaction (`source` "compact", automatic or `/compact`) can come in the middle of a turn: the agent is
        // still working, so the pane keeps its record. The other sources (startup, resume, clear, fork) start one.
        SESSION_START if field(input, "source") == Some("compact") => return None,
        _ => text.map(str::to_string),
    };
    Some(message.map(|m| crate::util::truncate(&m, 120)))
}

/// The tool a permission prompt asks about: the payload's `tool_name`, else the name the text gives
/// ("Claude needs your permission to use Bash").
fn tool_name<'a>(input: &'a Value, text: Option<&'a str>) -> Option<&'a str> {
    field(input, "tool_name")
        .filter(|t| !t.is_empty())
        .or_else(|| text?.split_once("permission to use ").map(|(_, t)| t.trim()).filter(|t| !t.is_empty()))
}

/// Are the hooks installed for every event? An unreadable or unparseable settings file counts as not installed.
pub fn is_installed(path: &Path) -> bool {
    installed_state(path).unwrap_or(false)
}

/// `is_installed`, but a settings file that cannot be read or parsed is an error (`noble doctor` reports it as
/// unknown). Read-only: the file is never written here.
pub fn installed_state(path: &Path) -> Result<bool, String> {
    groups_installed(path, &EVENTS)
}

/// Adds the missing hooks; touches neither other settings nor other hooks.
pub fn install(path: &Path, base: &str) -> Result<(), String> {
    groups_install(path, &EVENTS, |_, arg| json!({ "type": "command", "command": format!("{base} hook {arg}") }))
}

/// Startup: when the hooks of an older NOBLE are installed, adds the events added since
/// (with the same command) so existing users need not turn the setting off and on.
/// Does nothing when no NOBLE hook is installed or all of them already are.
pub fn upgrade(path: &Path) -> Result<(), String> {
    let Some(base) = groups_base(path, &EVENTS)? else { return Ok(()) };
    if is_installed(path) {
        return Ok(());
    }
    install(path, &requote(&base))
}

/// The base of an older install, quoted the way this build quotes it (an install from before the quoting
/// fix used double quotes, which expand `$`). A bare `noble` from PATH stays bare.
fn requote(base: &str) -> String {
    let base = base.trim();
    // Undo the quoting first: a single-quoted base (this build's form on Unix) writes a `'` in the path as `'\''`,
    // which must not be quoted again.
    let raw = if let Some(inner) = base.strip_prefix('\'').and_then(|b| b.strip_suffix('\'')) {
        inner.replace(r"'\''", "'")
    } else {
        base.trim_matches('"').to_string()
    };
    if raw == "noble" { raw } else { quote_for_shell(&raw) }
}

/// Removes the hooks NOBLE added; also deletes lists left empty. A matcher group that holds NOBLE's hook
/// next to the user's own hooks keeps the user's hooks: only NOBLE's entries leave it, and the group goes
/// when nothing is left in it.
pub fn uninstall(path: &Path) -> Result<(), String> {
    groups_uninstall(path, &EVENTS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::{Agent, HOOK_ARGS, is_noble_hook, read_records, run_cli};

    /// An upgrade quotes the base of the existing hooks once: a `'` in the path (`/home/o'brien`), already written
    /// as `'\''` in this build's form, stays the same path; the older double-quoted form is requoted.
    #[test]
    fn requote_keeps_a_quoted_apostrophe() {
        let program = if cfg!(windows) { r"C:\Users\o'brien\noble.exe" } else { "/home/o'brien/bin/noble" };
        let base = quote_for_shell(program);
        assert_eq!(requote(&base), base);
        assert_eq!(requote(&format!("\"{program}\"")), base);
        assert_eq!(requote("noble"), "noble");
    }

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("noble-claude-hooks-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The first backup (the user's original file) survives later writes.
    #[test]
    fn backup_is_written_only_once() {
        let dir = temp("backup");
        let file = dir.join("settings.json");
        std::fs::write(&file, "{\"theme\": \"dark\"}").unwrap();
        install(&file, "noble").unwrap();
        uninstall(&file).unwrap();
        let bak = std::fs::read_to_string(dir.join("settings.json.noble-bak")).unwrap();
        assert_eq!(bak, "{\"theme\": \"dark\"}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A settings file with comments and a trailing comma (hand-edited, JSONC) is read: NOBLE's hooks go in, the
    /// user's settings stay, the file is then plain JSON and the backup holds the original text, comments included.
    #[test]
    fn install_reads_a_file_with_comments_and_trailing_commas() {
        let dir = temp("jsonc");
        let file = dir.join("settings.json");
        let original = "{\n  // my model\n  \"model\": \"opus\", /* keep */\n  \"url\": \"http://x//y\",\n}\n";
        std::fs::write(&file, original).unwrap();
        install(&file, "noble").unwrap();
        assert!(is_installed(&file));
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["model"], "opus");
        assert_eq!(v["url"], "http://x//y");
        assert_eq!(std::fs::read_to_string(dir.join("settings.json.noble-bak")).unwrap(), original);
        // The backup stays the original although it is not plain JSON: a second write does not replace it.
        uninstall(&file).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("settings.json.noble-bak")).unwrap(), original);
        assert!(!is_installed(&file));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn install_keeps_other_settings_and_is_idempotent() {
        let dir = temp("install");
        let file = dir.join("settings.json");
        std::fs::write(
            &file,
            r#"{ "model": "opus", "hooks": { "Stop": [ { "hooks": [ { "type": "command", "command": "say done" } ] } ] } }"#,
        )
        .unwrap();
        assert!(!is_installed(&file));
        install(&file, "noble").unwrap();
        install(&file, "noble").unwrap();
        assert!(is_installed(&file));
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["model"], "opus");
        // The user's key order is kept (`model` stays before `hooks`).
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.find("\"model\"").unwrap() < text.find("\"hooks\"").unwrap(), "{text}");
        let stop = v["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(stop.len(), 2, "user hook kept, ours added once");
        assert_eq!(stop[1]["hooks"][0]["command"], "noble hook stop");
        assert_eq!(v["hooks"]["PermissionRequest"][0]["hooks"][0]["command"], "noble hook permission-request");
        assert_eq!(v["hooks"]["StopFailure"][0]["hooks"][0]["command"], "noble hook stop-failure");
        assert!(dir.join("settings.json.noble-bak").exists());
        uninstall(&file).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["hooks"]["Stop"].as_array().unwrap().len(), 1);
        assert!(v["hooks"].get("Notification").is_none());
        assert!(!is_installed(&file));
        // A UTF-8 BOM (PowerShell 5, Notepad) does not make the file unreadable.
        std::fs::write(&file, "\u{feff}{ \"model\": \"opus\" }").unwrap();
        install(&file, "noble").unwrap();
        assert!(is_installed(&file));
        // Never writes to a corrupt file.
        std::fs::write(&file, "{ not json").unwrap();
        assert!(install(&file, "noble").is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ not json");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Only the notifications that ask the user are recorded; they keep a text that says what they ask. Every
    /// other type leaves the record alone, so a notice after an answer does not bring "needs you" back.
    #[test]
    fn only_real_notifications_are_recorded() {
        let data = temp("quiet");
        let hook = |event: &str, stdin: &str| run_cli(Agent::Claude, event, stdin, &data, Some("42"), Some("3"));
        let event = || read_records(&data, 42)[&3].event.clone();
        hook("stop", "{}");
        hook("notification", r#"{"notification_type":"idle_prompt","message":"Claude is waiting for your input"}"#);
        assert_eq!(event(), "stop");
        hook("notification", r#"{"message":"Claude is waiting for your input"}"#); // older Claude
        assert_eq!(event(), "stop");
        hook("notification", r#"{"notification_type":"agent_completed","message":"Agent finished"}"#);
        assert_eq!(event(), "stop");
        hook(
            "notification",
            r#"{"notification_type":"permission_prompt","message":"Claude needs your permission to use Bash","agent_id":"agent-001"}"#,
        );
        assert_eq!(event(), "notification");
        assert_eq!(read_records(&data, 42)[&3].message.as_deref(), Some("Claude asks to run Bash"));
        hook("notification", r#"{"notification_type":"elicitation_dialog","message":"Which branch?"}"#);
        assert_eq!(read_records(&data, 42)[&3].message.as_deref(), Some("Claude asks a question"));
        // Notices after the user answered (and every other type) leave that record alone.
        let kinds = [
            "elicitation_complete",
            "elicitation_response",
            "auth_success",
            "auth_storage_failure",
            "quota_auto_resume_fired",
            "quota_auto_resume_stale",
            "quota_auto_resume_disabled",
            "plugin_notification",
            "some_future_type",
        ];
        for kind in kinds {
            hook("notification", &format!(r#"{{"notification_type":"{kind}","message":"A notice"}}"#));
            assert_eq!(read_records(&data, 42)[&3].message.as_deref(), Some("Claude asks a question"), "{kind}");
        }
        hook("notification", r#"{"notification_type":"agent_needs_input","message":"Pick a repo"}"#);
        assert_eq!(read_records(&data, 42)[&3].message.as_deref(), Some("Pick a repo"));
        hook("notification", r#"{"notification_type":"elicitation_url_dialog","message":"Open the link"}"#);
        assert_eq!(read_records(&data, 42)[&3].message.as_deref(), Some("Open the link"));
        let _ = std::fs::remove_dir_all(&data);
    }

    /// A permission request names its tool, a failed turn says why, and each keeps its own event.
    #[test]
    fn permission_requests_and_failed_turns_are_recorded() {
        let data = temp("a2");
        let hook = |event: &str, stdin: &str| run_cli(Agent::Claude, event, stdin, &data, Some("42"), Some("3"));
        let rec = || read_records(&data, 42)[&3].clone();
        hook("permission-request", r#"{"tool_name":"Bash","tool_input":{"command":"ls"}}"#);
        let r = rec();
        assert_eq!(r.event, "permission-request");
        assert_eq!(r.message.as_deref(), Some("Claude asks to run Bash"));
        hook("permission-request", "{}");
        assert_eq!(rec().message.as_deref(), Some("Claude asks for permission"));
        hook("stop-failure", r#"{"error":"rate_limit"}"#);
        let r = rec();
        assert_eq!(r.event, "stop-failure");
        assert_eq!(r.message.as_deref(), Some("Claude stopped with an error: rate_limit"));
        hook("stop-failure", "{}");
        assert_eq!(rec().message, None, "no reason given: the notice falls back to its own text");
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn record_message_table() {
        let msg = |event: &str, json: &str| record_message(event, &serde_json::from_str(json).unwrap());
        // The permission prompt's tool comes from the payload, else from the text.
        assert_eq!(
            msg("notification", r#"{"notification_type":"permission_prompt","tool_name":"Edit"}"#),
            Some(Some("Claude asks to run Edit".into()))
        );
        assert_eq!(
            msg(
                "notification",
                r#"{"notification_type":"permission_prompt","message":"Claude needs your permission to use Read"}"#
            ),
            Some(Some("Claude asks to run Read".into()))
        );
        // A prompt without a tool keeps its text; without any text it has none.
        assert_eq!(
            msg("notification", r#"{"notification_type":"permission_prompt","message":"Approve this?"}"#),
            Some(Some("Approve this?".into()))
        );
        assert_eq!(msg("notification", r#"{"notification_type":"permission_prompt"}"#), Some(None));
        // Other events keep their message as before.
        assert_eq!(msg("prompt", r#"{"message":"  hi  "}"#), Some(Some("hi".into())));
        assert_eq!(msg("stop", "{}"), Some(None));
        // The reminders are not recorded at all.
        assert_eq!(msg("notification", r#"{"notification_type":"idle_prompt"}"#), None);
        assert_eq!(msg("notification", r#"{"message":"Claude is waiting for your input"}"#), None);
        // Only the types that ask the user are recorded; every other type is quiet, known or not.
        assert_eq!(msg("notification", r#"{"notification_type":"auth_success","message":"Logged in"}"#), None);
        assert_eq!(msg("notification", r#"{"notification_type":"plugin_notification","message":"x"}"#), None);
        assert_eq!(msg("notification", r#"{"notification_type":"future_type","message":"x"}"#), None);
        assert_eq!(
            msg("notification", r#"{"notification_type":"agent_needs_input","message":"Pick one"}"#),
            Some(Some("Pick one".into()))
        );
        assert_eq!(
            msg("notification", r#"{"notification_type":"elicitation_url_dialog","message":"Open it"}"#),
            Some(Some("Open it".into()))
        );
        // A payload without a type keeps the needs-you record; only the idle reminder's text is quiet.
        assert_eq!(msg("notification", r#"{"message":"Needs you"}"#), Some(Some("Needs you".into())));
        // A long message is cut.
        let long = format!(r#"{{"message":"{}"}}"#, "x".repeat(300));
        assert_eq!(msg("prompt", &long).flatten().map(|m| m.chars().count()), Some(120));
    }

    /// The events added since the first release are in the table and the install; `upgrade` adds them to an
    /// older install with the same command.
    #[test]
    fn upgrade_adds_new_events_to_old_installs() {
        let dir = temp("upgrade");
        let file = dir.join("settings.json");
        let base = r#""C:\Tools\noble.exe""#;
        let mut hooks = serde_json::Map::new();
        for (event, arg) in &EVENTS[..5] {
            hooks.insert(
                event.to_string(),
                json!([{ "hooks": [ { "type": "command", "command": format!("{base} hook {arg}") } ] }]),
            );
        }
        std::fs::write(&file, serde_json::to_string(&json!({ "hooks": hooks })).unwrap()).unwrap();
        assert!(!is_installed(&file));
        upgrade(&file).unwrap();
        assert!(is_installed(&file));
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        // The added event is written with this build's quoting (`requote`); the existing ones are untouched.
        let added = format!("{} hook subagent-stop", quote_for_shell(r"C:\Tools\noble.exe"));
        assert_eq!(v["hooks"]["SubagentStop"][0]["hooks"][0]["command"], added);
        let failure = format!("{} hook stop-failure", quote_for_shell(r"C:\Tools\noble.exe"));
        assert_eq!(v["hooks"]["StopFailure"][0]["hooks"][0]["command"], failure);
        assert_eq!(v["hooks"]["Stop"].as_array().unwrap().len(), 1, "existing hooks are not duplicated");
        uninstall(&file).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert!(v.get("hooks").is_none(), "uninstall removes the new events too: {v}");
        // Without NOBLE hooks nothing is written.
        let other = dir.join("other.json");
        std::fs::write(&other, r#"{ "model": "opus" }"#).unwrap();
        upgrade(&other).unwrap();
        assert_eq!(std::fs::read_to_string(&other).unwrap(), r#"{ "model": "opus" }"#);
        assert!(!is_installed(&other));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The executable's path may itself contain " hook ": the upgrade keeps the whole path
    /// as the command base instead of cutting it at the first match.
    #[test]
    fn upgrade_keeps_a_base_path_that_contains_hook() {
        let dir = temp("upgrade-path");
        let file = dir.join("settings.json");
        let base = r#""/opt/my hook tools/noble""#;
        let mut hooks = serde_json::Map::new();
        for (event, arg) in &EVENTS[..5] {
            hooks.insert(
                event.to_string(),
                json!([{ "hooks": [ { "type": "command", "command": format!("{base} hook {arg}") } ] }]),
            );
        }
        std::fs::write(&file, serde_json::to_string(&json!({ "hooks": hooks })).unwrap()).unwrap();
        upgrade(&file).unwrap();
        assert!(is_installed(&file));
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        // The events it adds carry the whole path (not cut at its " hook "), quoted for the shell.
        let added = format!("{} hook subagent-start", quote_for_shell("/opt/my hook tools/noble"));
        assert_eq!(v["hooks"]["SubagentStart"][0]["hooks"][0]["command"], added);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The base is one word for the shell that runs hooks: nothing in it expands, and a `'` survives.
    #[test]
    fn hook_base_is_quoted_for_the_shell() {
        if cfg!(windows) {
            // Windows: forward slashes, no quotes for a plain path, double quotes when it has a space (`windows_word`).
            assert_eq!(quote_for_shell(r"C:\Tools\noble.exe"), "C:/Tools/noble.exe");
            assert_eq!(quote_for_shell(r"C:\my tools\noble.exe"), r#""C:/my tools/noble.exe""#);
        } else {
            // Unix: single quotes, so `$`, backticks and backslashes stay literal.
            assert_eq!(quote_for_shell("/opt/a b/$X/`y`/noble"), "'/opt/a b/$X/`y`/noble'");
            assert_eq!(quote_for_shell("/o/it's/noble"), r"'/o/it'\''s/noble'");
        }
        let base = quote_for_shell("/o/it's/$HOME/noble");
        assert!(is_noble_hook(&json!({ "hooks": [ { "type": "command", "command": format!("{base} hook stop") } ] })));
        assert_eq!(requote("noble"), "noble");
        assert_eq!(requote(r#""/opt/$X/noble""#), quote_for_shell("/opt/$X/noble"));
    }

    /// An install written with double quotes (before this fix) gets the events it lacks in this build's form.
    #[test]
    fn upgrade_quotes_the_base_of_the_events_it_adds() {
        let dir = temp("upgrade-quote");
        let file = dir.join("settings.json");
        let legacy = r#""/opt/$X/noble""#;
        let mut hooks = serde_json::Map::new();
        for (event, arg) in &EVENTS[..5] {
            hooks.insert(
                event.to_string(),
                json!([{ "hooks": [ { "type": "command", "command": format!("{legacy} hook {arg}") } ] }]),
            );
        }
        std::fs::write(&file, serde_json::to_string(&json!({ "hooks": hooks })).unwrap()).unwrap();
        upgrade(&file).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        for (event, arg) in &EVENTS[5..] {
            let command = &v["hooks"][event][0]["hooks"][0]["command"];
            assert_eq!(command, &format!("{} hook {arg}", quote_for_shell("/opt/$X/noble")), "{event}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Uninstall leaves a file without NOBLE's hooks byte for byte as it is: not reformatted, no backup taken, and
    /// an empty `hooks` object of the user's kept.
    #[test]
    fn uninstall_leaves_a_file_without_nobles_hooks_alone() {
        let dir = temp("untouched");
        let file = dir.join("settings.json");
        for text in [
            "{\"hooks\":{\"Stop\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"say done\"}]}]},\"model\":\"x\"}",
            "{ \"hooks\": {} }",
        ] {
            std::fs::write(&file, text).unwrap();
            uninstall(&file).unwrap();
            assert_eq!(std::fs::read_to_string(&file).unwrap(), text);
            assert!(!file.with_extension("json.noble-bak").exists(), "no backup for a file that was not written");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Uninstall removes NOBLE's hook from a matcher group and nothing else: a group that also holds the user's
    /// own hook keeps it, and only a group left empty goes.
    #[test]
    fn uninstall_keeps_the_users_hooks_in_a_shared_group() {
        let dir = temp("shared-group");
        let file = dir.join("settings.json");
        let user = json!({ "hooks": [ { "type": "command", "command": "say done" } ] });
        let mine = json!({ "hooks": [ { "type": "command", "command": "noble hook stop" } ] });
        let shared = json!({ "matcher": "Bash", "hooks": [
            { "type": "command", "command": "say done" },
            { "type": "command", "command": "noble hook stop" },
        ] });
        let settings = json!({ "hooks": {
            "Stop": [ user.clone(), mine.clone(), shared ],
            "Notification": [ mine ],
        } });
        std::fs::write(&file, settings.to_string()).unwrap();
        uninstall(&file).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let stop = v["hooks"]["Stop"].as_array().unwrap();
        assert_eq!(
            stop,
            &vec![user, json!({ "matcher": "Bash", "hooks": [ { "type": "command", "command": "say done" } ] })]
        );
        assert!(v["hooks"].get("Notification").is_none(), "an empty list is removed");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A backup cut short by an interrupted plain copy (an older build) is taken again from the settings file
    /// while that file is still the original; the new backup is written in one step (no temp file left).
    #[test]
    fn a_truncated_backup_is_taken_again() {
        let dir = temp("backup-repair");
        let file = dir.join("settings.json");
        let original = "{ \"model\": \"opus\" }";
        std::fs::write(&file, original).unwrap();
        std::fs::write(dir.join("settings.json.noble-bak"), "{ \"mo").unwrap();
        install(&file, "noble").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("settings.json.noble-bak")).unwrap(), original);
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).collect();
        assert!(left.iter().all(|n| !n.to_string_lossy().ends_with(".tmp")), "{left:?}");
        // A good backup is never overwritten by a later write.
        install(&file, "noble").unwrap();
        uninstall(&file).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("settings.json.noble-bak")).unwrap(), original);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Every event of the table is a `noble hook` argument, and the table has no event twice.
    #[test]
    fn every_event_is_a_known_hook_argument() {
        for (_, arg) in EVENTS {
            assert!(HOOK_ARGS.contains(&arg), "{arg}");
        }
        let mut names: Vec<&str> = EVENTS.iter().map(|(e, _)| *e).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), EVENTS.len());
    }

    /// `CLAUDE_CONFIG_DIR` moves Claude's settings file when set (and non-empty); isolation still turns it off.
    #[test]
    fn claude_config_dir_moves_settings_path() {
        let home = Some(PathBuf::from("/home/me"));
        assert_eq!(settings_file(false, None, home.clone()), Some(PathBuf::from("/home/me/.claude/settings.json")));
        assert_eq!(
            settings_file(false, Some(OsStr::new("  ")), home.clone()),
            Some(PathBuf::from("/home/me/.claude/settings.json"))
        );
        assert_eq!(
            settings_file(false, Some(OsStr::new("/srv/claude")), home.clone()),
            Some(PathBuf::from("/srv/claude/settings.json"))
        );
        assert_eq!(
            settings_file(false, Some(OsStr::new("/srv/claude")), None),
            Some(PathBuf::from("/srv/claude/settings.json"))
        );
        assert_eq!(settings_file(false, None, None), None);
        assert_eq!(settings_file(true, Some(OsStr::new("/srv/claude")), home), None, "isolated");
    }

    /// Session hooks file holds every Claude hook event and is rewritten only when its content changes.
    #[test]
    fn session_hooks_file_writes_only_on_change() {
        let dir = temp("session-file");
        let path = write_session_hooks(&dir, "noble").unwrap();
        assert_eq!(path, session_hooks_path(&dir));
        assert!(is_installed(&path), "same structure as global install");
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(v["hooks"]["Stop"][0]["hooks"][0]["command"], "noble hook stop");
        assert_eq!(v["hooks"]["PermissionRequest"][0]["hooks"][0]["command"], "noble hook permission-request");
        // Mark an older mtime, call again with the same base: the file is not rewritten.
        let before = std::fs::metadata(&path).unwrap().modified().unwrap();
        let path2 = write_session_hooks(&dir, "noble").unwrap();
        assert_eq!(path2, path);
        assert_eq!(std::fs::metadata(&path).unwrap().modified().unwrap(), before, "unchanged content is not rewritten");
        // A different base updates the file.
        write_session_hooks(&dir, "noble-dev").unwrap();
        let v2: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(v2["hooks"]["Stop"][0]["hooks"][0]["command"], "noble-dev hook stop");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Only commands whose program word really is `claude` and that are not subcommands or already configured with
    /// `--settings`, `--bare` or `--safe-mode` receive session hooks; `--settings <file>` is quoted per shell and
    /// sits before options and positional duel prompts.
    #[test]
    fn session_hooks_command_eligibility_and_quoting() {
        use crate::term::pane::ShellSpec;
        let bash = ShellSpec::new("bash", vec![]);
        let pwsh = ShellSpec::new("pwsh", vec![]);
        let cmd = ShellSpec::new("cmd.exe", vec![]);
        let file = Path::new("/tmp/my noble/claude-hooks.json");

        assert_eq!(
            with_session_hooks("claude", file, &bash).as_deref(),
            Some("claude --settings '/tmp/my noble/claude-hooks.json'")
        );
        assert_eq!(
            with_session_hooks("claude --model opus --continue", file, &bash).as_deref(),
            Some("claude --settings '/tmp/my noble/claude-hooks.json' --model opus --continue")
        );
        assert_eq!(
            with_session_hooks(r"C:\Tools\claude.exe --resume abc", Path::new(r"C:\my dir\claude-hooks.json"), &pwsh)
                .as_deref(),
            Some(r"C:\Tools\claude.exe --settings 'C:\my dir\claude-hooks.json' --resume abc")
        );
        assert_eq!(
            with_session_hooks("claude", Path::new(r"C:\my dir\claude-hooks.json"), &cmd).as_deref(),
            Some("claude --settings \"C:\\my dir\\claude-hooks.json\"")
        );
        // Unsafe path for cmd.exe (`%` would expand): falls back to starting Claude as before.
        assert_eq!(with_session_hooks("claude", Path::new(r"C:\50%\claude-hooks.json"), &cmd), None);
        // Quoted program path with spaces keeps its quotes intact.
        assert_eq!(
            with_session_hooks("\"/opt/my tools/claude\" --model opus", file, &bash).as_deref(),
            Some("\"/opt/my tools/claude\" --settings '/tmp/my noble/claude-hooks.json' --model opus")
        );
        // Positional duel prompt sits after `--settings <file>`.
        let hooked = with_session_hooks("claude --model opus", file, &bash).unwrap();
        let duel = crate::duel::launch_line(&hooked, "fix the bug", &bash).unwrap();
        assert_eq!(duel, "claude --settings '/tmp/my noble/claude-hooks.json' --model opus 'fix the bug'");

        // Refused: subcommands, wrappers, other programs, and commands with --settings / --bare / --safe-mode.
        for skipped in [
            "codex",
            "bash -c claude",
            "cmd /c echo claude",
            "my-claude",
            "claude.sh",
            "FOO=1 claude",
            "claude attach 922d0aee",
            "claude doctor",
            "claude mcp list",
            "claude update",
            "claude --verbose attach 922d0aee",
            "claude --settings mine.json",
            "claude --settings=mine.json",
            "claude --bare",
            "claude --safe-mode",
            "claude --help",
            "claude -v",
        ] {
            assert_eq!(with_session_hooks(skipped, file, &bash), None, "must not alter: {skipped}");
        }
    }
}
