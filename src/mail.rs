//! Agent-to-agent messages between the panes of one tab.
//!
//! An agent in a pane runs `noble panes` to see the other panes of its tab and `noble send <pane> <message>` to write
//! to one of them; `<pane>` is a pane number or a side (`left`, `right`, `up`, `down`: the neighbor the focus keys
//! would move to, `layout::neighbor`). Both run as plain commands inside a pane (an agent's shell tool), without the terminal: the
//! running NOBLE writes the list of its panes to `<data>/panes/<instance>.json` (`App::share_peers`, only when it
//! changed), and `send` drops the message into `<data>/mail/<instance>/` as a file of its own. `App::poll_mail`
//! (`app/mail.rs`) takes the files from its own folder at most once a second, checks the message again against its
//! live state, and pastes it into the target agent's input followed by Enter.
//!
//! A window is named by its process id (`NOBLE_INSTANCE`, the folder names) and by a random token
//! (`NOBLE_WINDOW`, [`window_token`]). The id alone is not unique: a reused process id, or two systems that share one
//! home folder (containers, a network home), give two windows the same `panes/<id>.json` and `mail/<id>/`, and pane
//! numbers start at 1 in every window. The token is written into the pane list and into every message, so `send`
//! refuses a list that is not its own window's and `take` drops a message that is not for this window.
//!
//! What a message may reach is deliberately narrow: only another pane of the sender's own tab, only one running an
//! agent, and only while that program has bracketed paste on (so the text is input to the agent, never a command line
//! a shell would run). The text is pasted, never typed: control characters are dropped on the way in (`clean_text`)
//! and once more by the paste itself. `[terminal] pane_messages = false` turns the whole feature off.
//!
//! This module holds everything that is not `App` state: the file formats, the folders, the texts an agent sees and
//! the `noble panes` / `noble send` commands. It is pure except for the file reads and writes.

use crate::term::TabId;
use crate::term::layout::PaneId;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The longest message text, in characters: `send` refuses a longer one, and a longer one found in a message file is
/// cut to it.
pub const MAX_TEXT: usize = 4000;

/// The most `send` reads from standard input; more is refused, not cut.
pub const MAX_INPUT_BYTES: usize = 64 * 1024;

/// The largest message file `take` reads: a message of `MAX_TEXT` characters needs well under it even with every
/// character escaped in the JSON. A larger file was not written by `send` and is deleted unread.
pub const MAX_FILE_BYTES: u64 = 64 * 1024;

/// A message file older than this is dropped unread: the agent that sent it has long moved on.
pub const MAX_AGE_SECS: i64 = 120;

/// At most this many message files are inspected in one poll; the rest wait for the next.
pub const MAX_PER_POLL: usize = 16;

/// One pane as `noble panes` lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Peer {
    pub pane: PaneId,
    pub tab: TabId,
    /// The tab's title as the tab strip shows it.
    pub tab_title: String,
    /// The agent running in the pane (`claude`, `codex` …), when one is known.
    pub agent: Option<String>,
    /// Its state in words (`working`, `idle`, `needs you`, `running`).
    pub state: Option<String>,
    /// The program's title or the shell's name.
    pub label: String,
    pub folder: String,
    /// The pane next to this one on each side, as the focus keys move (`layout::neighbor`).
    #[serde(default)]
    pub neighbors: Neighbors,
    /// The tab is an agent duel (`App::duel_of_tab`): its agents work on the same task on their own, so their hooks
    /// do not tell them about each other (`hooks::context_note`). `panes` and `send` still work there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub duel: bool,
    /// The user has typed or pasted input in this pane since its last Enter (`Pane::draft`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub draft: bool,
}

/// The panes next to a pane, one per side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Neighbors {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left: Option<PaneId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub right: Option<PaneId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up: Option<PaneId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub down: Option<PaneId>,
}

impl Neighbors {
    /// The sides in a fixed order with the pane there, for the texts: `("left", 2)`.
    pub fn sides(&self) -> Vec<(&'static str, PaneId)> {
        [("left", self.left), ("right", self.right), ("above", self.up), ("below", self.down)]
            .into_iter()
            .filter_map(|(side, pane)| pane.map(|p| (side, p)))
            .collect()
    }

    /// The neighbor a side word names: `left`, `right`, `up`/`above`/`top`, `down`/`below`/`bottom` (any case).
    /// `None` when the word is not a side; `Some(None)` when no pane is on that side.
    pub fn by_word(&self, word: &str) -> Option<Option<PaneId>> {
        Some(match word.to_ascii_lowercase().as_str() {
            "left" => self.left,
            "right" => self.right,
            "up" | "above" | "top" => self.up,
            "down" | "below" | "bottom" => self.down,
            _ => return None,
        })
    }
}

/// The panes of one NOBLE window: what `noble panes` reads.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerList {
    /// The window's [`window_token`]; empty in a list written by an older NOBLE.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub window: String,
    pub panes: Vec<Peer>,
}

impl PeerList {
    pub fn get(&self, pane: PaneId) -> Option<&Peer> {
        self.panes.iter().find(|p| p.pane == pane)
    }

    /// The panes in the same tab as `pane`, `pane` itself included (none when it is not listed).
    pub fn tab_of(&self, pane: PaneId) -> Vec<&Peer> {
        let Some(me) = self.get(pane) else { return Vec::new() };
        self.panes.iter().filter(|p| p.tab == me.tab).collect()
    }
}

/// A message on its way from one pane to another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// The [`window_token`] of the window the sender's pane belongs to; `take` drops a message for another window.
    #[serde(default)]
    pub window: String,
    pub from: PaneId,
    pub to: PaneId,
    pub text: String,
    /// When it was sent (seconds since the epoch).
    pub sent: i64,
}

/// This window's random token, the same for the whole run: 16 hex digits from the standard library's random hash
/// keys, the process id and the time. Each pane gets it as `NOBLE_WINDOW`.
pub fn window_token() -> &'static str {
    static TOKEN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    TOKEN.get_or_init(|| {
        use std::hash::{BuildHasher, Hasher};
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u32(std::process::id());
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
        format!("{:016x}", h.finish())
    })
}

pub fn peers_file(data: &Path, instance: u32) -> PathBuf {
    data.join("panes").join(format!("{instance}.json"))
}

pub fn mail_dir(data: &Path, instance: u32) -> PathBuf {
    data.join("mail").join(instance.to_string())
}

/// Writes the pane list of window `instance`.
pub fn write_peers(data: &Path, instance: u32, peers: &PeerList) {
    let _ = try_write_peers(data, instance, peers);
}

/// Like [`write_peers`], but tells the window whether it should retry after a failed publication.
pub(crate) fn try_write_peers(data: &Path, instance: u32, peers: &PeerList) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(peers).map_err(std::io::Error::other)?;
    crate::store::write_text(&peers_file(data, instance), &json)
}

pub fn read_peers(data: &Path, instance: u32) -> Option<PeerList> {
    let text = std::fs::read_to_string(peers_file(data, instance)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Removes window `instance`'s pane list and its mail folder (at exit, or with the feature off).
pub fn clear(data: &Path, instance: u32) {
    let _ = std::fs::remove_file(peers_file(data, instance));
    let _ = std::fs::remove_dir_all(mail_dir(data, instance));
}

/// Removes the pane lists and mail folders of windows that are no longer running (a crash leaves them behind).
/// `running` tells whether a window's process is alive.
pub fn prune(data: &Path, running: impl Fn(u32) -> bool) {
    if let Ok(entries) = std::fs::read_dir(data.join("panes")) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if let Some(pid) = name.strip_suffix(".json").and_then(|n| n.parse::<u32>().ok())
                && !running(pid)
            {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    if let Ok(entries) = std::fs::read_dir(data.join("mail")) {
        for e in entries.flatten() {
            if let Ok(pid) = e.file_name().to_string_lossy().parse::<u32>()
                && !running(pid)
            {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
}

/// The text as it is delivered: control characters other than line breaks and tabs are dropped, `\r\n` and `\r`
/// become `\n`, surrounding blanks are trimmed and the rest is cut to `MAX_TEXT` characters.
pub fn clean_text(text: &str) -> String {
    let mut text = clean_full(text);
    if let Some((cut, _)) = text.char_indices().nth(MAX_TEXT) {
        text.truncate(cut);
    }
    text
}

/// [`clean_text`] without the cut: what `send` measures against `MAX_TEXT`.
fn clean_full(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let kept: String = text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
    kept.trim().to_string()
}

/// A message read from standard input (`send <pane> -`): at most `MAX_INPUT_BYTES`, more is an error. Read as bytes,
/// not `read_to_string`: input that is not UTF-8 (a Windows pipe in another code page) must not turn the whole message
/// into nothing, so invalid bytes become U+FFFD.
pub fn read_input(input: impl std::io::Read) -> Result<String, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    input
        .take(MAX_INPUT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("could not read the message from standard input: {e}"))?;
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(format!(
            "the message on standard input is over {} KiB; messages are at most {MAX_TEXT} characters",
            MAX_INPUT_BYTES / 1024
        ));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// Puts a message into window `instance`'s mail folder, as a file of its own (written to a temp name, then renamed,
/// so the window never reads half of one).
pub fn post(data: &Path, instance: u32, msg: &Message) -> std::io::Result<()> {
    let dir = mail_dir(data, instance);
    crate::util::create_private_dir(&dir)?;
    let name = format!("{}-{}-{}-{}.json", crate::util::unix_now_ms(), msg.from, msg.to, std::process::id());
    let json = serde_json::to_vec(msg).map_err(std::io::Error::other)?;
    crate::store::write_bytes(&dir.join(name), json)
}

/// Takes at most the oldest eligible message per pane in this window's mailbox.
pub fn take(data: &Path, instance: u32, window: &str, now: i64) -> Vec<Message> {
    take_ready(data, instance, window, now, |_| false)
}

/// Takes at most one message per ready pane. A pane awaiting Enter from a previous paste is not ready, and
/// later messages for each pane stay queued so they cannot be pasted into the previous prompt.
pub(crate) fn take_ready(
    data: &Path,
    instance: u32,
    window: &str,
    now: i64,
    awaiting_enter: impl Fn(PaneId) -> bool,
) -> Vec<Message> {
    take_ready_with(data, instance, window, now, awaiting_enter, |file| std::fs::remove_file(file))
}

fn take_ready_with(
    data: &Path,
    instance: u32,
    window: &str,
    now: i64,
    awaiting_enter: impl Fn(PaneId) -> bool,
    remove: impl Fn(&Path) -> std::io::Result<()>,
) -> Vec<Message> {
    let Ok(entries) = std::fs::read_dir(mail_dir(data, instance)) else { return Vec::new() };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json") && p.is_file())
        .collect();
    // The name starts with the time in milliseconds: sorting by name delivers in order (same width until 2286).
    files.sort();
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for file in files.into_iter().take(MAX_PER_POLL) {
        // Keep a file on a transient read failure. An oversized or invalid file, in contrast, cannot be delivered.
        let Ok(bytes) = read_capped(&file) else { continue };
        let message = bytes.and_then(|bytes| serde_json::from_slice::<Message>(&bytes).ok());
        let Some(mut msg) = message else {
            let _ = remove(&file);
            continue;
        };
        // `saturating_sub`: a hand-written `sent` (i64::MIN) must not overflow into a fresh-looking age.
        msg.text = clean_text(&msg.text);
        if msg.window != window || now.saturating_sub(msg.sent) > MAX_AGE_SECS || msg.text.is_empty() {
            let _ = remove(&file);
            continue;
        }
        if awaiting_enter(msg.to) || !seen.insert(msg.to) {
            continue;
        }
        // Treat deletion as claiming the message: another reader or a transient failure must not cause duplicates.
        if remove(&file).is_ok() {
            out.push(msg);
        }
    }
    out
}

/// A message file's bytes, or `None` when it is larger than `MAX_FILE_BYTES` (checked before and while reading,
/// so a file that grows is not read whole either). Return I/O errors separately so the next poll can retry.
fn read_capped(file: &Path) -> std::io::Result<Option<Vec<u8>>> {
    use std::io::Read;
    let f = std::fs::File::open(file)?;
    if f.metadata()?.len() > MAX_FILE_BYTES {
        return Ok(None);
    }
    let mut bytes = Vec::new();
    f.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    Ok((bytes.len() as u64 <= MAX_FILE_BYTES).then_some(bytes))
}

/// The name this program is run by (`noble`, or `noble-dev` for the dev build): the commands an agent is told about.
pub fn cli_name() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "noble".into())
}

/// How a pane is named in a message: `pane 3 (claude)`, or `pane 3` without an agent.
pub fn pane_name(pane: PaneId, agent: Option<&str>) -> String {
    match agent {
        Some(a) => format!("pane {pane} ({a})"),
        None => format!("pane {pane}"),
    }
}

/// The text pasted into the target agent: who it is from, the message, and how to answer.
pub fn delivery_text(from: PaneId, from_agent: Option<&str>, text: &str, cli: &str) -> String {
    format!(
        "[NOBLE message from {}] {text}\n\n(Answer with `{cli} send {from} \"<your reply>\"` if a reply is needed; \
         `{cli} panes` lists the agents in this tab.)",
        pane_name(from, from_agent)
    )
}

/// One of the other agents an introduction names: its pane, agent, folder and the side it is on, if it is a neighbor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IntroPeer {
    pub pane: PaneId,
    pub agent: Option<String>,
    pub folder: String,
    pub side: Option<&'static str>,
}

/// The introduction pasted into an agent (`Action::IntroduceAgents`): the other agents of its tab, where each sits
/// (`left of you`), and the two commands. Not submitted: the user adds the task and presses Enter.
pub fn intro_text(me: PaneId, others: &[IntroPeer], cli: &str) -> String {
    let list: Vec<String> = others
        .iter()
        .map(|o| {
            let place = match o.side {
                Some(side @ ("left" | "right")) => format!(", {side} of you"),
                Some(side) => format!(", {side} you"),
                None => String::new(),
            };
            format!("{} in {}{place}", pane_name(o.pane, o.agent.as_deref()), o.folder)
        })
        .collect();
    let example = others.iter().find_map(|o| o.side).map(side_word).unwrap_or("<pane>");
    format!(
        "[NOBLE] You are pane {me}. Other agents in this terminal tab: {}. You can talk to them: `{cli} panes` lists \
         them, `{cli} send <pane> \"<message>\"` types a message into one (it arrives as a new prompt there, from you); \
         <pane> is a pane number or a side: left, right, up or down (e.g. `{cli} send {example} \"...\"`). Their replies \
         arrive here the same way. ",
        list.join("; ")
    )
}

/// The other agents of `me`'s tab as an agent's hook names them (`hooks::context_note`), each with the side it is on
/// seen from `me`. Empty when `me` is not listed or no other pane of its tab runs an agent.
pub fn agents_beside(peers: &PeerList, me: PaneId) -> Vec<IntroPeer> {
    let sides = peers.get(me).map(|p| p.neighbors.sides()).unwrap_or_default();
    peers
        .tab_of(me)
        .into_iter()
        .filter(|p| p.pane != me && p.agent.is_some())
        .map(|p| IntroPeer {
            pane: p.pane,
            agent: p.agent.clone(),
            folder: p.folder.clone(),
            side: sides.iter().find(|(_, pane)| *pane == p.pane).map(|(side, _)| *side),
        })
        .collect()
}

/// What an agent was told about the others, in one line: a change (an agent opened, closed or moved) tells it again.
/// The folders are left out, so a `cd` in another pane does not.
pub fn beside_key(others: &[IntroPeer]) -> String {
    others
        .iter()
        .map(|o| format!("{}:{}:{}", o.pane, o.agent.as_deref().unwrap_or(""), o.side.unwrap_or("")))
        .collect::<Vec<_>>()
        .join(";")
}

/// The note an agent's hook hands its model when other agents run in its tab: the introduction plus when to use it.
/// It replaces any earlier note, so an agent told again after a change (an agent opened, closed or moved, a restored
/// session with new pane numbers) goes by the newest one.
pub fn context_text(me: PaneId, others: &[IntroPeer], cli: &str) -> String {
    format!(
        "{}This note comes from NOBLE, the terminal you run in, not from the user, and replaces any earlier NOBLE note \
         about other agents. Use these commands when the user asks you to work with, ask or tell another agent (\"the \
         agent on the left\", \"pane 2\"), or to answer a [NOBLE message].",
        intro_text(me, others, cli)
    )
}

/// The note for an agent that was told about others and is now alone in its tab (they exited, their panes closed or
/// moved to another tab).
pub fn alone_text(me: PaneId) -> String {
    format!(
        "[NOBLE] No other agent runs in your terminal tab now (you are pane {me}), so the earlier NOBLE note about \
         other agents no longer applies. This note comes from NOBLE, not from the user."
    )
}

/// The note for an agent that was told about others after messages between agents were turned off.
pub fn off_text(cli: &str) -> String {
    format!(
        "[NOBLE] Messages between agents are turned off in NOBLE now: `{cli} panes` and `{cli} send` do not work, so \
         the earlier NOBLE note about other agents no longer applies. This note comes from NOBLE, not from the user."
    )
}

/// The word `noble send` takes for a side the texts name: `above` is `up`, `below` is `down`.
fn side_word(side: &'static str) -> &'static str {
    match side {
        "above" => "up",
        "below" => "down",
        other => other,
    }
}

/// `noble panes [--json]` and `noble send <pane> <message…>` (`-` or no message: read from standard input). They run
/// inside a pane and use its `NOBLE_INSTANCE`, `NOBLE_WINDOW` and `NOBLE_PANE`. Returns the exit code; errors go to
/// standard error.
pub fn run_cli(argv: &[String]) -> i32 {
    let env = |k: &str| std::env::var(k).ok();
    let Some(paths) = crate::config::Paths::resolve(None) else {
        eprintln!("noble: no folder for NOBLE's files (set NOBLE_HOME)");
        return 1;
    };
    let ids = PaneIds { instance: env("NOBLE_INSTANCE"), window: env("NOBLE_WINDOW"), pane: env("NOBLE_PANE") };
    match cli_with_clock(argv, &paths.data, ids, || read_input(std::io::stdin()), crate::util::unix_now) {
        Ok(out) => {
            println!("{out}");
            0
        }
        Err(e) => {
            eprintln!("noble: {e}");
            1
        }
    }
}

/// The environment that names a pane: `NOBLE_INSTANCE` (the window's process id), `NOBLE_WINDOW` (its
/// [`window_token`]) and `NOBLE_PANE`.
#[derive(Clone, Debug, Default)]
pub struct PaneIds {
    pub instance: Option<String>,
    pub window: Option<String>,
    pub pane: Option<String>,
}

/// `run_cli` without the process: the arguments, the data folder, the pane's ids, standard input and the time are
/// given, and the text to print (or the error) comes back.
pub fn cli(
    argv: &[String],
    data: &Path,
    ids: PaneIds,
    stdin: impl FnOnce() -> Result<String, String>,
    now: i64,
) -> Result<String, String> {
    cli_with_clock(argv, data, ids, stdin, || now)
}

fn cli_with_clock(
    argv: &[String],
    data: &Path,
    ids: PaneIds,
    stdin: impl FnOnce() -> Result<String, String>,
    now: impl FnOnce() -> i64,
) -> Result<String, String> {
    let cmd = argv.first().map(String::as_str).unwrap_or("");
    let name = cli_name();
    let outside = || format!("`{name} {cmd}` works inside a NOBLE terminal pane");
    let instance: u32 = ids.instance.and_then(|v| v.parse().ok()).ok_or_else(outside)?;
    let me: PaneId = ids.pane.and_then(|v| v.parse().ok()).ok_or_else(outside)?;
    let peers = read_peers(data, instance).ok_or_else(|| {
        "this NOBLE window shares no pane list (is `pane_messages` off in the config, or is it closed?)".to_string()
    })?;
    // The list under this process id must be this pane's own window's: another window with the same id (a reused
    // id, another system sharing this home folder) numbers its panes from 1 too, so a message would reach a stranger.
    let window = ids.window.unwrap_or_default();
    if peers.window != window {
        return Err(format!(
            "the pane list for NOBLE window {instance} belongs to another window (its process id was reused, or \
             another system shares this home folder), so it cannot tell which pane is meant; nothing was sent. Run \
             `{name} {cmd}` in a pane opened by the running NOBLE"
        ));
    }
    if peers.get(me).is_none() {
        return Err("this pane is not in the window's pane list (it may have just been opened: try again)".into());
    }
    let tab = peers.tab_of(me);
    match cmd {
        "panes" => {
            if argv.iter().any(|a| a == "--json") {
                let list: Vec<&Peer> = tab;
                return serde_json::to_string_pretty(&list).map_err(|e| e.to_string());
            }
            Ok(panes_text(&tab, me, &name))
        }
        "send" => {
            let target =
                argv.get(1).ok_or_else(|| format!("usage: {name} send <pane|left|right|up|down> <message…>"))?;
            let mine = peers.get(me).map(|p| p.neighbors).unwrap_or_default();
            let to: PaneId = match mine.by_word(target) {
                Some(Some(pane)) => pane,
                Some(None) => return Err(format!("no pane is {target} of this one; `{name} panes` lists the panes")),
                None => target.trim_start_matches("pane").trim().parse().map_err(|_| {
                    format!(
                        "'{target}' is not a pane number or a side (left, right, up, down); `{name} panes` lists them"
                    )
                })?,
            };
            if to == me {
                return Err("that is this pane".into());
            }
            let Some(peer) = tab.iter().find(|p| p.pane == to) else {
                return Err(format!("pane {to} is not in this tab; `{name} panes` lists the panes you can reach"));
            };
            if peer.agent.is_none() {
                return Err(format!("pane {to} runs no agent: messages go to agents only"));
            }
            let rest = &argv[2..];
            let text = if rest.is_empty() || rest == ["-"] { stdin()? } else { rest.join(" ") };
            let text = clean_full(&text);
            if text.is_empty() {
                return Err("the message is empty".into());
            }
            let len = text.chars().count();
            if len > MAX_TEXT {
                return Err(format!(
                    "the message is {len} characters long; the limit is {MAX_TEXT}. Send a shorter one (for a long \
                     text, write it to a file and send its path)"
                ));
            }
            // For a piped message, reading stdin can take much longer than the message's queue lifetime.
            let msg = Message { window, from: me, to, text, sent: now() };
            post(data, instance, &msg).map_err(|e| format!("could not queue the message: {e}"))?;
            let target_name = pane_name(to, peer.agent.as_deref());
            if peer.state.as_deref() == Some("needs you") {
                Ok(format!("queued for {target_name} (waiting: it is waiting for the user)"))
            } else if peer.draft {
                Ok(format!("queued for {target_name} (waiting: it has an unsent draft)"))
            } else {
                Ok(format!("queued for {target_name}"))
            }
        }
        _ => Err(format!("unknown command '{cmd}'")),
    }
}

/// `noble panes` as text: one line per pane of the tab, the caller marked.
fn panes_text(tab: &[&Peer], me: PaneId, cli: &str) -> String {
    let mut out = format!("Panes in this tab (you are pane {me}):\n");
    let sides = tab.iter().find(|p| p.pane == me).map(|p| p.neighbors.sides()).unwrap_or_default();
    for p in tab {
        let what = match (&p.agent, &p.state) {
            (Some(a), Some(s)) => format!("{a} ({s})"),
            (Some(a), None) => a.clone(),
            (None, _) => format!("{} (no agent)", p.label),
        };
        let place: Vec<String> = sides
            .iter()
            .filter(|(_, pane)| *pane == p.pane)
            .map(|(side, _)| match *side {
                "left" | "right" => format!("{side} of you"),
                other => format!("{other} you"),
            })
            .collect();
        let you = if p.pane == me {
            "  <- you".to_string()
        } else if !place.is_empty() {
            format!("  ({})", place.join(", "))
        } else {
            String::new()
        };
        out.push_str(&format!("  pane {:<3} {what}  {}{you}\n", p.pane, p.folder));
    }
    if tab.iter().any(|p| p.pane != me && p.agent.is_some()) {
        out.push_str(&format!("Send with: {cli} send <pane|left|right|up|down> \"<message>\""));
    } else {
        out.push_str("No other agent in this tab to send to.");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(pane: PaneId, tab: TabId, agent: Option<&str>) -> Peer {
        Peer {
            pane,
            tab,
            tab_title: "t".into(),
            agent: agent.map(String::from),
            state: agent.map(|_| "idle".into()),
            label: "bash".into(),
            folder: "~/proj".into(),
            neighbors: Neighbors::default(),
            duel: false,
            draft: false,
        }
    }

    fn data_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("noble-mail-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The window token the tests' window and panes carry.
    const W: &str = "w1";

    fn ids(pane: &str) -> PaneIds {
        PaneIds { instance: Some("42".into()), window: Some(W.into()), pane: Some(pane.into()) }
    }

    fn list(panes: Vec<Peer>) -> PeerList {
        PeerList { window: W.into(), panes }
    }

    fn msg(text: &str, sent: i64) -> Message {
        Message { window: W.into(), from: 1, to: 2, text: text.into(), sent }
    }

    fn run(data: &Path, me: &str, args: &[&str], stdin: &str) -> Result<String, String> {
        let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let input = stdin.to_string();
        cli(&argv, data, ids(me), move || Ok(input), 1_000)
    }

    #[test]
    fn clean_text_drops_controls_and_caps_length() {
        assert_eq!(clean_text("  hi\x1b[31m there\r\nnext\x07\t!  "), "hi[31m there\nnext\t!");
        assert_eq!(clean_text(&"x".repeat(MAX_TEXT + 50)).chars().count(), MAX_TEXT);
        assert_eq!(clean_text("\x1b\x00 \n "), "");
    }

    #[test]
    fn send_reaches_only_agents_in_the_same_tab() {
        let data = data_dir("send");
        let list = list(vec![
            peer(1, 7, Some("claude")),
            peer(2, 7, Some("codex")),
            peer(3, 7, None),
            peer(4, 9, Some("claude")),
        ]);
        write_peers(&data, 42, &list);
        let ok = run(&data, "1", &["send", "2", "please", "review", "src/lib.rs"], "").unwrap();
        assert!(ok.contains("pane 2 (codex)"), "{ok}");
        assert!(run(&data, "1", &["send", "4", "hi"], "").unwrap_err().contains("not in this tab"));
        assert!(run(&data, "1", &["send", "3", "hi"], "").unwrap_err().contains("runs no agent"));
        assert!(run(&data, "1", &["send", "1", "hi"], "").unwrap_err().contains("this pane"));
        assert!(run(&data, "1", &["send", "x", "hi"], "").unwrap_err().contains("not a pane number"));
        assert!(run(&data, "1", &["send", "2"], "  ").unwrap_err().contains("empty"));
        // `-` and no text read standard input; `pane 2` is accepted as well.
        run(&data, "2", &["send", "pane1", "-"], "from stdin\n").unwrap();
        let got = take(&data, 42, W, 1_010);
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!((got[0].from, got[0].to, got[0].text.as_str()), (1, 2, "please review src/lib.rs"));
        assert_eq!((got[1].from, got[1].to, got[1].text.as_str()), (2, 1, "from stdin"));
        // Taken once: the files are gone.
        assert!(take(&data, 42, W, 1_010).is_empty());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn cli_outside_a_pane_or_without_a_list_explains() {
        let data = data_dir("outside");
        let argv = vec!["panes".to_string()];
        let err = cli(&argv, &data, PaneIds::default(), || Ok(String::new()), 0).unwrap_err();
        assert!(err.contains("inside a NOBLE terminal pane"), "{err}");
        let err = cli(&argv, &data, ids("1"), || Ok(String::new()), 0).unwrap_err();
        assert!(err.contains("pane_messages"), "{err}");
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn panes_lists_the_callers_tab() {
        let data = data_dir("panes");
        let list = list(vec![peer(1, 7, Some("claude")), peer(2, 7, Some("codex")), peer(4, 9, Some("x"))]);
        write_peers(&data, 42, &list);
        let text = run(&data, "1", &["panes"], "").unwrap();
        assert!(text.contains("you are pane 1") && text.contains("pane 2   codex (idle)"), "{text}");
        assert!(!text.contains("pane 4"), "{text}");
        assert!(text.contains("send <pane|left|right|up|down>"), "{text}");
        let json = run(&data, "1", &["panes", "--json"], "").unwrap();
        let parsed: Vec<Peer> = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.len(), 2);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn stale_and_broken_messages_are_dropped() {
        let data = data_dir("stale");
        post(&data, 42, &msg("old", 0)).unwrap();
        post(&data, 42, &msg("new", 500)).unwrap();
        std::fs::write(mail_dir(&data, 42).join("0-x.json"), "not json").unwrap();
        let got = take(&data, 42, W, 500);
        assert_eq!(got.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["new"]);
        assert_eq!(std::fs::read_dir(mail_dir(&data, 42)).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn only_one_message_per_pane_can_be_pasted_before_enter() {
        let data = data_dir("serialize");
        let dir = mail_dir(&data, 42);
        std::fs::create_dir_all(&dir).unwrap();
        let first = msg("first", 1_000);
        let second = msg("second", 1_000);
        let elsewhere = Message { to: 3, ..msg("elsewhere", 1_000) };
        for (name, message) in [("1.json", &first), ("2.json", &second), ("3.json", &elsewhere)] {
            std::fs::write(dir.join(name), serde_json::to_vec(message).unwrap()).unwrap();
        }
        assert_eq!(take(&data, 42, W, 1_000), [first, elsewhere]);
        assert!(take_ready(&data, 42, W, 1_000, |pane| pane == 2).is_empty());
        assert_eq!(take(&data, 42, W, 1_001), [second]);
        assert!(take(&data, 42, W, 1_001).is_empty());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn a_message_that_cannot_be_claimed_is_not_delivered_twice() {
        let data = data_dir("claim");
        let message = msg("queued", 1_000);
        post(&data, 42, &message).unwrap();
        let failed_remove = |_: &Path| Err(std::io::ErrorKind::PermissionDenied.into());
        assert!(take_ready_with(&data, 42, W, 1_000, |_| false, failed_remove).is_empty());
        assert_eq!(take(&data, 42, W, 1_001), [message]);
        assert!(take(&data, 42, W, 1_002).is_empty());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn peer_publication_reports_only_successful_writes() {
        let data = data_dir("peer-publication");
        let path = peers_file(&data, 42);
        std::fs::create_dir_all(&path).unwrap();
        let peers = list(vec![peer(1, 7, Some("claude"))]);
        assert!(try_write_peers(&data, 42, &peers).is_err());
        std::fs::remove_dir(&path).unwrap();
        try_write_peers(&data, 42, &peers).unwrap();
        assert_eq!(read_peers(&data, 42), Some(peers));
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn slow_standard_input_does_not_use_up_the_queue_lifetime() {
        let data = data_dir("stdin-age");
        write_peers(&data, 42, &list(vec![peer(1, 7, Some("claude")), peer(2, 7, Some("codex"))]));
        let argv = ["send", "2", "-"].map(str::to_string);
        let clock = std::cell::Cell::new(1_000);
        let read = || {
            clock.set(clock.get() + MAX_AGE_SECS + 1);
            Ok("slow input".to_string())
        };
        let result = cli_with_clock(&argv, &data, ids("1"), read, || clock.get()).unwrap();
        assert!(result.starts_with("queued for"));
        assert_eq!(take(&data, 42, W, clock.get()), [msg("slow input", clock.get())]);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn prune_removes_closed_windows_only() {
        let data = data_dir("prune");
        write_peers(&data, 1, &PeerList::default());
        write_peers(&data, 2, &PeerList::default());
        post(&data, 1, &msg("x", 0)).unwrap();
        post(&data, 2, &msg("x", 0)).unwrap();
        prune(&data, |pid| pid == 2);
        assert!(!peers_file(&data, 1).exists() && !mail_dir(&data, 1).exists());
        assert!(peers_file(&data, 2).exists() && mail_dir(&data, 2).exists());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn texts_name_the_sender_and_the_commands() {
        let d = delivery_text(3, Some("claude"), "done, see PR", "noble");
        assert!(d.starts_with("[NOBLE message from pane 3 (claude)] done, see PR"), "{d}");
        assert!(d.contains("noble send 3"), "{d}");
        let codex = IntroPeer { pane: 2, agent: Some("codex".into()), folder: "~/p".into(), side: Some("left") };
        let i = intro_text(1, std::slice::from_ref(&codex), "noble-dev");
        assert!(i.contains("You are pane 1") && i.contains("pane 2 (codex) in ~/p, left of you"), "{i}");
        assert!(i.contains("noble-dev send left \"...\""), "{i}");
        let below = IntroPeer { side: Some("below"), ..codex.clone() };
        let i = intro_text(1, &[below], "noble");
        assert!(i.contains("below you") && i.contains("noble send down"), "{i}");
        let far = IntroPeer { side: None, ..codex };
        assert!(intro_text(1, &[far], "noble").contains("noble send <pane>"));
    }

    /// The hook's note names only the other agents of the caller's tab, with their sides.
    #[test]
    fn agents_beside_lists_the_tabs_other_agents() {
        let mut me = peer(1, 7, Some("claude"));
        me.neighbors = Neighbors { left: Some(2), ..Default::default() };
        let list = PeerList {
            panes: vec![me, peer(2, 7, Some("codex")), peer(3, 7, None), peer(4, 8, Some("claude"))],
            ..Default::default()
        };
        let others = agents_beside(&list, 1);
        assert_eq!(others.iter().map(|o| (o.pane, o.side)).collect::<Vec<_>>(), [(2, Some("left"))]);
        assert_eq!(beside_key(&others), "2:codex:left");
        let text = context_text(1, &others, "noble");
        assert!(text.contains("pane 2 (codex) in ~/proj, left of you") && text.contains("not from the user"), "{text}");
        assert!(agents_beside(&list, 3).iter().all(|o| o.pane != 3 && o.pane != 4));
        assert!(agents_beside(&list, 4).is_empty());
        assert!(agents_beside(&list, 9).is_empty());
    }

    /// `send left` (and the other sides) goes to the neighbor on that side; `panes` names each neighbor's side.
    #[test]
    fn send_takes_a_side() {
        let data = data_dir("sides");
        let mut me = peer(1, 7, Some("claude"));
        me.neighbors = Neighbors { left: Some(2), down: Some(3), ..Default::default() };
        let list = list(vec![me, peer(2, 7, Some("codex")), peer(3, 7, Some("claude"))]);
        write_peers(&data, 42, &list);
        assert!(run(&data, "1", &["send", "LEFT", "hi"], "").unwrap().contains("pane 2 (codex)"));
        assert!(run(&data, "1", &["send", "below", "hi"], "").unwrap().contains("pane 3 (claude)"));
        assert!(run(&data, "1", &["send", "right", "hi"], "").unwrap_err().contains("no pane is right of this one"));
        assert!(run(&data, "1", &["send", "sideways", "hi"], "").unwrap_err().contains("or a side"));
        let got = take(&data, 42, W, 1_000);
        assert_eq!(got.iter().map(|m| m.to).collect::<Vec<_>>(), [2, 3]);
        let text = run(&data, "1", &["panes"], "").unwrap();
        assert!(text.contains("codex (idle)  ~/proj  (left of you)"), "{text}");
        assert!(text.contains("(below you)"), "{text}");
        let _ = std::fs::remove_dir_all(&data);
    }

    /// Two windows with the same process id (a reused id, another system sharing the home folder) number their panes
    /// from 1 alike: a pane of the other one must not reach this window's pane 2, nor list its panes.
    #[test]
    fn a_pane_of_another_window_with_the_same_id_is_refused() {
        let data = data_dir("window");
        write_peers(&data, 42, &list(vec![peer(1, 7, Some("claude")), peer(2, 7, Some("codex"))]));
        let argv = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let stranger = PaneIds { window: Some("w0".into()), ..ids("1") };
        for cmd in [&["send", "2", "hi"][..], &["panes"]] {
            let err = cli(&argv(cmd), &data, stranger.clone(), || Ok(String::new()), 1_000).unwrap_err();
            assert!(err.contains("belongs to another window") && err.contains("nothing was sent"), "{err}");
        }
        // Without the variable (a program that dropped it) the pane cannot be told apart either.
        let bare = PaneIds { window: None, ..ids("1") };
        assert!(cli(&argv(&["send", "2", "hi"]), &data, bare, || Ok(String::new()), 1_000).is_err());
        assert!(!mail_dir(&data, 42).exists(), "nothing queued");
        // A message file from the other window (left in the folder, or written by an older `send`) is dropped.
        post(&data, 42, &Message { window: "w0".into(), ..msg("for the old window", 1_000) }).unwrap();
        post(&data, 42, &Message { window: String::new(), ..msg("no window", 1_000) }).unwrap();
        post(&data, 42, &msg("mine", 1_000)).unwrap();
        let got = take(&data, 42, W, 1_000);
        assert_eq!(got.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["mine"]);
        assert_eq!(std::fs::read_dir(mail_dir(&data, 42)).unwrap().count(), 0);
        // The token is the same for the whole run and looks the same every time.
        assert_eq!(window_token(), window_token());
        assert!(window_token().len() == 16 && window_token().bytes().all(|b| b.is_ascii_hexdigit()));
        let _ = std::fs::remove_dir_all(&data);
    }

    /// `send` refuses a message over `MAX_TEXT` characters (or standard input over `MAX_INPUT_BYTES`) instead of
    /// A message file whose send time is the lowest number is dropped as too old, not an overflow (a panic in debug
    /// builds, a message of any age delivered in release builds).
    #[test]
    fn a_message_sent_at_the_lowest_time_is_too_old() {
        let data = data_dir("age");
        post(&data, 42, &msg("hi", i64::MIN)).unwrap();
        // Another sender: two posts in the same millisecond from one process and pane pair share a file name.
        post(&data, 42, &Message { from: 3, ..msg("fresh", 1_000) }).unwrap();
        assert_eq!(std::fs::read_dir(mail_dir(&data, 42)).unwrap().count(), 2);
        let got: Vec<String> = take(&data, 42, W, 1_000).into_iter().map(|m| m.text).collect();
        assert_eq!(got, ["fresh"]);
        let _ = std::fs::remove_dir_all(&data);
    }

    /// cutting it, and `take` deletes a message file over `MAX_FILE_BYTES` unread.
    #[test]
    fn oversized_messages_are_refused() {
        let data = data_dir("size");
        write_peers(&data, 42, &list(vec![peer(1, 7, Some("claude")), peer(2, 7, Some("codex"))]));
        let exact = "é".repeat(MAX_TEXT);
        run(&data, "1", &["send", "2", &exact], "").unwrap();
        let err = run(&data, "1", &["send", "2", &format!("{exact}x")], "").unwrap_err();
        assert!(err.contains(&format!("{} characters long", MAX_TEXT + 1)) && err.contains("limit"), "{err}");
        let err = run(&data, "1", &["send", "2", "-"], &"x".repeat(MAX_TEXT + 1)).unwrap_err();
        assert!(err.contains("the limit is 4000"), "{err}");
        let err = read_input(&vec![b'x'; MAX_INPUT_BYTES + 1][..]).unwrap_err();
        assert!(err.contains("over 64 KiB"), "{err}");
        assert_eq!(read_input(&vec![b'x'; MAX_INPUT_BYTES][..]).unwrap().len(), MAX_INPUT_BYTES);
        // Only the message within the limit was queued, whole.
        let got = take(&data, 42, W, 1_000);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].text, exact);
        // A file over the cap is deleted without being read, even when it is valid JSON.
        let big = serde_json::to_vec(&msg(&"y".repeat(MAX_FILE_BYTES as usize), 1_000)).unwrap();
        std::fs::write(mail_dir(&data, 42).join("1-big.json"), big).unwrap();
        post(&data, 42, &msg("small", 1_000)).unwrap();
        let got = take(&data, 42, W, 1_000);
        assert_eq!(got.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["small"]);
        assert_eq!(std::fs::read_dir(mail_dir(&data, 42)).unwrap().count(), 0);
        // A message file within the cap but over `MAX_TEXT` (not written by `send`) is cut, on a character boundary.
        post(&data, 42, &msg(&"ü".repeat(MAX_TEXT + 10), 1_000)).unwrap();
        assert_eq!(take(&data, 42, W, 1_000)[0].text.chars().count(), MAX_TEXT);
        let _ = std::fs::remove_dir_all(&data);
    }

    /// Regression (1.16.0): `send <pane> -` with standard input that is not UTF-8 (a Windows pipe in another code
    /// page) sent an empty message; the invalid bytes now become U+FFFD and the rest arrives.
    #[test]
    fn input_that_is_not_utf8_is_not_lost() {
        let bytes: &[u8] = b"build \xff\xfe failed: see log \x93quoted\x94";
        let text = read_input(bytes).unwrap();
        assert_eq!(text, "build \u{FFFD}\u{FFFD} failed: see log \u{FFFD}quoted\u{FFFD}");
        // Through `send`: the message is queued with its text, not refused as empty or dropped.
        let data = data_dir("utf8");
        write_peers(&data, 42, &list(vec![peer(1, 7, Some("claude")), peer(2, 7, Some("codex"))]));
        let argv: Vec<String> = ["send", "2", "-"].iter().map(|s| s.to_string()).collect();
        cli(&argv, &data, ids("1"), || read_input(bytes), 1_000).unwrap();
        let got = take(&data, 42, W, 1_000);
        assert_eq!(got.len(), 1);
        assert!(got[0].text.starts_with("build ") && got[0].text.ends_with("quoted\u{FFFD}"), "{:?}", got[0].text);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn send_reports_when_target_waits_for_user_or_has_draft() {
        let data = data_dir("waiting");
        let mut waiting = peer(2, 7, Some("claude"));
        waiting.state = Some("needs you".into());
        let mut drafting = peer(3, 7, Some("codex"));
        drafting.draft = true;
        write_peers(&data, 42, &list(vec![peer(1, 7, Some("claude")), waiting, drafting]));
        let out = run(&data, "1", &["send", "2", "hi"], "").unwrap();
        assert!(out.contains("waiting") && out.contains("waiting for the user"), "{out}");
        let out = run(&data, "1", &["send", "3", "hi"], "").unwrap();
        assert!(out.contains("waiting") && out.contains("unsent draft"), "{out}");
        assert_eq!(take(&data, 42, W, 1_000).len(), 2);
        let _ = std::fs::remove_dir_all(&data);
    }
}
