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

/// The longest message text kept, in characters; the rest is cut.
pub const MAX_TEXT: usize = 4000;

/// A message file older than this is dropped unread: the agent that sent it has long moved on.
pub const MAX_AGE_SECS: i64 = 120;

/// At most this many message files are taken in one poll; the rest wait for the next.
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
    pub from: PaneId,
    pub to: PaneId,
    pub text: String,
    /// When it was sent (seconds since the epoch).
    pub sent: i64,
}

pub fn peers_file(data: &Path, instance: u32) -> PathBuf {
    data.join("panes").join(format!("{instance}.json"))
}

pub fn mail_dir(data: &Path, instance: u32) -> PathBuf {
    data.join("mail").join(instance.to_string())
}

/// Writes the pane list of window `instance`.
pub fn write_peers(data: &Path, instance: u32, peers: &PeerList) {
    crate::store::write_json(&peers_file(data, instance), peers);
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
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let kept: String = text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).collect();
    kept.trim().chars().take(MAX_TEXT).collect()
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

/// Takes the messages waiting in window `instance`'s folder, oldest first: every file read is deleted, one that does
/// not parse or is older than `MAX_AGE_SECS` (by `now`) is dropped. At most `MAX_PER_POLL` are taken.
pub fn take(data: &Path, instance: u32, now: i64) -> Vec<Message> {
    let Ok(entries) = std::fs::read_dir(mail_dir(data, instance)) else { return Vec::new() };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "json") && p.is_file())
        .collect();
    // The name starts with the time in milliseconds: sorting by name delivers in order (same width until 2286).
    files.sort();
    let mut out = Vec::new();
    for file in files.into_iter().take(MAX_PER_POLL) {
        let text = std::fs::read_to_string(&file);
        let _ = std::fs::remove_file(&file);
        let Ok(text) = text else { continue };
        let Ok(mut msg) = serde_json::from_str::<Message>(&text) else { continue };
        if now - msg.sent > MAX_AGE_SECS {
            continue;
        }
        msg.text = clean_text(&msg.text);
        if !msg.text.is_empty() {
            out.push(msg);
        }
    }
    out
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
/// inside a pane and use its `NOBLE_INSTANCE` and `NOBLE_PANE`. Returns the exit code; errors go to standard error.
pub fn run_cli(argv: &[String]) -> i32 {
    let env = |k: &str| std::env::var(k).ok();
    let Some(paths) = crate::config::Paths::resolve(None) else {
        eprintln!("noble: no folder for NOBLE's files (set NOBLE_HOME)");
        return 1;
    };
    let stdin = || {
        use std::io::Read;
        // Bytes, not `read_to_string`: the 64 KiB cut can split a character, and input that is not UTF-8 (a Windows
        // pipe in another code page) must not turn the whole message into nothing.
        let mut bytes = Vec::new();
        let _ = std::io::stdin().take(64 * 1024).read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    };
    match cli(argv, &paths.data, env("NOBLE_INSTANCE"), env("NOBLE_PANE"), stdin, crate::util::unix_now()) {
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

/// `run_cli` without the process: the arguments, the data folder, the pane's ids, standard input and the time are
/// given, and the text to print (or the error) comes back.
pub fn cli(
    argv: &[String],
    data: &Path,
    instance: Option<String>,
    pane: Option<String>,
    stdin: impl FnOnce() -> String,
    now: i64,
) -> Result<String, String> {
    let cmd = argv.first().map(String::as_str).unwrap_or("");
    let name = cli_name();
    let outside = || format!("`{name} {cmd}` works inside a NOBLE terminal pane");
    let instance: u32 = instance.and_then(|v| v.parse().ok()).ok_or_else(outside)?;
    let me: PaneId = pane.and_then(|v| v.parse().ok()).ok_or_else(outside)?;
    let peers = read_peers(data, instance).ok_or_else(|| {
        "this NOBLE window shares no pane list (is `pane_messages` off in the config, or is it closed?)".to_string()
    })?;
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
            let text = if rest.is_empty() || rest == ["-"] { stdin() } else { rest.join(" ") };
            let text = clean_text(&text);
            if text.is_empty() {
                return Err("the message is empty".into());
            }
            let msg = Message { from: me, to, text, sent: now };
            post(data, instance, &msg).map_err(|e| format!("could not queue the message: {e}"))?;
            Ok(format!("sent to {}; it arrives there as a new prompt", pane_name(to, peer.agent.as_deref())))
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
        }
    }

    fn data_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("noble-mail-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn run(data: &Path, me: &str, args: &[&str], stdin: &str) -> Result<String, String> {
        let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let input = stdin.to_string();
        cli(&argv, data, Some("42".into()), Some(me.into()), move || input, 1_000)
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
        let list = PeerList {
            panes: vec![
                peer(1, 7, Some("claude")),
                peer(2, 7, Some("codex")),
                peer(3, 7, None),
                peer(4, 9, Some("claude")),
            ],
        };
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
        let got = take(&data, 42, 1_010);
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!((got[0].from, got[0].to, got[0].text.as_str()), (1, 2, "please review src/lib.rs"));
        assert_eq!((got[1].from, got[1].to, got[1].text.as_str()), (2, 1, "from stdin"));
        // Taken once: the files are gone.
        assert!(take(&data, 42, 1_010).is_empty());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn cli_outside_a_pane_or_without_a_list_explains() {
        let data = data_dir("outside");
        let argv = vec!["panes".to_string()];
        let err = cli(&argv, &data, None, None, String::new, 0).unwrap_err();
        assert!(err.contains("inside a NOBLE terminal pane"), "{err}");
        let err = cli(&argv, &data, Some("42".into()), Some("1".into()), String::new, 0).unwrap_err();
        assert!(err.contains("pane_messages"), "{err}");
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn panes_lists_the_callers_tab() {
        let data = data_dir("panes");
        let list =
            PeerList { panes: vec![peer(1, 7, Some("claude")), peer(2, 7, Some("codex")), peer(4, 9, Some("x"))] };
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
        post(&data, 42, &Message { from: 1, to: 2, text: "old".into(), sent: 0 }).unwrap();
        post(&data, 42, &Message { from: 1, to: 2, text: "new".into(), sent: 500 }).unwrap();
        std::fs::write(mail_dir(&data, 42).join("0-x.json"), "not json").unwrap();
        let got = take(&data, 42, 500);
        assert_eq!(got.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(), ["new"]);
        assert_eq!(std::fs::read_dir(mail_dir(&data, 42)).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn prune_removes_closed_windows_only() {
        let data = data_dir("prune");
        write_peers(&data, 1, &PeerList::default());
        write_peers(&data, 2, &PeerList::default());
        post(&data, 1, &Message { from: 1, to: 2, text: "x".into(), sent: 0 }).unwrap();
        post(&data, 2, &Message { from: 1, to: 2, text: "x".into(), sent: 0 }).unwrap();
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
        let list =
            PeerList { panes: vec![me, peer(2, 7, Some("codex")), peer(3, 7, None), peer(4, 8, Some("claude"))] };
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
        let list = PeerList { panes: vec![me, peer(2, 7, Some("codex")), peer(3, 7, Some("claude"))] };
        write_peers(&data, 42, &list);
        assert!(run(&data, "1", &["send", "LEFT", "hi"], "").unwrap().contains("pane 2 (codex)"));
        assert!(run(&data, "1", &["send", "below", "hi"], "").unwrap().contains("pane 3 (claude)"));
        assert!(run(&data, "1", &["send", "right", "hi"], "").unwrap_err().contains("no pane is right of this one"));
        assert!(run(&data, "1", &["send", "sideways", "hi"], "").unwrap_err().contains("or a side"));
        let got = take(&data, 42, 1_000);
        assert_eq!(got.iter().map(|m| m.to).collect::<Vec<_>>(), [2, 3]);
        let text = run(&data, "1", &["panes"], "").unwrap();
        assert!(text.contains("codex (idle)  ~/proj  (left of you)"), "{text}");
        assert!(text.contains("(below you)"), "{text}");
        let _ = std::fs::remove_dir_all(&data);
    }
}
