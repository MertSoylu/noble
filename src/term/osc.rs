//! vt100 callbacks: the OSC sequences a shell or program sends (window title, working directory,
//! clipboard, notifications, prompt marks, exit codes, OSC 8 links) and the OSC 7 path helpers.

use super::blocks::{CommandBlock, MAX_BLOCKS, retain_live};
use super::colors::{OscScan, SCHEME_NOTICES, SharedColors, Terminator};
use super::input::KITTY_DISAMBIGUATE;
use super::pane::{screen_base, span_text};
use crate::util;

/// vt100 callbacks: title, working directory, terminal query replies, clipboard.
#[derive(Default)]
pub struct Callbacks {
    /// The pane's colors for the OSC 4 / 10 / 11 / 12 and `CSI ? 996 n` queries (`None`: they are not answered).
    pub colors: Option<SharedColors>,
    /// Answers to color queries still waiting for the terminator of their OSC string (`seal_color_replies`).
    color_replies: Vec<String>,
    /// Finds how the OSC strings in the output end (`feed`).
    pub(super) osc_scan: OscScan,
    pub title: String,
    pub cwd: Option<String>,
    /// Replies the emulator must write back to the PTY (DSR, DA).
    pub responses: Vec<u8>,
    pub clipboard: Option<String>,
    pub bell: bool,
    /// The shell drew a new prompt (OSC 7 / 9;9 / 133): the previous command finished.
    /// See `Callbacks::shell_prompt` for what else that resets.
    pub prompt: bool,
    /// Exit code of the command that just finished, from `OSC 133;D;<code>` (NOBLE's own hooks send it
    /// before the directory report; cmd.exe cannot, so it stays `None` there). Taken with `prompt`.
    /// The first code since the last take wins: NOBLE's hook reads the status before anything else
    /// runs, and a user's prompt may send its own `133;D;<code>` right after with a different one.
    pub exit: Option<i32>,
    /// When the shell last said a command line starts running (`OSC 133;C`: bash's `PS0`, zsh
    /// `preexec`, fish `fish_preexec`, PowerShell's read-line wrapper). It is not sent for an empty
    /// line, so it tells a command that ran from an Enter that only brought the prompt back.
    pub started: Option<std::time::Instant>,
    /// The commands the shell ran in this pane, oldest first: opened by `133;C`, closed by `133;D` (see
    /// `open_block`, `close_block`). Pruned where the numbering is no longer valid (`retain_live`).
    pub blocks: std::collections::VecDeque<CommandBlock>,
    /// Desktop notification sent by the app (OSC 9 text, OSC 777;notify).
    pub notice: Option<String>,
    /// The progress report the program set with OSC 9;4 (see `Progress`). Cleared by state 0 and by the next
    /// prompt mark (`shell_prompt`), like a shell's own title.
    pub progress: Option<Progress>,
    /// `progress` changed since the app last took the flag (`Pane::take_progress_changed`): the pane's title and
    /// tab need a redraw.
    pub progress_changed: bool,
    /// The summarized state the agent in the pane reported itself with OSC 7501 (see `AgentReport`), derived from
    /// `status_records`. Cleared by `state=clear`, RIS (`reset_modes`) and the next prompt mark (`shell_prompt`).
    pub agent_report: Option<AgentReport>,
    /// Per-id OSC 7501 records (`""` is the root record), capped at `MAX_STATUS_RECORDS` (evicting the least recently
    /// updated).
    status_records: std::collections::BTreeMap<String, StatusRecord>,
    /// Monotonic counter for OSC 7501 record updates (eviction order and tie-breaking).
    status_seq: u64,
    /// `agent_report` changed since the app last took the flag (`Pane::take_agent_report_changed`).
    pub agent_report_changed: bool,
    /// A window title since the last prompt (or command start) named Claude Code (not a folder path). Claude replaces
    /// its initial title with the task's title, so remembering this keeps hand-typed Claude panes recognized in shells
    /// without `OSC 133;C` command blocks until the next prompt.
    pub(super) saw_claude_title: bool,
    /// OSC 8 links (newest last, capped in number).
    pub hyperlinks: std::collections::VecDeque<Hyperlink>,
    /// An OSC 8 link opened but not yet closed: (absolute line, column, address).
    open_link: Option<(usize, u16, String, u64)>,
    /// The host named by the pane's first OSC 7 report (its own shell, before any `ssh`).
    local_host: Option<String>,
    /// The `TRACKED_MODES` a program has set (`CSI ? Ps h`) and not reset since.
    tracked_modes: std::collections::BTreeSet<u16>,
    /// When the program opened the synchronized-output block it is in (`CSI ? 2026 h`); `None` outside one.
    /// A block that outlives `sync_timeout` no longer counts as open (see `sync_left`).
    sync_since: Option<std::time::Instant>,
    /// When output was first held back for a block since the pane last showed a finished frame (`hold_frame`,
    /// `frame_shown`). Frames written back to back can leave a block open after every read, so the wait is bounded by
    /// this and not only by the current block.
    held_since: Option<std::time::Instant>,
    /// Replaces `SYNC_TIMEOUT` (tests make the block long or short).
    sync_timeout: Option<std::time::Duration>,
    /// The last chunk of output ended in ESC, so a `c` at the start of the next one is a full reset (RIS).
    pub(super) ended_in_esc: bool,
    /// The kitty keyboard protocol flags a program pushed (`CSI > f u`): one stack per screen, index 0 the main
    /// screen and 1 the alternate one (`kitty_stack`). Only the flags NOBLE supports are stored.
    kitty: [Vec<u8>; 2],
    /// The program asked for the kitty flags (`CSI ? u`) and has not pushed or set any since, on either screen. A
    /// program that asked and then sends nothing is one whose answer may have been lost (Claude Code's first-run
    /// folder-trust dialog did lose it once in six starts), so `term::input::encode_key` keeps its Shift+Enter in
    /// the CSI u form for it. Set by the query, cleared by a push or a set, by a reset and by the prompt mark; a pop
    /// leaves it alone (see `kitty_asked`).
    kitty_asked: bool,
    /// win32-input-mode (`CSI ? 9001 h`, see `WIN32_INPUT`) is on. ConPTY sets it once at startup and its own
    /// input parser stays in that mode, so a full reset (`reset_modes`) does not clear it: a program's reset must
    /// not take the console records away from the keys it reads. A program's own `CSI ? 9001 l` does turn it off.
    win32_input: bool,
}

/// win32-input-mode (DECSET 9001): the program gets each key as a Windows console input record, `CSI Vk ; Sc ; Uc ;
/// Kd ; Cs ; Rc _` (`term::input::win32_key`). ConPTY turns it on for NOBLE at startup, for the programs that read
/// console input records. Not tracked in `TRACKED_MODES`: it is not reset by RIS (see `Callbacks::win32_input`).
pub const WIN32_INPUT: u16 = 9001;

/// Deepest kitty push stack per screen; a push onto a full stack drops the oldest entry.
const KITTY_MAX_DEPTH: usize = 16;

/// The kitty flags NOBLE supports, as stored: a flag it does not support is masked off.
fn kitty_mask(flags: u16) -> u8 {
    (flags & u16::from(KITTY_DISAMBIGUATE)) as u8
}

/// Synchronized output (DECSET 2026): the program brackets a frame in `CSI ? 2026 h` … `l`, and the terminal shows
/// it only when it is complete. The reader thread holds the redraw back meanwhile (`Pane::spawn`).
pub const SYNC_OUTPUT: u16 = 2026;

/// How long a synchronized block may stay open: a program that never sends the `l` must not freeze its pane.
pub const SYNC_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(150);

/// Focus reports (DECSET 1004): the program gets `CSI I` / `CSI O` when its pane gains or loses the focus
/// (`App::sync_focus_reports`).
pub const FOCUS_REPORTS: u16 = 1004;

/// Private DEC modes that vt100 passes on to `unhandled_csi` (it does not act on them), so NOBLE records their
/// set/reset itself for DECRQM. A mode vt100 handles is read from its screen instead (`Callbacks::private_mode`).
const TRACKED_MODES: &[u16] = &[FOCUS_REPORTS, 1047, SYNC_OUTPUT, SCHEME_NOTICES];

impl Callbacks {
    /// Callbacks that answer color queries from `colors`.
    pub fn with_colors(colors: SharedColors) -> Callbacks {
        Callbacks { colors: Some(colors), ..Callbacks::default() }
    }

    /// The shell is back at its prompt, so the program that ran before it has exited:
    /// the window title it set no longer describes the pane (a shell that titles its
    /// prompt sets a new one right after). Only shells emit these marks; agents such as
    /// Claude Code set a title (OSC 0) and progress (OSC 9;4) but never OSC 7 / 9;9 / 133.
    fn shell_prompt(&mut self, screen: &mut crate::vt100::Screen) {
        // Line drawing, autowrap off or insert mode a crashed program left behind would garble the shell.
        screen.reset_program_modes();
        self.prompt = true;
        self.title.clear();
        self.saw_claude_title = false;
        // The program that reported its progress has exited with the prompt (a bar left behind would read as busy).
        self.store_progress(None);
        // So has the agent that reported its state.
        self.clear_status_reports();
        // A program that exited without popping its keyboard flags must not leave the shell with CSI u keys, and the
        // ask that went with it must not make the shell's Shift+Enter a CSI u either (`kitty_asked`).
        self.kitty = Default::default();
        self.kitty_asked = false;
    }
}

/// An exit code as a shell prints it. PowerShell may report a Windows status such as `3221225786`
/// (above `i32::MAX`): that is kept as the same 32 bits, the way `$LASTEXITCODE` shows it.
fn parse_exit_code(raw: &[u8]) -> Option<i32> {
    let text = std::str::from_utf8(raw).ok()?.trim();
    text.parse::<i32>().ok().or_else(|| text.parse::<u32>().ok().map(|c| c as i32))
}

/// Text marked with OSC 8: stable line number (`pane::screen_base`: lines scrolled out plus scrollback index) and
/// column span.
///
/// The number stays right while output scrolls, a full scrollback included. A reflow renumbers the lines: the
/// links of an older `epoch` (`Screen::reflow_epoch`) are dropped. `text` (the marked cells when the link closed) is
/// a last guard that lets a lookup discard a link whose line no longer holds that text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hyperlink {
    pub line: usize,
    pub from: u16,
    pub to: u16,
    pub url: String,
    pub text: String,
    pub epoch: u64,
}

/// Maximum number of OSC 8 links kept.
const MAX_HYPERLINKS: usize = 1000;

/// A progress report from OSC 9;4 (`9;4;<state>[;<progress>]`, ConEmu's form that Windows Terminal, Ghostty and
/// Claude Code send). A pane shows it in its title and its tab shows it as busy; an agent without hooks counts as
/// working while it reports busy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress {
    pub state: ProgressState,
    /// Percent done, 0 to 100 (values past 100 are clamped); `None` when the report has none, and always for the
    /// busy-without-percent state.
    pub percent: Option<u8>,
}

/// The states of a progress report (the number after `9;4;`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgressState {
    /// 1: work in progress, with a percentage when the report has one.
    Normal,
    /// 2: the work failed.
    Error,
    /// 3: busy, no percentage.
    Indeterminate,
    /// 4: paused, or a warning.
    Paused,
}

impl Progress {
    /// Work is going on (states 1 and 3).
    pub fn busy(&self) -> bool {
        matches!(self.state, ProgressState::Normal | ProgressState::Indeterminate)
    }

    /// A busy report with no percentage to show: a spinner stands for it.
    pub fn spins(&self) -> bool {
        self.busy() && self.percent.is_none()
    }
}

/// Reply to the OSC 7501 feature detection query (`ESC ] 7501 ; ? ST`).
/// Note: on Windows, kernel32's ConPTY intercepts device-attribute queries and does not forward this reply to the
/// program, so a hand-typed Claude Code session on Windows falls back to `claude agents --json` (`crate::bg`).
pub const STATUS_QUERY_REPLY: &[u8] =
    b"\x1b]7501;?:states=idle,working,done,blocked,error:kinds=permission,question,auth\x1b\\";

/// OSC 7501 limits from the Program Status Protocol specification.
const MAX_STATUS_SEQ: usize = 4096;
/// Longest payload after `ESC ] 7501 ;` (7 bytes) and before `ESC \` (2 bytes).
const MAX_STATUS_PAYLOAD: usize = MAX_STATUS_SEQ - 9;
const MAX_STATUS_KEY: usize = 16;
const MAX_STATUS_MSG_ENCODED: usize = 2732;
const MAX_STATUS_MSG_DECODED: usize = 2048;
const MAX_STATUS_TITLE_ENCODED: usize = 256;
const MAX_STATUS_TITLE_DECODED: usize = 192;
const MAX_STATUS_APP: usize = 32;
const MAX_STATUS_ID: usize = 128;
const MAX_STATUS_SEGMENT: usize = 32;
const MAX_STATUS_DEPTH: usize = 8;
/// Maximum number of per-id records stored per pane (the spec's limit; least recently updated is evicted).
pub const MAX_STATUS_RECORDS: usize = 256;

/// Summarized OSC 7501 Program Status Protocol report for a pane, computed from the pane's per-id records.
/// Blocked anywhere wins (needs you); otherwise the root record decides (a working child counts while the root has
/// no active state saying otherwise). `app` is resolved via nearest-ancestor inheritance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentReport {
    pub state: ReportState,
    /// Why a `Blocked` record waits (`permission`, `question`, `auth`), `None` otherwise.
    pub kind: Option<ReportKind>,
    /// The agent the `app` field names (including ancestor inheritance), when NOBLE knows it (`report_agent`).
    pub app: Option<crate::hooks::Agent>,
    /// Sanitized, truncated single-line message from the winning record's `msg` field, when present.
    pub msg: Option<String>,
    /// When the winning record entered its current state (Unix seconds).
    pub ts: i64,
}

/// The states of an OSC 7501 report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportState {
    /// `idle`: at rest, waiting for the user's next instruction.
    Idle,
    /// `working`: running a turn.
    Working,
    /// `blocked`: waiting for the user (a permission, a question, or authentication).
    Blocked,
    /// `done`: finished a piece of work.
    Done,
    /// `error`: failed and stopped.
    Error,
}

/// Why a `Blocked` OSC 7501 record is waiting on the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportKind {
    Permission,
    Question,
    Auth,
}

/// One stored OSC 7501 record for a specific `id` (`""` for the root record).
#[derive(Clone, Debug, PartialEq, Eq)]
struct StatusRecord {
    state: ReportState,
    kind: Option<ReportKind>,
    app: Option<String>,
    msg: Option<String>,
    seq: u64,
    ts: i64,
}

/// Maps an OSC 7501 `app` identifier to a NOBLE `Agent`: the known hook ids plus `claude-code`.
pub fn report_agent(app: &str) -> Option<crate::hooks::Agent> {
    match app {
        "claude-code" => Some(crate::hooks::Agent::Claude),
        other => crate::hooks::Agent::from_id(other),
    }
}

/// Result of parsing an OSC 7501 report payload (after `7501;`).
#[derive(Debug, PartialEq, Eq)]
enum ParsedStatus {
    Clear {
        id: String,
    },
    Set {
        id: String,
        state: ReportState,
        kind: Option<ReportKind>,
        app: Option<String>,
        msg: Option<String>,
    },
}

/// Whether `b` is in the OSC 7501 value character set `[A-Za-z0-9_.,+/=-]`.
fn is_status_value_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b',' | b'+' | b'/' | b'=' | b'-')
}

/// Whether `b` is in the OSC 7501 `id` segment and `app` character set `[A-Za-z0-9_.+-]`.
fn is_status_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'+' | b'-')
}

/// Checks the OSC 7501 `id` length and depth limits (breaking any limit discards the whole report).
fn check_status_id_limits(raw: &[u8]) -> bool {
    if raw.len() > MAX_STATUS_ID {
        return false;
    }
    let mut segments = 0usize;
    for seg in raw.split(|&b| b == b'/') {
        segments += 1;
        if segments > MAX_STATUS_DEPTH || seg.len() > MAX_STATUS_SEGMENT {
            return false;
        }
    }
    true
}

/// Validates an OSC 7501 `id` against `segment ("/" segment)*`, `segment := [A-Za-z0-9_.+-]{1,32}`, max 8 levels,
/// max 128 bytes.
fn valid_status_id(raw: &[u8]) -> Option<String> {
    if raw.is_empty() || !check_status_id_limits(raw) {
        return None;
    }
    for seg in raw.split(|&b| b == b'/') {
        if seg.is_empty() || !seg.iter().all(|&b| is_status_ident_byte(b)) {
            return None;
        }
    }
    std::str::from_utf8(raw).ok().map(str::to_string)
}

/// Strict standard base64 decoder for OSC 7501 `msg` and `title`: optional `=` padding only at the end, valid UTF-8,
/// decoded length capped at `max_decoded`, and no control characters (`U+0000..=U+001F`, `U+007F`, `U+0080..=U+009F`).
fn decode_status_base64(raw: &[u8], max_decoded: usize) -> Option<String> {
    fn val(c: u8) -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => (c - b'A') as u32,
            b'a'..=b'z' => (c - b'a' + 26) as u32,
            b'0'..=b'9' => (c - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        })
    }
    if raw.is_empty() {
        return Some(String::new());
    }
    let pad = raw.iter().rev().take_while(|&&b| b == b'=').count();
    if pad > 2 {
        return None;
    }
    let data = &raw[..raw.len() - pad];
    if data.contains(&b'=') {
        return None;
    }
    if pad > 0 && !raw.len().is_multiple_of(4) {
        return None;
    }
    if data.len() % 4 == 1 {
        return None;
    }
    let decoded_len = (data.len() / 4) * 3
        + match data.len() % 4 {
            2 => 1,
            3 => 2,
            _ => 0,
        };
    if decoded_len > max_decoded {
        return None;
    }
    let mut out = Vec::with_capacity(decoded_len);
    for chunk in data.chunks(4) {
        let mut acc = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            acc |= val(c)? << (18 - 6 * i);
        }
        out.push((acc >> 16) as u8);
        if chunk.len() > 2 {
            out.push((acc >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(acc as u8);
        }
    }
    let text = String::from_utf8(out).ok()?;
    if text.chars().any(char::is_control) {
        return None;
    }
    Some(text)
}

/// Disarms bidi overrides and invisible formatting characters in untrusted status text, collapses whitespace, and
/// truncates to 120 display columns. Returns `None` when nothing visible remains.
pub fn sanitize_status_text(text: &str) -> Option<String> {
    let cleaned: String = text
        .chars()
        .filter(|&c| {
            !c.is_control()
                && !matches!(
                    c,
                    '\u{00AD}'
                        | '\u{061C}'
                        | '\u{180E}'
                        | '\u{200B}'..='\u{200F}'
                        | '\u{202A}'..='\u{202E}'
                        | '\u{2060}'..='\u{206F}'
                        | '\u{FEFF}'
                        | '\u{FFF9}'..='\u{FFFB}'
                        | '\u{E0000}'..='\u{E007F}'
                )
        })
        .collect();
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    (!collapsed.is_empty()).then(|| util::truncate(&collapsed, 120))
}

/// Parses an OSC 7501 report payload (the bytes after `7501;`). Returns `None` when the report breaks any limit,
/// has invalid base64 / UTF-8 / control characters, has an invalid `id`, or has a missing/unrecognized `state`.
fn parse_status_report(payload: &[u8]) -> Option<ParsedStatus> {
    if payload.is_empty() || payload.len() > MAX_STATUS_PAYLOAD {
        return None;
    }
    let mut state_raw: Option<&[u8]> = None;
    let mut id_raw: Option<&[u8]> = None;
    let mut kind_raw: Option<&[u8]> = None;
    let mut app_raw: Option<&[u8]> = None;
    let mut title_raw: Option<&[u8]> = None;
    let mut msg_raw: Option<&[u8]> = None;

    for pair in payload.split(|&b| b == b':') {
        let Some(eq) = pair.iter().position(|&b| b == b'=') else { continue };
        let key = pair[..eq].trim_ascii();
        let val = pair[eq + 1..].trim_ascii();
        // A key over the limit discards the whole report.
        if key.len() > MAX_STATUS_KEY {
            return None;
        }
        // A malformed pair (empty key, non-[a-z] key, or a byte outside the value set) is skipped.
        if key.is_empty() || !key.iter().all(u8::is_ascii_lowercase) || !val.iter().all(|&b| is_status_value_byte(b)) {
            continue;
        }
        match key {
            b"state" => state_raw = Some(val),
            b"id" => {
                if !check_status_id_limits(val) {
                    return None;
                }
                id_raw = Some(val);
            }
            b"kind" => kind_raw = Some(val),
            b"app" => {
                if val.len() > MAX_STATUS_APP {
                    return None;
                }
                app_raw = Some(val);
            }
            b"msg" => {
                if val.len() > MAX_STATUS_MSG_ENCODED {
                    return None;
                }
                msg_raw = Some(val);
            }
            b"title" => {
                if val.len() > MAX_STATUS_TITLE_ENCODED {
                    return None;
                }
                title_raw = Some(val);
            }
            // Unknown keys MUST be ignored; `progress` is not shown, and a bad one would only count as absent.
            _ => {}
        }
    }

    let msg = match msg_raw {
        Some(raw) => sanitize_status_text(&decode_status_base64(raw, MAX_STATUS_MSG_DECODED)?),
        None => None,
    };
    // Validate `title` (size limit, base64, UTF-8, no control chars) per spec even though NOBLE does not display it.
    if let Some(raw) = title_raw {
        decode_status_base64(raw, MAX_STATUS_TITLE_DECODED)?;
    }

    let id = match id_raw {
        None => String::new(),
        Some(raw) => valid_status_id(raw)?,
    };
    let state = match state_raw? {
        b"clear" => return Some(ParsedStatus::Clear { id }),
        b"idle" => ReportState::Idle,
        b"working" => ReportState::Working,
        b"blocked" => ReportState::Blocked,
        b"done" => ReportState::Done,
        b"error" => ReportState::Error,
        _ => return None,
    };
    let kind = if state == ReportState::Blocked {
        match kind_raw {
            Some(b"permission") => Some(ReportKind::Permission),
            Some(b"question") => Some(ReportKind::Question),
            Some(b"auth") => Some(ReportKind::Auth),
            _ => None,
        }
    } else {
        None
    };
    // An `app` value outside `[A-Za-z0-9_.+-]{1,32}` is treated as absent (length > 32 was already rejected above).
    let app = app_raw
        .filter(|r| !r.is_empty() && r.iter().all(|&b| is_status_ident_byte(b)))
        .and_then(|r| std::str::from_utf8(r).ok())
        .map(str::to_string);

    Some(ParsedStatus::Set { id, state, kind, app, msg })
}

impl crate::vt100::Callbacks for Callbacks {
    fn set_window_title(&mut self, _: &mut crate::vt100::Screen, title: &[u8]) {
        self.title = String::from_utf8_lossy(title).trim().to_string();
        if !self.title.is_empty()
            && !super::pane::names_a_folder(&self.title)
            && crate::ai::agent_kind(None, &super::pane::process_label(&self.title, "")) == Some("claude")
        {
            self.saw_claude_title = true;
        }
    }

    fn audible_bell(&mut self, _: &mut crate::vt100::Screen) {
        self.bell = true;
    }

    fn copy_to_clipboard(&mut self, _: &mut crate::vt100::Screen, _ty: &[u8], data: &[u8]) {
        if let Some(bytes) = util::base64_decode(data) {
            self.clipboard = Some(String::from_utf8_lossy(&bytes).into_owned());
        }
    }

    fn unhandled_osc(&mut self, screen: &mut crate::vt100::Screen, params: &[&[u8]]) {
        let join = |parts: &[&[u8]]| {
            parts.iter().map(|p| String::from_utf8_lossy(p).into_owned()).collect::<Vec<_>>().join(";")
        };
        match params {
            // OSC 7: file://host/path
            [b"7", rest @ ..] if !rest.is_empty() => {
                let url = join(rest);
                // A remote shell (`ssh` from the pane) reports its own host's path: still a prompt, but
                // not a directory here (a split would open a missing or unrelated local folder).
                let host = cwd_url_host(&url);
                let local = host.as_deref().is_none_or(|h| {
                    is_local_host(h) || self.local_host.as_deref().is_none_or(|first| same_host(first, h))
                });
                if let Some(h) = &host
                    && self.local_host.is_none()
                    && local
                {
                    self.local_host = Some(h.clone());
                }
                if local {
                    let path = parse_cwd_url(&url);
                    self.cwd = Some(if cfg!(windows) { windows_cwd(&path) } else { path });
                }
                self.shell_prompt(screen);
            }
            // OSC 9;9: Windows Terminal's cwd report. A network path is not taken (see `is_network_path`): the
            // pane falls back to the folder it started in, and nothing ever probes the share.
            [b"9", b"9", rest @ ..] if !rest.is_empty() => {
                let reported = join(rest);
                let dir = reported.trim_matches(|c: char| c == '"' || c.is_whitespace());
                self.cwd = (!is_network_path(dir)).then(|| dir.to_string());
                self.shell_prompt(screen);
            }
            // OSC 9;4;<state>[;<progress>]: ConEmu's progress report (`Progress`). It is no notification.
            [b"9", b"4", state, rest @ ..] => self.set_progress(state, rest.first().copied()),
            // OSC 7501;?: feature detection query; OSC 7501;state=…: Program Status Protocol report.
            [b"7501", rest @ ..] => self.handle_status_osc(rest),
            // OSC 9;<text>: iTerm2-style notification. Numeric subcodes (other ConEmu
            // extensions) are not notifications.
            [b"9", rest @ ..] if !rest.is_empty() && !rest[0].iter().all(u8::is_ascii_digit) => {
                self.set_notice(join(rest));
            }
            // OSC 777;notify;title;body (rxvt / Ghostty / WezTerm).
            [b"777", b"notify", rest @ ..] => {
                let parts: Vec<String> = rest.iter().map(|p| String::from_utf8_lossy(p).trim().to_string()).collect();
                self.set_notice(parts.into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(" · "));
            }
            // OSC 8;params;address … OSC 8;; — an empty address closes the link.
            // The address may contain ";", so the remaining parts are joined.
            [b"8", _params, uri @ ..] => {
                let url = join(uri);
                let (row, col) = screen.cursor_position();
                let line = screen_base(screen) + row as usize;
                let epoch = screen.reflow_epoch();
                if let Some((l0, c0, open, opened)) = self.open_link.take() {
                    let cols = crate::term::screen_size(screen).1;
                    // A span whose line already left the scrollback cannot be verified later: dropped.
                    let mut span = |line: usize, from: u16, to: u16| {
                        if let Some(text) = span_text(screen, line, from, to) {
                            self.push_link(Hyperlink { line, from, to, url: open.clone(), text, epoch });
                        }
                    };
                    if opened != epoch {
                        // A reflow between the start and the end moved the start: no span to take.
                    } else if line == l0 {
                        span(line, c0, col);
                    } else {
                        // Line-spanning link: end of the first line and start of the last.
                        span(l0, c0, cols);
                        span(line, 0, col);
                    }
                }
                if !url.is_empty() {
                    self.open_link = Some((line, col, url, epoch));
                }
            }
            // OSC 133: FinalTerm/VS Code prompt marks. A = prompt started, D = command finished,
            // optionally with its exit code (`133;D;1`). A bare D keeps a code already reported, and
            // so does a second code: the first one of a prompt is NOBLE's own (see `exit`).
            [b"133", kind, rest @ ..] if matches!(kind.first(), Some(b'A' | b'D')) => {
                let code = rest.first().and_then(|c| parse_exit_code(c));
                if kind.first() == Some(&b'D') {
                    if let Some(code) = code {
                        self.exit.get_or_insert(code);
                    }
                    self.close_block(screen, code);
                }
                self.shell_prompt(screen);
            }
            // OSC 133;C: the command line typed at the prompt starts running.
            [b"133", kind, ..] if kind.first() == Some(&b'C') => {
                self.started = Some(std::time::Instant::now());
                self.saw_claude_title = false;
                self.open_block(screen);
            }
            // Color queries (`?`): OSC 4 palette entries, 10 text, 11 background, 12 cursor. The answer waits for the
            // string's terminator (`seal_color_replies`). A color being set, or reset (104, 110 …), is ignored.
            [number @ (b"4" | b"10" | b"11" | b"12"), rest @ ..] => {
                if let Some(colors) = &self.colors {
                    let report = colors.read().unwrap_or_else(|e| e.into_inner());
                    self.color_replies.extend(report.answers(number, rest));
                }
            }
            _ => {}
        }
    }

    fn visual_bell(&mut self, _: &mut crate::vt100::Screen) {
        self.bell = true;
    }

    fn unhandled_csi(
        &mut self,
        screen: &mut crate::vt100::Screen,
        i1: Option<u8>,
        i2: Option<u8>,
        params: &[&[u16]],
        c: char,
    ) {
        let first = params.first().and_then(|p| p.first()).copied().unwrap_or(0);
        match (i1, i2, c) {
            // DSR: cursor position. ConPTY asks for this at startup and waits for the answer.
            (None, None, 'n') if first == 6 => {
                let (row, col) = screen.cursor_position();
                self.responses.extend_from_slice(format!("\x1b[{};{}R", row + 1, col + 1).as_bytes());
            }
            (None, None, 'n') if first == 5 => self.responses.extend_from_slice(b"\x1b[0n"),
            // Color scheme query: `CSI ? 996 n` → `CSI ? 997 ; 1 n` (dark) or `; 2 n` (light).
            (Some(b'?'), None, 'n') if first == 996 => {
                if let Some(colors) = &self.colors {
                    let report = colors.read().unwrap_or_else(|e| e.into_inner());
                    self.responses.extend_from_slice(report.scheme_notice());
                }
            }
            // Primary device attributes.
            (None, None, 'c') if first == 0 => self.responses.extend_from_slice(b"\x1b[?1;2c"),
            // Secondary device attributes.
            (Some(b'>'), None, 'c') => self.responses.extend_from_slice(b"\x1b[>0;10;1c"),
            // XTVERSION: `CSI > q` (or `CSI > 0 q`) asks for the name and version of the terminal.
            (Some(b'>'), None, 'q') if first == 0 => {
                self.responses
                    .extend_from_slice(format!("\x1bP>|NOBLE {}\x1b\\", env!("CARGO_PKG_VERSION")).as_bytes());
            }
            // DECRQM for private modes: `CSI ? Ps $ p` → `CSI ? Ps ; Pm $ y`, Pm 1 set, 2 reset, 0 not recognized.
            (Some(b'?'), Some(b'$'), 'p') => {
                let pm = match self.private_mode(screen, first) {
                    Some(true) => 1,
                    Some(false) => 2,
                    None => 0,
                };
                self.responses.extend_from_slice(format!("\x1b[?{first};{pm}$y").as_bytes());
            }
            // DECRQM for ANSI modes: `CSI Ps $ p` → `CSI Ps ; Pm $ y`. NOBLE reports no ANSI mode, so none is
            // recognized.
            (Some(b'$'), None, 'p') => self.responses.extend_from_slice(format!("\x1b[{first};0$y").as_bytes()),
            // Kitty keyboard protocol, on the stack of the screen that is shown now: push (`CSI > f u`), pop
            // (`CSI < n u`), set (`CSI = f ; m u`) and query (`CSI ? u`, answered even with nothing pushed). A push or a
            // set on either screen means the program manages the protocol itself, so it clears `kitty_asked`.
            (Some(b'>'), None, 'u') => {
                self.kitty_asked = false;
                let stack = self.kitty_stack(screen.alternate_screen());
                if stack.len() == KITTY_MAX_DEPTH {
                    stack.remove(0);
                }
                stack.push(kitty_mask(first));
            }
            (Some(b'<'), None, 'u') => {
                let n = usize::from(first.max(1));
                let stack = self.kitty_stack(screen.alternate_screen());
                let keep = stack.len().saturating_sub(n);
                stack.truncate(keep);
            }
            (Some(b'='), None, 'u') => {
                self.kitty_asked = false;
                let mode = params.get(1).and_then(|p| p.first()).copied().unwrap_or(1);
                let flags = kitty_mask(first);
                let stack = self.kitty_stack(screen.alternate_screen());
                let top = stack.last().copied().unwrap_or(0);
                let next = match mode {
                    1 => Some(flags),
                    2 => Some(top | flags),
                    3 => Some(top & !flags),
                    // Any other mode changes nothing, not even an empty stack.
                    _ => None,
                };
                if let Some(next) = next {
                    match stack.last_mut() {
                        Some(top) => *top = next,
                        None => stack.push(next),
                    }
                }
            }
            (Some(b'?'), None, 'u') => {
                self.kitty_asked = true;
                let flags = self.kitty_flags(screen.alternate_screen());
                self.responses.extend_from_slice(format!("\x1b[?{flags}u").as_bytes());
            }
            // Set and reset of a tracked private mode. vt100 hands over each unhandled mode of a sequence with the
            // whole parameter list, so the modes that are not tracked are skipped here.
            (Some(b'?'), None, 'h' | 'l') => {
                if params.iter().any(|p| p.first() == Some(&WIN32_INPUT)) {
                    self.win32_input = c == 'h';
                }
                for mode in params.iter().filter_map(|p| p.first()).filter(|m| TRACKED_MODES.contains(*m)) {
                    if c == 'h' {
                        self.tracked_modes.insert(*mode);
                    } else {
                        self.tracked_modes.remove(mode);
                    }
                    if *mode == SYNC_OUTPUT {
                        // A second `h` inside an open block does not extend it; one after the timeout starts a new one.
                        if c == 'l' {
                            self.sync_since = None;
                        } else if !self.sync_open() {
                            self.sync_since = Some(std::time::Instant::now());
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

impl Callbacks {
    /// Time left of the open synchronized block at `now`; `None` when no block is open (none was started, it ended,
    /// or it ran past the timeout).
    pub fn sync_left_at(&self, now: std::time::Instant) -> Option<std::time::Duration> {
        let limit = self.sync_timeout.unwrap_or(SYNC_TIMEOUT);
        let used = now.saturating_duration_since(self.sync_since?);
        limit.checked_sub(used).filter(|left| !left.is_zero())
    }

    /// Time left of the open synchronized block (see `sync_left_at`).
    pub fn sync_left(&self) -> Option<std::time::Duration> {
        self.sync_left_at(std::time::Instant::now())
    }

    /// Whether a synchronized block is open now: the frame being drawn is not complete.
    pub fn sync_open(&self) -> bool {
        self.sync_left().is_some()
    }

    /// The reader thread's step after a chunk: whether the redraw waits for the open block. It does not once no
    /// finished frame was shown for a whole timeout.
    pub fn hold_frame(&mut self) -> bool {
        if !self.sync_open() {
            self.held_since = None;
            return false;
        }
        self.held_since.get_or_insert_with(std::time::Instant::now);
        self.hold_left().is_some()
    }

    /// How long drawing may still keep the last finished frame instead of the screen; `None` when it may not.
    pub fn hold_left(&self) -> Option<std::time::Duration> {
        let block = self.sync_left()?;
        let Some(since) = self.held_since else { return Some(block) };
        let limit = self.sync_timeout.unwrap_or(SYNC_TIMEOUT);
        limit.checked_sub(since.elapsed()).filter(|left| !left.is_zero()).map(|left| left.min(block))
    }

    /// The screen was drawn as it is: the next wait is counted from now.
    pub fn frame_shown(&mut self) {
        self.held_since = None;
    }

    /// Sets the longest a block may stay open; `None` restores `SYNC_TIMEOUT`. For tests.
    pub fn set_sync_timeout(&mut self, timeout: Option<std::time::Duration>) {
        self.sync_timeout = timeout;
    }

    /// Ends the color answers waiting for a terminator: they go out the way the query ended (BEL or ST).
    pub fn seal_color_replies(&mut self, end: Terminator) {
        for body in self.color_replies.drain(..) {
            self.responses.extend_from_slice(body.as_bytes());
            self.responses.extend_from_slice(end.bytes());
        }
    }

    /// A full reset (RIS) or the end of the program: the modes it set are gone, an open block is over, and every
    /// OSC 7501 status record is cleared.
    pub fn reset_modes(&mut self) {
        self.tracked_modes.clear();
        self.sync_since = None;
        self.held_since = None;
        self.kitty = Default::default();
        self.kitty_asked = false;
        self.clear_status_reports();
        // `win32_input` is deliberately kept: ConPTY asked for it once at startup, not the program (see the field).
    }

    /// Whether a `TRACKED_MODES` mode is set (`CSI ? Ps h` seen and not reset since).
    pub fn mode_on(&self, mode: u16) -> bool {
        self.tracked_modes.contains(&mode)
    }

    /// Whether win32-input-mode (`WIN32_INPUT`) is on: the keys `term::input::encode_key` sends go as console input
    /// records (`KeyMode::win32`). Set by ConPTY at startup; a program's `CSI ? 9001 l` turns it off.
    pub fn win32_input(&self) -> bool {
        self.win32_input
    }

    /// The stack of the main (`false`) or the alternate (`true`) screen.
    fn kitty_stack(&mut self, alternate: bool) -> &mut Vec<u8> {
        &mut self.kitty[usize::from(alternate)]
    }

    /// The kitty keyboard flags in effect on a screen: the top of its stack, 0 when nothing was pushed. Only the
    /// flags NOBLE supports can be set, so this is what the program may rely on (`term::input::KeyMode`).
    pub fn kitty_flags(&self, alternate: bool) -> u8 {
        self.kitty[usize::from(alternate)].last().copied().unwrap_or(0)
    }

    /// Whether the program asked for the kitty flags (`CSI ? u`) and has neither pushed nor set them since, on either
    /// screen (see the field). It says NOBLE's answer may not have reached a program that parses the protocol, so
    /// `term::input::encode_key` sends Shift+Enter as `CSI 13 ; 2 u` when the flag 1 is off (a plain `\r` would
    /// submit a prompt).
    pub fn kitty_asked(&self) -> bool {
        self.kitty_asked
    }

    /// Whether a private DEC mode is set, for DECRQM. `None` when NOBLE does not recognize the mode.
    /// The modes vt100 handles are read from the screen; the `TRACKED_MODES` are read from `tracked_modes`, so adding
    /// a mode there is enough for DECRQM. A mode vt100 handles needs its own arm here.
    fn private_mode(&self, screen: &crate::vt100::Screen, mode: u16) -> Option<bool> {
        use crate::vt100::{MouseProtocolEncoding, MouseProtocolMode};
        let mouse = screen.mouse_protocol_mode();
        let encoding = screen.mouse_protocol_encoding();
        Some(match mode {
            1 => screen.application_cursor(),
            7 => screen.autowrap(),
            // DECTCEM: set (1) while the cursor is shown.
            25 => !screen.hide_cursor(),
            9 => mouse == MouseProtocolMode::Press,
            1000 => mouse == MouseProtocolMode::PressRelease,
            1002 => mouse == MouseProtocolMode::ButtonMotion,
            1003 => mouse == MouseProtocolMode::AnyMotion,
            1005 => encoding == MouseProtocolEncoding::Utf8,
            1006 => encoding == MouseProtocolEncoding::Sgr,
            47 | 1049 => screen.alternate_screen(),
            2004 => screen.bracketed_paste(),
            // Windows: ConPTY turns the mode on and NOBLE answers the state it has. Elsewhere no PTY turns it on, so
            // the mode is not recognized (falls to the `None` arm): a program that probes it does not switch it on.
            WIN32_INPUT if cfg!(windows) => self.win32_input,
            _ if TRACKED_MODES.contains(&mode) => self.mode_on(mode),
            _ => return None,
        })
    }

    /// A command starts running (`133;C`): its output begins on the cursor's line. The typed command is on the line
    /// above (Enter moved the cursor down before the shell ran it), so that line is kept as the command's text.
    fn open_block(&mut self, screen: &mut crate::vt100::Screen) {
        let epoch = screen.reflow_epoch();
        retain_live(&mut self.blocks, screen.history_dropped(), epoch);
        let (row, _) = screen.cursor_position();
        let start = screen_base(screen) + row as usize;
        let cols = crate::term::screen_size(screen).1;
        let line = start.checked_sub(1).and_then(|l| span_text(screen, l, 0, cols)).map(|t| t.trim_end().to_string());
        if self.blocks.len() >= MAX_BLOCKS {
            self.blocks.pop_front();
        }
        self.blocks.push_back(CommandBlock { start, end: None, epoch, exit: None, line });
    }

    /// A command finished (`133;D`): its output ends where the cursor is, and the line the cursor is on counts when
    /// it holds output (the command printed without a final line break). A block that a reflow renumbered in the
    /// meantime is dropped instead: its lines are no longer where it says.
    fn close_block(&mut self, screen: &crate::vt100::Screen, code: Option<i32>) {
        let epoch = screen.reflow_epoch();
        let Some(block) = self.blocks.back_mut().filter(|b| b.end.is_none()) else { return };
        if block.epoch != epoch {
            self.blocks.pop_back();
            return;
        }
        let (row, col) = screen.cursor_position();
        let end = screen_base(screen) + row as usize + usize::from(col > 0);
        block.end = Some(end.max(block.start));
        block.exit = code;
    }

    fn push_link(&mut self, link: Hyperlink) {
        if link.to > link.from && !link.url.is_empty() {
            // Links of an older numbering (a reflow) can no longer be found.
            self.hyperlinks.retain(|h| h.epoch == link.epoch);
            self.hyperlinks.push_back(link);
            if self.hyperlinks.len() > MAX_HYPERLINKS {
                self.hyperlinks.pop_front();
            }
        }
    }

    fn set_notice(&mut self, text: String) {
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.is_empty() {
            self.notice = Some(util::truncate(&text, 120));
        }
    }

    /// An OSC 9;4 report: state 0 clears the bar, 1 to 4 set it. A state that is not a number from 0 to 4 changes
    /// nothing, so the bar is only ever set or cleared by a state the report names.
    fn set_progress(&mut self, state: &[u8], percent: Option<&[u8]>) {
        let Some(state) = parse_number(state) else { return };
        let percent = percent.and_then(parse_number).map(|p| p.min(100) as u8);
        let next = match state {
            0 => None,
            1 => Some(Progress { state: ProgressState::Normal, percent }),
            2 => Some(Progress { state: ProgressState::Error, percent }),
            // Busy: the report's percentage, if it sends one, is not shown.
            3 => Some(Progress { state: ProgressState::Indeterminate, percent: None }),
            4 => Some(Progress { state: ProgressState::Paused, percent }),
            _ => return,
        };
        self.store_progress(next);
    }

    /// Stores a progress report and flags the change when it differs from the stored one.
    fn store_progress(&mut self, next: Option<Progress>) {
        if next != self.progress {
            self.progress = next;
            self.progress_changed = true;
        }
    }

    /// Handles an OSC 7501 sequence: answers `?` feature detection in order with other terminal replies, or parses
    /// and applies a status report / clear.
    fn handle_status_osc(&mut self, rest: &[&[u8]]) {
        if rest == [b"?"] {
            self.responses.extend_from_slice(STATUS_QUERY_REPLY);
            return;
        }
        let payload_len = rest.iter().map(|p| p.len()).sum::<usize>() + rest.len().saturating_sub(1);
        if payload_len == 0 || payload_len > MAX_STATUS_PAYLOAD {
            return;
        }
        let payload = rest.join(&b';');
        let Some(parsed) = parse_status_report(&payload) else { return };
        match parsed {
            ParsedStatus::Clear { id } => {
                if id.is_empty() {
                    self.status_records.clear();
                } else {
                    let prefix = format!("{id}/");
                    self.status_records.retain(|k, _| k != &id && !k.starts_with(&prefix));
                }
            }
            ParsedStatus::Set { id, state, kind, app, msg } => {
                // Keep the original wait timestamp when the same record re-reports the same state/kind/msg.
                let ts = self
                    .status_records
                    .get(&id)
                    .filter(|old| old.state == state && old.kind == kind && old.msg == msg)
                    .map_or_else(util::unix_now, |old| old.ts);
                self.status_seq += 1;
                if !self.status_records.contains_key(&id)
                    && self.status_records.len() >= MAX_STATUS_RECORDS
                    && let Some(oldest) = self.status_records.iter().min_by_key(|(_, r)| r.seq).map(|(k, _)| k.clone())
                {
                    self.status_records.remove(&oldest);
                }
                self.status_records.insert(id, StatusRecord { state, kind, app, msg, seq: self.status_seq, ts });
            }
        }
        let next = self.summarize_status();
        self.store_agent_report(next);
    }

    /// Resolves `app` for record `id` by walking up its parent chain (`a/b/c` → `a/b` → `a` → root `""`).
    fn resolve_status_app(&self, id: &str) -> Option<crate::hooks::Agent> {
        let mut cur: Option<&str> = Some(id);
        while let Some(key) = cur {
            if let Some(rec) = self.status_records.get(key)
                && let Some(app) = rec.app.as_deref()
            {
                return report_agent(app);
            }
            cur = if key.is_empty() { None } else { Some(key.rsplit_once('/').map_or("", |(parent, _)| parent)) };
        }
        None
    }

    /// Summarizes the stored OSC 7501 records into one `AgentReport` for the pane:
    /// - blocked anywhere means `Blocked` (root if blocked, else the earliest blocked child);
    /// - otherwise the root record decides (a working child counts while the root is absent or `Idle`).
    fn summarize_status(&self) -> Option<AgentReport> {
        if self.status_records.is_empty() {
            return None;
        }
        let pick = |id: &str, rec: &StatusRecord| AgentReport {
            state: rec.state,
            kind: rec.kind,
            app: self.resolve_status_app(id),
            msg: rec.msg.clone(),
            ts: rec.ts,
        };
        // Blocked anywhere wins: root first, else the child waiting longest.
        if let Some(root) = self.status_records.get("").filter(|r| r.state == ReportState::Blocked) {
            return Some(pick("", root));
        }
        if let Some((id, rec)) = self
            .status_records
            .iter()
            .filter(|(_, r)| r.state == ReportState::Blocked)
            .min_by_key(|(_, r)| (r.ts, r.seq))
        {
            return Some(pick(id, rec));
        }
        // Otherwise the root record decides, except a working child still shows working when the root is idle or absent.
        if let Some(root) = self.status_records.get("") {
            if root.state == ReportState::Idle
                && let Some((id, rec)) = self
                    .status_records
                    .iter()
                    .filter(|(k, r)| !k.is_empty() && r.state == ReportState::Working)
                    .max_by_key(|(_, r)| r.seq)
            {
                return Some(pick(id, rec));
            }
            return Some(pick("", root));
        }
        // No root record: prefer working, then error, then done, then idle (most recently updated on ties).
        for want in [ReportState::Working, ReportState::Error, ReportState::Done, ReportState::Idle] {
            if let Some((id, rec)) =
                self.status_records.iter().filter(|(_, r)| r.state == want).max_by_key(|(_, r)| r.seq)
            {
                return Some(pick(id, rec));
            }
        }
        None
    }

    /// Clears all OSC 7501 status records and flags the change when the summarized report changed.
    fn clear_status_reports(&mut self) {
        self.status_records.clear();
        self.store_agent_report(None);
    }

    /// Stores the summarized agent state report and flags the change when any visible field differs.
    fn store_agent_report(&mut self, next: Option<AgentReport>) {
        let same = match (&self.agent_report, &next) {
            (None, None) => true,
            (Some(a), Some(b)) => a.state == b.state && a.kind == b.kind && a.app == b.app && a.msg == b.msg,
            _ => false,
        };
        self.agent_report = next;
        if !same {
            self.agent_report_changed = true;
        }
    }
}

/// A decimal number in an OSC parameter; anything else is `None`. A number past `u32::MAX` saturates, so an
/// absurd percentage reads as 100 rather than as no percentage.
fn parse_number(raw: &[u8]) -> Option<u32> {
    if raw.is_empty() || !raw.iter().all(u8::is_ascii_digit) {
        return None;
    }
    Some(raw.iter().fold(0u32, |n, &d| n.saturating_mul(10).saturating_add(u32::from(d - b'0'))))
}

/// Turns an OSC 7 URL into a local path: `file://host/C:/x` → `C:/x`.
pub fn parse_cwd_url(raw: &str) -> String {
    let mut p = raw.trim().to_string();
    if let Some(after) = p.strip_prefix("file://") {
        p = match after.find('/') {
            Some(i) => after[i..].to_string(),
            None => after.to_string(),
        };
        p = percent_decode(&p);
        let b = p.as_bytes();
        if b.len() >= 3 && b[0] == b'/' && b[2] == b':' && b[1].is_ascii_alphabetic() {
            p.remove(0);
        }
    }
    p
}

/// The host of an OSC 7 `file://host/path` URL; `None` when there is none (`file:///x`, a bare path).
pub fn cwd_url_host(raw: &str) -> Option<String> {
    let after = raw.trim().strip_prefix("file://")?;
    let host = &after[..after.find('/').unwrap_or(after.len())];
    (!host.is_empty()).then(|| percent_decode(host))
}

/// Host names compare without case and by their first label (`box` and `box.lan` are one machine).
pub(super) fn same_host(a: &str, b: &str) -> bool {
    let short = |h: &str| h.split('.').next().unwrap_or(h).to_ascii_lowercase();
    short(a) == short(b)
}

/// Is `host` this machine? `localhost` always is; otherwise it is compared with the system host name.
fn is_local_host(host: &str) -> bool {
    static NAME: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    NAME.get_or_init(|| sysinfo::System::host_name().ok()).as_deref().is_some_and(|name| same_host(name, host))
}

/// Does `path` start with two separators: `\\server\share`, `//server/share`, `\\?\UNC\…`, a `\\.\` device?
/// On Windows such a path names another machine (or a device), and touching it connects there and sends the
/// user's credentials (NTLM) to that machine. Text from the terminal is checked with this before any file
/// system call. Unix: `//x` means `/x`, so refusing it costs nothing there.
pub fn is_network_path(path: &str) -> bool {
    let b = path.as_bytes();
    if b.len() < 2 || !matches!(b[0], b'\\' | b'/') || !matches!(b[1], b'\\' | b'/') {
        return false;
    }
    // A verbatim local path (`\\?\C:\x`, `//?/C:/x`: what `std::fs::canonicalize` returns on Windows) names a folder
    // on this machine. `\\?\UNC\server\share` and every other `\\` path are still network paths.
    let verbatim_drive =
        b.len() >= 6 && b[2] == b'?' && matches!(b[3], b'\\' | b'/') && b[4].is_ascii_alphabetic() && b[5] == b':';
    !verbatim_drive
}

/// An OSC 7 path as a Windows directory: Git Bash's `/c/x` → `C:\x`, its `//server/share` → `\\server\share`,
/// with backslashes throughout (explorer.exe and "copy path" want them).
pub fn windows_cwd(path: &str) -> String {
    let p = msys_to_windows(path);
    let unc = p.starts_with("//") && !p.starts_with("///");
    if !unc && !(p.len() >= 2 && p.as_bytes()[1] == b':') {
        // Not a Windows path (a remote or unconverted MSYS path): left as reported.
        return p;
    }
    p.replace('/', "\\")
}

/// Git Bash / MSYS2 report Windows directories as `/c/Users/me`; turns that into `C:/Users/me`.
pub fn msys_to_windows(path: &str) -> String {
    let b = path.as_bytes();
    if b.len() >= 2 && b[0] == b'/' && b[1].is_ascii_alphabetic() && (b.len() == 2 || b[2] == b'/') {
        return format!("{}:/{}", (b[1] as char).to_ascii_uppercase(), path[2..].trim_start_matches('/'));
    }
    path.to_string()
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let hex = |b: u8| (b as char).to_digit(16);
    while i < bytes.len() {
        // Works on bytes: slicing the `str` could split a multi-byte character ("%aé").
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push((hi * 16 + lo) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parser(rows: u16, cols: u16) -> crate::vt100::Parser<Callbacks> {
        crate::vt100::Parser::new_with_callbacks(
            crate::term::vt_size(rows),
            crate::term::vt_size(cols),
            0,
            Callbacks::default(),
        )
    }

    /// The answer a query gets, taken out of the emulator the way the reader thread does.
    fn answer(p: &mut crate::vt100::Parser<Callbacks>, query: &[u8]) -> String {
        p.process(query);
        String::from_utf8(std::mem::take(&mut p.callbacks_mut().responses)).unwrap()
    }

    #[test]
    fn xtversion_names_noble_and_its_version() {
        let mut p = parser(10, 40);
        let want = format!("\x1bP>|NOBLE {}\x1b\\", env!("CARGO_PKG_VERSION"));
        assert_eq!(answer(&mut p, b"\x1b[>q"), want);
        assert_eq!(answer(&mut p, b"\x1b[>0q"), want);
        // Another parameter is not XTVERSION.
        assert_eq!(answer(&mut p, b"\x1b[>1q"), "");
    }

    #[test]
    fn decrqm_reads_the_modes_vt100_handles_from_the_screen() {
        let mut p = parser(10, 40);
        // Defaults: the cursor is shown, the other modes are reset.
        assert_eq!(answer(&mut p, b"\x1b[?25$p"), "\x1b[?25;1$y");
        assert_eq!(answer(&mut p, b"\x1b[?1$p"), "\x1b[?1;2$y");
        assert_eq!(answer(&mut p, b"\x1b[?1000$p"), "\x1b[?1000;2$y");
        assert_eq!(answer(&mut p, b"\x1b[?2004$p"), "\x1b[?2004;2$y");
        assert_eq!(answer(&mut p, b"\x1b[?1049$p"), "\x1b[?1049;2$y");
        // Each mode set (`h`) and then reset (`l`), with the state DECRQM answers in between.
        for (mode, set, reset) in [
            (1, "\x1b[?1h", "\x1b[?1l"),
            (25, "\x1b[?25h", "\x1b[?25l"),
            (1002, "\x1b[?1002h", "\x1b[?1002l"),
            (1003, "\x1b[?1003h", "\x1b[?1003l"),
            (1005, "\x1b[?1005h", "\x1b[?1005l"),
            (1006, "\x1b[?1006h", "\x1b[?1006l"),
            (2004, "\x1b[?2004h", "\x1b[?2004l"),
            (1049, "\x1b[?1049h", "\x1b[?1049l"),
            (47, "\x1b[?47h", "\x1b[?47l"),
        ] {
            let query = format!("\x1b[?{mode}$p");
            p.process(set.as_bytes());
            assert_eq!(answer(&mut p, query.as_bytes()), format!("\x1b[?{mode};1$y"), "set {mode}");
            p.process(reset.as_bytes());
            assert_eq!(answer(&mut p, query.as_bytes()), format!("\x1b[?{mode};2$y"), "reset {mode}");
        }
    }

    #[test]
    fn decrqm_mouse_modes_follow_the_one_mode_vt100_keeps() {
        let mut p = parser(10, 40);
        p.process(b"\x1b[?1000h");
        assert_eq!(answer(&mut p, b"\x1b[?1000$p"), "\x1b[?1000;1$y");
        assert_eq!(answer(&mut p, b"\x1b[?1002$p"), "\x1b[?1002;2$y");
        p.process(b"\x1b[?1002h");
        assert_eq!(answer(&mut p, b"\x1b[?1002$p"), "\x1b[?1002;1$y");
        assert_eq!(answer(&mut p, b"\x1b[?1000$p"), "\x1b[?1000;2$y", "vt100 keeps one mouse mode");
        p.process(b"\x1b[?1002l");
        assert_eq!(answer(&mut p, b"\x1b[?1002$p"), "\x1b[?1002;2$y");
    }

    #[test]
    fn decrqm_tracks_the_modes_vt100_passes_on() {
        let mut p = parser(10, 40);
        // 1047 is not handled by vt100: NOBLE records it itself, in a sequence with a mode vt100 handles too.
        assert_eq!(answer(&mut p, b"\x1b[?1047$p"), "\x1b[?1047;2$y");
        p.process(b"\x1b[?1049;1047h");
        assert_eq!(answer(&mut p, b"\x1b[?1047$p"), "\x1b[?1047;1$y");
        assert_eq!(answer(&mut p, b"\x1b[?1049$p"), "\x1b[?1049;1$y");
        p.process(b"\x1b[?1047l");
        assert_eq!(answer(&mut p, b"\x1b[?1047$p"), "\x1b[?1047;2$y");
        // A mode that is not tracked is not recorded, and an unknown mode is not recognized.
        p.process(b"\x1b[?1047;9998h");
        assert_eq!(answer(&mut p, b"\x1b[?1047$p"), "\x1b[?1047;1$y");
        assert_eq!(answer(&mut p, b"\x1b[?9998$p"), "\x1b[?9998;0$y");
        assert_eq!(answer(&mut p, b"\x1b[?9999$p"), "\x1b[?9999;0$y");
    }

    #[test]
    fn scheme_notices_mode_is_tracked_until_reset() {
        let mut p = parser(10, 40);
        assert_eq!(answer(&mut p, b"\x1b[?2031$p"), "\x1b[?2031;2$y", "supported, off");
        p.process(b"\x1b[?2031h");
        assert!(p.callbacks().mode_on(SCHEME_NOTICES));
        assert_eq!(answer(&mut p, b"\x1b[?2031$p"), "\x1b[?2031;1$y");
        p.process(b"\x1b[?2031l");
        assert!(!p.callbacks().mode_on(SCHEME_NOTICES));
        assert_eq!(answer(&mut p, b"\x1b[?2031$p"), "\x1b[?2031;2$y");
    }

    #[test]
    fn scheme_query_is_answered_from_the_shared_colors() {
        let colors = SharedColors::default();
        let mut p = crate::vt100::Parser::new_with_callbacks(
            crate::term::vt_size(10),
            crate::term::vt_size(40),
            0,
            Callbacks::with_colors(colors.clone()),
        );
        assert_eq!(answer(&mut p, b"\x1b[?996n"), "\x1b[?997;1n", "dark");
        colors.write().unwrap().bg = [0xfa, 0xfa, 0xfa];
        assert_eq!(answer(&mut p, b"\x1b[?996n"), "\x1b[?997;2n", "light");
        // A pane without colors answers nothing, and the ordinary status report is untouched.
        let mut bare = parser(10, 40);
        assert_eq!(answer(&mut bare, b"\x1b[?996n\x1b[5n"), "\x1b[0n");
    }

    #[test]
    fn focus_reports_mode_is_tracked_until_reset() {
        let mut p = parser(10, 40);
        assert_eq!(answer(&mut p, b"\x1b[?1004$p"), "\x1b[?1004;2$y");
        p.process(b"\x1b[?1004h");
        assert!(p.callbacks().mode_on(FOCUS_REPORTS));
        assert_eq!(answer(&mut p, b"\x1b[?1004$p"), "\x1b[?1004;1$y");
        p.process(b"\x1b[?1004l");
        assert!(!p.callbacks().mode_on(FOCUS_REPORTS));
        assert_eq!(answer(&mut p, b"\x1b[?1004$p"), "\x1b[?1004;2$y");
        // Set in a sequence with a mode vt100 handles.
        p.process(b"\x1b[?1049;1004h");
        assert_eq!(answer(&mut p, b"\x1b[?1004$p"), "\x1b[?1004;1$y");
        // Like xterm, the mode survives the prompt marks (a program that leaves without resetting it keeps it),
        // and the other sequences that do not touch it.
        p.process(b"\x1b]7;file:///tmp\x07\x1b]9;9;C:\\\x07\x1b]133;A\x07\x1b]0;title\x07\x1b]133;C\x07");
        assert!(p.callbacks().mode_on(FOCUS_REPORTS));
        // The alternate screen exit does not reset it either (xterm does not).
        p.process(b"\x1b[?1049l");
        assert!(p.callbacks().mode_on(FOCUS_REPORTS));
    }

    #[test]
    fn synchronized_output_is_reported_and_blocks_follow_h_and_l() {
        let mut p = parser(10, 40);
        assert_eq!(answer(&mut p, b"\x1b[?2026$p"), "\x1b[?2026;2$y", "supported, off");
        assert!(!p.callbacks().sync_open());
        p.process(b"\x1b[?2026h");
        assert!(p.callbacks().sync_open());
        assert_eq!(answer(&mut p, b"\x1b[?2026$p"), "\x1b[?2026;1$y");
        p.process(b"\x1b[?2026l");
        assert!(!p.callbacks().sync_open());
        assert_eq!(answer(&mut p, b"\x1b[?2026$p"), "\x1b[?2026;2$y");
        // Several blocks one after the other, and one set in a sequence with another mode.
        p.process(b"\x1b[?2026h a \x1b[?2026l\x1b[?2026h b \x1b[?2026l");
        assert!(!p.callbacks().sync_open());
        p.process(b"\x1b[?25;2026h");
        assert!(p.callbacks().sync_open());
        p.process(b"\x1b[?2026l");
        // A sequence split across reads still opens the block.
        p.process(b"\x1b[?20");
        assert!(!p.callbacks().sync_open());
        p.process(b"26h");
        assert!(p.callbacks().sync_open());
        p.process(b"\x1b[?2026l");
        assert!(!p.callbacks().sync_open());
    }

    #[test]
    fn synchronized_block_ends_at_the_timeout_and_a_repeated_h_does_not_extend_it() {
        use std::time::{Duration, Instant};
        let mut p = parser(10, 40);
        p.callbacks_mut().set_sync_timeout(Some(Duration::from_millis(100)));
        let start = Instant::now();
        p.process(b"\x1b[?2026h");
        let cb = p.callbacks();
        assert!(cb.sync_left_at(start).is_some(), "open right away");
        assert!(cb.sync_left_at(start + Duration::from_millis(99)).is_some());
        assert!(cb.sync_left_at(start + Duration::from_millis(100) + Duration::from_secs(1)).is_none());
        assert!(cb.sync_left_at(start + Duration::from_secs(5)).is_none());
        // A program that forgot the `l`: the block is over by itself, the mode is still set for DECRQM.
        std::thread::sleep(Duration::from_millis(130));
        assert!(!p.callbacks().sync_open());
        assert_eq!(answer(&mut p, b"\x1b[?2026$p"), "\x1b[?2026;1$y");
        // Its next `h` opens a new block; an `h` inside an open block keeps the first one's time. The limit is long
        // here so a sleep that overshoots on a loaded machine can never end the block before the second `h`.
        p.callbacks_mut().set_sync_timeout(Some(Duration::from_secs(10)));
        p.process(b"[?2026h");
        assert!(p.callbacks().sync_open());
        let opened = Instant::now();
        std::thread::sleep(Duration::from_millis(60));
        p.process(b"[?2026h");
        // The block began before `opened`, so at least 60 ms are used up; a restart would leave about 10 s.
        let left = p.callbacks().sync_left_at(opened + Duration::from_millis(60)).expect("still open");
        assert!(left <= Duration::from_millis(9_940), "the second h did not start the time over: {left:?}");
        // Without an override the limit is `SYNC_TIMEOUT`.
        p.callbacks_mut().set_sync_timeout(None);
        p.process(b"\x1b[?2026l\x1b[?2026h");
        let left = p.callbacks().sync_left().expect("open");
        assert!(left > Duration::from_millis(100) && left <= SYNC_TIMEOUT, "{left:?}");
    }

    #[test]
    fn full_reset_clears_the_tracked_modes_and_the_block() {
        let mut p = parser(10, 40);
        p.process(b"\x1b[?2026h\x1b[?1004h");
        p.callbacks_mut().reset_modes();
        assert!(!p.callbacks().sync_open());
        assert!(!p.callbacks().mode_on(FOCUS_REPORTS));
        assert_eq!(answer(&mut p, b"\x1b[?2026$p"), "\x1b[?2026;2$y");
    }

    #[test]
    fn decrqm_ansi_modes_are_not_recognized() {
        let mut p = parser(10, 40);
        assert_eq!(answer(&mut p, b"\x1b[4$p"), "\x1b[4;0$y");
        assert_eq!(answer(&mut p, b"\x1b[20$p"), "\x1b[20;0$y");
    }

    #[test]
    fn existing_device_attribute_answers_are_unchanged() {
        let mut p = parser(10, 40);
        assert_eq!(answer(&mut p, b"\x1b[5n\x1b[c\x1b[>c"), "\x1b[0n\x1b[?1;2c\x1b[>0;10;1c");
    }

    fn parser_with_history(rows: u16, cols: u16, history: usize) -> crate::vt100::Parser<Callbacks> {
        crate::vt100::Parser::new_with_callbacks(
            crate::term::vt_size(rows),
            crate::term::vt_size(cols),
            history,
            Callbacks::default(),
        )
    }

    #[test]
    fn command_marks_open_and_close_a_block_with_its_lines_code_and_typed_line() {
        let mut p = parser_with_history(10, 40, 100);
        p.process(b"~/app $ cargo test\r\n\x1b]133;C\x07");
        p.process(b"running 1 test\r\nFAILED\r\n\x1b]133;D;101\x07~/app $ ");
        let blocks: Vec<CommandBlock> = p.callbacks().blocks.iter().cloned().collect();
        assert_eq!(
            blocks,
            vec![CommandBlock {
                start: 1,
                end: Some(3),
                epoch: p.screen().reflow_epoch(),
                exit: Some(101),
                line: Some("~/app $ cargo test".into()),
            }]
        );
    }

    #[test]
    fn output_without_a_final_line_break_counts_its_line_and_a_bare_d_keeps_no_code() {
        let mut p = parser_with_history(10, 40, 100);
        p.process(b"$ printf x\r\n\x1b]133;C\x07x\x1b]133;D\x07");
        let b = p.callbacks().blocks.back().unwrap().clone();
        assert_eq!((b.start, b.end, b.exit), (1, Some(2), None));
        // A second D after the block closed changes nothing, and a D without a block opens none.
        p.process(b"\x1b]133;D;7\x07");
        assert_eq!(p.callbacks().blocks.len(), 1);
        assert_eq!(p.callbacks().blocks.back().unwrap().exit, None);
    }

    #[test]
    fn a_command_still_running_has_no_end_yet() {
        let mut p = parser_with_history(10, 40, 100);
        p.process(b"$ sleep 9\r\n\x1b]133;C\x07waiting\r\n");
        let b = p.callbacks().blocks.back().unwrap().clone();
        assert_eq!((b.start, b.end), (1, None));
    }

    #[test]
    fn blocks_are_pruned_when_their_lines_scroll_out_of_history() {
        let mut p = parser_with_history(4, 40, 3);
        p.process(b"$ a\r\n\x1b]133;C\x07one\r\n\x1b]133;D;0\x07");
        assert_eq!(p.callbacks().blocks.len(), 1);
        // Enough output to push the block's lines out of the 3-line history.
        p.process(&b"x\r\n".repeat(8));
        assert!(p.screen().history_dropped() > 1);
        p.process(b"$ b\r\n\x1b]133;C\x07");
        let starts: Vec<usize> = p.callbacks().blocks.iter().map(|b| b.start).collect();
        assert_eq!(starts.len(), 1, "the first block went with its lines: {starts:?}");
        assert!(starts[0] >= p.screen().history_dropped());
    }

    #[test]
    fn blocks_do_not_survive_a_reflow() {
        let mut p = parser_with_history(4, 40, 100);
        p.process(b"$ a\r\n\x1b]133;C\x07one\r\n\x1b]133;D;0\x07");
        let before = p.screen().reflow_epoch();
        p.screen_mut().set_size(crate::term::vt_size(4), crate::term::vt_size(20));
        assert_ne!(p.screen().reflow_epoch(), before, "a column change renumbers the lines");
        // The next command prunes the old block; the numbers of the new one are the new epoch's.
        p.process(b"$ b\r\n\x1b]133;C\x07");
        let blocks: Vec<CommandBlock> = p.callbacks().blocks.iter().cloned().collect();
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].epoch, p.screen().reflow_epoch());
    }

    #[test]
    fn a_reflow_while_a_command_runs_drops_its_block_at_the_end() {
        let mut p = parser_with_history(4, 40, 100);
        p.process(b"$ long\r\n\x1b]133;C\x07out\r\n");
        p.screen_mut().set_size(crate::term::vt_size(4), crate::term::vt_size(20));
        p.process(b"\x1b]133;D;0\x07");
        assert!(p.callbacks().blocks.is_empty(), "its start is in the old numbering");
    }

    fn report(state: ProgressState, percent: Option<u8>) -> Option<Progress> {
        Some(Progress { state, percent })
    }

    /// OSC 9;4: each state sets the bar, state 0 clears it. A percentage is clamped to 100 and one that is not a
    /// number is dropped; an unknown state, a state that is not a number and a missing state change nothing.
    #[test]
    fn progress_reports_set_and_clear_the_bar() {
        let mut p = parser(10, 40);
        assert_eq!(p.callbacks().progress, None);
        p.process(b"\x1b]9;4;1;42\x07");
        assert_eq!(p.callbacks().progress, report(ProgressState::Normal, Some(42)));
        // Busy without a percentage, even when the report sends one.
        p.process(b"\x1b]9;4;3;0\x1b\\");
        assert_eq!(p.callbacks().progress, report(ProgressState::Indeterminate, None));
        p.process(b"\x1b]9;4;2;7\x07");
        assert_eq!(p.callbacks().progress, report(ProgressState::Error, Some(7)));
        p.process(b"\x1b]9;4;4\x07");
        assert_eq!(p.callbacks().progress, report(ProgressState::Paused, None));
        p.process(b"\x1b]9;4;1\x07");
        assert_eq!(p.callbacks().progress, report(ProgressState::Normal, None), "no percentage");
        p.process(b"\x1b]9;4;1;150\x07");
        assert_eq!(p.callbacks().progress, report(ProgressState::Normal, Some(100)), "clamped");
        p.process(b"\x1b]9;4;1;99999999999999999999999\x07");
        assert_eq!(p.callbacks().progress, report(ProgressState::Normal, Some(100)), "saturates");
        p.process(b"\x1b]9;4;1;x\x07");
        assert_eq!(p.callbacks().progress, report(ProgressState::Normal, None), "not a number");
        p.process(b"\x1b]9;4;1;30\x07");
        for ignored in [&b"\x1b]9;4;5;90\x07"[..], b"\x1b]9;4;x;90\x07", b"\x1b]9;4;\x07", b"\x1b]9;4\x07"] {
            p.process(ignored);
            assert_eq!(p.callbacks().progress, report(ProgressState::Normal, Some(30)), "{ignored:?}");
        }
        p.process(b"\x1b]9;4;0\x07");
        assert_eq!(p.callbacks().progress, None);
        // A clear with a percentage clears too.
        p.process(b"\x1b]9;4;1;5\x07\x1b]9;4;0;50\x07");
        assert_eq!(p.callbacks().progress, None);
    }

    /// A progress report is no notification and no prompt mark, and the busy states are the ones an agent or a tab
    /// shows as working.
    #[test]
    fn progress_is_neither_a_notice_nor_a_prompt_and_busy_states_spin() {
        let mut p = parser(10, 40);
        p.process(b"\x1b]9;4;1;50\x07\x1b]9;4;3;0\x07");
        assert_eq!(p.callbacks().notice, None);
        assert!(!p.callbacks().prompt);
        let busy = |state, percent| Progress { state, percent }.busy();
        assert!(busy(ProgressState::Normal, Some(5)) && busy(ProgressState::Normal, None));
        assert!(busy(ProgressState::Indeterminate, None));
        assert!(!busy(ProgressState::Error, None) && !busy(ProgressState::Paused, Some(3)));
        // A spinner stands for a busy report with no percentage only.
        let spins = |state, percent| Progress { state, percent }.spins();
        assert!(!spins(ProgressState::Normal, Some(5)));
        assert!(spins(ProgressState::Normal, None) && spins(ProgressState::Indeterminate, None));
        assert!(!spins(ProgressState::Paused, None));
    }

    /// Every prompt mark (the shell is back) clears the bar, the way it ends a title the program set.
    #[test]
    fn a_prompt_mark_clears_the_progress_report() {
        for mark in [&b"\x1b]7;file://h/tmp\x07"[..], b"\x1b]9;9;C:\\x\x1b\\", b"\x1b]133;A\x07", b"\x1b]133;D;0\x07"] {
            let mut p = parser(10, 40);
            p.process(b"\x1b]9;4;3;0\x07");
            assert!(p.callbacks().progress.is_some());
            p.process(mark);
            assert_eq!(p.callbacks().progress, None, "{mark:?}");
        }
    }

    /// OSC 7501: feature detection query is answered in order with device attributes, and status reports set, update
    /// and clear records across ids, ended by BEL or ST. `state=clear`, RIS and prompt marks take them back.
    #[test]
    fn agent_state_reports_set_and_clear() {
        use crate::hooks::Agent;
        let mut p = parser(10, 40);
        let summary = |p: &crate::vt100::Parser<Callbacks>| {
            p.callbacks().agent_report.as_ref().map(|r| (r.state, r.kind, r.app, r.msg.clone()))
        };
        // Feature detection query answered immediately, before the primary DA query that follows it.
        let reply = answer(&mut p, b"\x1b]7501;?\x1b\\\x1b[c");
        assert_eq!(
            reply,
            format!("{}\x1b[?1;2c", std::str::from_utf8(STATUS_QUERY_REPLY).unwrap()),
            "7501 reply must precede CSI c reply"
        );
        assert_eq!(p.callbacks().agent_report, None, "the query is no report");
        assert!(!p.callbacks().agent_report_changed);
        p.process(b"\x1b]7501;state=idle:app=opencode\x1b\\");
        assert_eq!(summary(&p), Some((ReportState::Idle, None, Some(Agent::OpenCode), None)));
        assert!(std::mem::take(&mut p.callbacks_mut().agent_report_changed));
        p.process(b"\x1b]7501;state=working:id=ses_e0c5:app=opencode:title=TmV3IHNlc3Npb24=\x1b\\");
        assert_eq!(summary(&p), Some((ReportState::Working, None, Some(Agent::OpenCode), None)));
        assert!(std::mem::take(&mut p.callbacks_mut().agent_report_changed));
        p.process(b"\x1b]7501;state=working:id=ses_e0c5:app=opencode:title=b3RoZXI=\x1b\\");
        assert!(!p.callbacks().agent_report_changed, "the same state again is no change");
        p.process(b"\x1b]7501;state=done:app=codex\x07");
        assert_eq!(summary(&p), Some((ReportState::Done, None, Some(Agent::Codex), None)));
        p.process(b"\x1b]7501;state=blocked:app=codex:kind=permission\x07");
        assert_eq!(summary(&p), Some((ReportState::Blocked, Some(ReportKind::Permission), Some(Agent::Codex), None)));
        p.process(b"\x1b]7501;state=error:app=zed\x07");
        assert_eq!(summary(&p), Some((ReportState::Error, None, None, None)), "an app NOBLE does not know");
        for ignored in [&b"\x1b]7501;state=sleeping:app=codex\x07"[..], b"\x1b]7501;app=codex\x07", b"\x1b]7501\x07"] {
            p.process(ignored);
            assert_eq!(summary(&p), Some((ReportState::Error, None, None, None)), "{ignored:?}");
        }
        p.process(b"\x1b]7501;state=clear\x07");
        assert_eq!(p.callbacks().agent_report, None);
        assert!(p.callbacks().agent_report_changed);
        assert!(!p.callbacks().prompt && p.callbacks().notice.is_none(), "a report is no prompt mark or notice");
        for mark in [&b"\x1b]7;file://h/tmp\x07"[..], b"\x1b]9;9;C:\\x\x1b\\", b"\x1b]133;A\x07", b"\x1b]133;D;0\x07"] {
            p.process(b"\x1b]7501;state=working:app=codex\x07");
            p.process(mark);
            assert_eq!(p.callbacks().agent_report, None, "the agent exited: {mark:?}");
        }
        // Full reset (RIS) clears every record too.
        p.process(b"\x1b]7501;state=working:app=claude-code\x1b\\");
        assert_eq!(summary(&p), Some((ReportState::Working, None, Some(Agent::Claude), None)));
        crate::term::pane::feed(&mut p, b"\x1bc");
        assert_eq!(p.callbacks().agent_report, None, "RIS clears all records");
    }

    /// OSC 7501 parsing per specification: whitespace trimming, last key wins, malformed pairs skipped, unknown keys
    /// ignored, base64 with optional padding, control chars refused, bidi disarmed, bad id ignored, and all limits
    /// enforced before touching stored records.
    #[test]
    fn osc_7501_parsing_validation_and_limits() {
        use crate::hooks::Agent;
        let mut p = parser(10, 40);
        let b64 = |s: &str| util::base64_encode(s.as_bytes());

        // Whitespace around keys/values, malformed pair skipped, unknown key ignored, last key wins, unpadded base64.
        let unpadded = b64("Run cargo test").trim_end_matches('=').to_string();
        let seq = format!(
            "\x1b]7501; state = working : broken : bad!key=1 : state = blocked : kind = question : kind = permission : future = 123 : app = claude-code : msg = {unpadded} \x1b\\"
        );
        p.process(seq.as_bytes());
        let r = p.callbacks().agent_report.clone().expect("report");
        assert_eq!(r.state, ReportState::Blocked);
        assert_eq!(r.kind, Some(ReportKind::Permission));
        assert_eq!(r.app, Some(Agent::Claude));
        assert_eq!(r.msg.as_deref(), Some("Run cargo test"));

        // Bidi override and invisible format characters are stripped; long messages are truncated to 120 cols.
        let bidi = b64("Approve \u{202e}evil\u{200b} command");
        p.process(format!("\x1b]7501;state=blocked:kind=permission:app=claude-code:msg={bidi}\x1b\\").as_bytes());
        assert_eq!(p.callbacks().agent_report.as_ref().unwrap().msg.as_deref(), Some("Approve evil command"));
        let long = b64(&"x".repeat(200));
        p.process(format!("\x1b]7501;state=blocked:kind=auth:app=claude-code:msg={long}\x1b\\").as_bytes());
        let msg = p.callbacks().agent_report.as_ref().unwrap().msg.as_deref().unwrap();
        assert_eq!(util::width(msg), 120);
        assert!(msg.ends_with('…'));

        // Bad ids, bad base64, control characters in msg/title, and limit violations discard the whole report without
        // touching the existing record.
        let before = p.callbacks().agent_report.clone();
        let bad_reports: Vec<String> = vec![
            // Bad ids: empty, leading/trailing/double slash, comma (in value set, not id segment set).
            "state=idle:id=".into(),
            "state=idle:id=/a".into(),
            "state=idle:id=a/".into(),
            "state=idle:id=a//b".into(),
            "state=idle:id=a,b".into(),
            // Id limits: > 8 levels, segment > 32, total > 128.
            "state=idle:id=a/b/c/d/e/f/g/h/i".into(),
            format!("state=idle:id={}", "a".repeat(33)),
            format!(
                "state=idle:id={}/{}/{}/{}/{}",
                "a".repeat(30),
                "b".repeat(30),
                "c".repeat(30),
                "d".repeat(30),
                "e".repeat(10)
            ),
            // Key > 16 bytes, app > 32 bytes.
            format!("{}=1:state=idle", "k".repeat(17)),
            format!("state=idle:app={}", "a".repeat(33)),
            // Bad base64: impossible len%4==1, bad padding, middle '=', base64url '-', invalid UTF-8.
            "state=idle:msg=a".into(),
            "state=idle:msg=YQ===".into(),
            "state=idle:msg=Y=Q=".into(),
            "state=idle:msg=YQ-=".into(),
            "state=idle:msg=//8=".into(),
            // Control chars in decoded msg/title (newline, tab, NUL, DEL, C1).
            format!("state=idle:msg={}", b64("line1\nline2")),
            format!("state=idle:msg={}", b64("col1\tcol2")),
            format!("state=idle:msg={}", b64("a\x00b")),
            format!("state=idle:msg={}", b64("a\x7fb")),
            format!("state=idle:title={}", b64("a\u{85}b")),
            // Encoded/decoded size limits for msg (2732/2048) and title (256/192), and whole sequence (4096).
            format!("state=idle:msg={}", "A".repeat(2736)),
            format!("state=idle:title={}", "A".repeat(260)),
            format!("state=idle:x={}", "a".repeat(4090)),
        ];
        for body in &bad_reports {
            p.process(format!("\x1b]7501;{body}\x1b\\").as_bytes());
            assert_eq!(p.callbacks().agent_report, before, "must ignore: {body}");
        }
        // An `app` with characters outside `[A-Za-z0-9_.+-]` (but inside value set) is treated as absent, not discarded.
        p.process(b"\x1b]7501;state=working:app=bad,app\x1b\\");
        assert_eq!(p.callbacks().agent_report.as_ref().unwrap().state, ReportState::Working);
        assert_eq!(p.callbacks().agent_report.as_ref().unwrap().app, None);
    }

    /// Per-id records: children never overwrite root, blocked anywhere wins, parent/child clearing removes descendants
    /// only, `app` inherits from nearest ancestor, and the 256-record cap evicts the least recently updated record.
    #[test]
    fn osc_7501_records_hierarchy_clearing_and_cap() {
        use crate::hooks::Agent;
        let mut p = parser(10, 40);
        let b64 = |s: &str| util::base64_encode(s.as_bytes());

        // Root working with app=claude-code; two children working, then one child blocked (inherits app from root).
        p.process(b"\x1b]7501;state=working:app=claude-code\x1b\\");
        p.process(b"\x1b]7501;state=working:id=worker/a\x1b\\");
        let approve = b64("Approve Bash?");
        p.process(format!("\x1b]7501;state=blocked:kind=permission:id=worker/b:msg={approve}\x1b\\").as_bytes());
        let r = p.callbacks().agent_report.clone().unwrap();
        assert_eq!(
            (r.state, r.kind, r.app, r.msg.as_deref()),
            (ReportState::Blocked, Some(ReportKind::Permission), Some(Agent::Claude), Some("Approve Bash?"))
        );

        // Child `worker/a` finishes: blocked child still wins.
        p.process(b"\x1b]7501;state=done:id=worker/a\x1b\\");
        assert_eq!(p.callbacks().agent_report.as_ref().unwrap().state, ReportState::Blocked);

        // Clearing `worker/b` does not clear `worker/a` or `worker2`, and root is still Working (`worker/a`'s Done does
        // not overwrite root).
        p.process(b"\x1b]7501;state=working:id=worker2\x1b\\");
        p.process(b"\x1b]7501;state=clear:id=worker/b\x1b\\");
        assert_eq!(p.callbacks().agent_report.as_ref().unwrap().state, ReportState::Working);
        assert_eq!(p.callbacks().agent_report.as_ref().unwrap().app, Some(Agent::Claude));

        // Clearing `worker` removes `worker/a` beneath it, but keeps `worker2` and root.
        p.process(b"\x1b]7501;state=clear:id=worker\x1b\\");
        assert!(!p.callbacks().status_records.contains_key("worker/a"));
        assert!(p.callbacks().status_records.contains_key("worker2"));
        assert!(p.callbacks().status_records.contains_key(""));

        // Nearest-ancestor `app` inheritance: `team` overrides root's `claude-code` with `codex` for `team/sub`.
        p.process(b"\x1b]7501;state=working:id=team:app=codex\x1b\\");
        p.process(b"\x1b]7501;state=blocked:kind=question:id=team/sub\x1b\\");
        assert_eq!(p.callbacks().agent_report.as_ref().unwrap().app, Some(Agent::Codex));
        p.process(b"\x1b]7501;state=clear\x1b\\");
        assert!(p.callbacks().status_records.is_empty());

        // Cap: inserting more than MAX_STATUS_RECORDS evicts the least recently updated record.
        for i in 0..=MAX_STATUS_RECORDS {
            p.process(format!("\x1b]7501;state=working:id=r{i}\x1b\\").as_bytes());
        }
        assert_eq!(p.callbacks().status_records.len(), MAX_STATUS_RECORDS);
        assert!(!p.callbacks().status_records.contains_key("r0"), "oldest record evicted");
        assert!(p.callbacks().status_records.contains_key(&format!("r{MAX_STATUS_RECORDS}")));
    }

    /// `progress_changed` is set when the stored report changes and only then; the app takes it once.
    #[test]
    fn a_progress_change_is_flagged_and_a_repeat_is_not() {
        let mut p = parser(10, 40);
        p.process(b"\x1b]9;4;3;0\x07");
        assert!(std::mem::take(&mut p.callbacks_mut().progress_changed));
        assert!(!p.callbacks().progress_changed, "taken");
        p.process(b"\x1b]9;4;3;0\x07");
        assert!(!p.callbacks().progress_changed, "the same report again");
        p.process(b"\x1b]9;4;1;10\x07");
        assert!(p.callbacks().progress_changed);
        p.callbacks_mut().progress_changed = false;
        p.process(b"\x1b]9;4;0\x07");
        assert!(p.callbacks().progress_changed, "cleared");
        p.callbacks_mut().progress_changed = false;
        p.process(b"\x1b]9;4;0\x07");
        assert!(!p.callbacks().progress_changed, "clearing nothing changes nothing");
    }

    /// Kitty keyboard protocol: a push is the active flags, a pop removes the top, and the query is answered even
    /// when nothing was pushed. A pop past the bottom empties the stack and never panics.
    #[test]
    fn kitty_push_pop_and_query() {
        let mut p = parser(10, 40);
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?0u", "nothing pushed: still answered");
        p.process(b"\x1b[>1u");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?1u");
        p.process(b"\x1b[>0u");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?0u", "the top entry is the active one");
        p.process(b"\x1b[<u");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?1u", "a pop without a count pops one");
        p.process(b"\x1b[<0u");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?0u", "a zero count pops one too");
        p.process(b"\x1b[>1u\x1b[>1u\x1b[<9u");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?0u", "popping more than present empties it");
        p.process(b"\x1b[<u");
        assert!(p.callbacks().kitty[0].is_empty());
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?0u");
    }

    /// Only the flags NOBLE supports are stored, so a query reports what NOBLE does: push 5 reports 1.
    #[test]
    fn kitty_flags_are_masked_to_the_supported_ones() {
        let mut p = parser(10, 40);
        p.process(b"\x1b[>5u");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?1u", "push 5 reports 1");
        p.process(b"\x1b[>2u");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?0u");
        p.process(b"\x1b[=65535u");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?1u", "replace with all bits reports 1");
        p.process(b"\x1b[>65534u");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?0u", "65534 has no supported bit");
    }

    /// `CSI = f ; m u`: mode 1 (or none) replaces the top entry, 2 sets its bits, 3 clears them. Any other mode
    /// changes nothing.
    #[test]
    fn kitty_set_replaces_sets_and_clears_the_top() {
        let mut p = parser(10, 40);
        p.process(b"\x1b[>0u\x1b[=1u");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?1u", "no mode is replace");
        p.process(b"\x1b[=0;2u");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?1u", "set no bits");
        p.process(b"\x1b[=1;3u");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?0u", "clear bit 1");
        p.process(b"\x1b[=1;2u");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?1u", "set bit 1");
        p.process(b"\x1b[=0;1u");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?0u", "replace with 0");
        p.process(b"\x1b[=1;4u\x1b[=1;9u\x1b[=1;0u");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?0u", "other modes change nothing");
        assert_eq!(p.callbacks().kitty[0].len(), 1, "and push nothing");
    }

    /// On an empty stack a set pushes its result, one entry; an ignored mode pushes nothing.
    #[test]
    fn kitty_set_on_an_empty_stack_pushes_the_result() {
        let mut p = parser(10, 40);
        p.process(b"\x1b[=1;2u");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?1u");
        assert_eq!(p.callbacks().kitty[0].len(), 1);
        p.process(b"\x1b[<u");
        p.process(b"\x1b[=1;3u");
        assert_eq!(p.callbacks().kitty[0].len(), 1, "a clear on empty pushes the (empty) result");
        p.process(b"\x1b[<u");
        p.process(b"\x1b[=1;4u");
        assert!(p.callbacks().kitty[0].is_empty(), "an ignored mode on an empty stack pushes nothing");
    }

    /// Each screen has its own stack: a push on the alternate screen leaves the main one at 0, and the main stack
    /// is active again after the alternate screen is left.
    #[test]
    fn kitty_stacks_are_per_screen() {
        let mut p = parser(10, 40);
        p.process(b"\x1b[?1049h\x1b[>1u");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?1u", "pushed on the alternate screen");
        p.process(b"\x1b[?1049l");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?0u", "the main stack is still empty");
        p.process(b"\x1b[>1u");
        p.process(b"\x1b[?1049h");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?1u", "the alternate stack kept its entry");
        p.process(b"\x1b[<u\x1b[?1049l");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?1u", "a pop on the alternate screen leaves main alone");
        p.process(b"\x1b[<u");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?0u");
    }

    /// The stack keeps 16 entries: a push past that drops the oldest, so the bottom 1 is gone after 17 pushes.
    #[test]
    fn kitty_stack_keeps_the_newest_sixteen() {
        let mut p = parser(10, 40);
        p.process(b"\x1b[>1u");
        p.process(&b"\x1b[>0u".repeat(16));
        assert_eq!(p.callbacks().kitty[0].len(), 16);
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?0u");
        p.process(b"\x1b[<16u");
        assert!(p.callbacks().kitty[0].is_empty(), "the oldest entry, the 1, was dropped by the cap");
    }

    /// A full reset (RIS, as `pane::feed` sees it) and the shell's prompt mark both clear the stacks of both
    /// screens: a program that exited without popping leaves nothing behind.
    #[test]
    fn kitty_stacks_are_cleared_by_a_reset_and_by_the_prompt() {
        let mut p = parser(10, 40);
        let push_both = b"\x1b[>1u\x1b[?1049h\x1b[>1u\x1b[?1049l";
        p.process(push_both);
        crate::term::pane::feed(&mut p, b"\x1bc");
        assert!(p.callbacks().kitty[0].is_empty() && p.callbacks().kitty[1].is_empty(), "RIS");
        p.process(push_both);
        p.process(b"\x1b]133;A\x07");
        assert!(p.callbacks().kitty[0].is_empty() && p.callbacks().kitty[1].is_empty(), "the prompt mark");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?0u");
    }

    /// Sequences that only look like kitty ones (modifyOtherKeys, a CSI u with no intermediate) push nothing.
    #[test]
    fn kitty_ignores_other_sequences() {
        let mut p = parser(10, 40);
        p.process(b"\x1b[>4;2m\x1b[1u");
        assert!(p.callbacks().kitty[0].is_empty() && p.callbacks().kitty[1].is_empty());
        assert!(!p.callbacks().kitty_asked(), "and a CSI u that is not a query does not ask");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?0u");
    }

    /// The query `CSI ? u` sets `kitty_asked`, whether or not anything is pushed; the answer is unchanged.
    #[test]
    fn kitty_query_sets_asked() {
        let mut p = parser(10, 40);
        assert!(!p.callbacks().kitty_asked());
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?0u");
        assert!(p.callbacks().kitty_asked(), "a query with nothing pushed asks");
        p.process(b"\x1b[>1u");
        assert!(!p.callbacks().kitty_asked(), "the push below cleared it");
        assert_eq!(answer(&mut p, b"\x1b[?u"), "\x1b[?1u");
        assert!(p.callbacks().kitty_asked(), "and a query with flag 1 pushed asks again");
    }

    /// A push clears `kitty_asked` even when the masked flags are 0: the program manages the protocol itself.
    #[test]
    fn kitty_push_or_set_clears_asked_on_either_screen() {
        let mut p = parser(10, 40);
        let sequences: [&[u8]; 8] = [
            b"\x1b[>1u",
            b"\x1b[>0u",
            b"\x1b[>5u",
            b"\x1b[=1;2u",
            b"\x1b[=0;3u",
            b"\x1b[=1;9u",
            b"\x1b[?1049h\x1b[>1u\x1b[?1049l",
            b"\x1b[?1049h\x1b[=0;1u\x1b[?1049l",
        ];
        for sequence in sequences {
            p.process(b"\x1b[?u");
            assert!(p.callbacks().kitty_asked());
            p.process(sequence);
            assert!(!p.callbacks().kitty_asked(), "{sequence:?} clears it");
        }
    }

    /// A pop does not set `kitty_asked`, and it leaves an ask that is already there alone.
    #[test]
    fn kitty_pop_neither_sets_nor_clears_asked() {
        let mut p = parser(10, 40);
        p.process(b"\x1b[<u\x1b[<3u");
        assert!(!p.callbacks().kitty_asked(), "a pop alone does not ask");
        p.process(b"\x1b[?u\x1b[<u");
        assert!(p.callbacks().kitty_asked(), "a pop after the query keeps the ask");
    }

    /// The ask does not depend on the shown screen: a query on the alternate screen is seen on the main one, and a
    /// push on the main screen clears it on the alternate one.
    #[test]
    fn kitty_asked_is_independent_of_the_shown_screen() {
        let mut p = parser(10, 40);
        p.process(b"\x1b[?1049h\x1b[?u\x1b[?1049l");
        assert!(p.callbacks().kitty_asked(), "asked on the alternate screen, shown main");
        p.process(b"\x1b[?1049h");
        assert!(p.callbacks().kitty_asked(), "and still asked back on the alternate screen");
        p.process(b"\x1b[?1049l\x1b[>0u");
        assert!(!p.callbacks().kitty_asked(), "a push on the main screen clears it everywhere");
        p.process(b"\x1b[?1049h");
        assert!(!p.callbacks().kitty_asked());
    }

    /// RIS and the prompt mark both clear `kitty_asked`, as they clear the stacks.
    #[test]
    fn kitty_asked_is_cleared_by_a_reset_and_by_the_prompt() {
        let mut p = parser(10, 40);
        p.process(b"\x1b[?u");
        crate::term::pane::feed(&mut p, b"\x1bc");
        assert!(!p.callbacks().kitty_asked(), "RIS");
        p.process(b"\x1b[?u");
        p.process(b"\x1b]133;A\x07");
        assert!(!p.callbacks().kitty_asked(), "the prompt mark");
    }

    /// The DECRQM answer for DECSET 9001. On Windows the mode is answered: 1 on, 2 off. Elsewhere nothing turns it on,
    /// so NOBLE does not recognize it (0) and a program that probes it does not switch it on.
    fn win32_reply(on: bool) -> &'static str {
        match (cfg!(windows), on) {
            (true, true) => "\x1b[?9001;1$y",
            (true, false) => "\x1b[?9001;2$y",
            (false, _) => "\x1b[?9001;0$y",
        }
    }

    /// win32-input-mode (DECSET 9001) is set and reset by `h` and `l` (also among other modes of one sequence), and
    /// DECRQM answers it on Windows (see `win32_reply`).
    #[test]
    fn win32_input_mode_is_set_reset_and_answered() {
        let mut p = parser(10, 40);
        assert_eq!(answer(&mut p, b"\x1b[?9001$p"), win32_reply(false), "supported, off");
        p.process(b"\x1b[?9001h");
        assert!(p.callbacks().win32_input());
        assert_eq!(answer(&mut p, b"\x1b[?9001$p"), win32_reply(true));
        p.process(b"\x1b[?9001l");
        assert!(!p.callbacks().win32_input());
        assert_eq!(answer(&mut p, b"\x1b[?9001$p"), win32_reply(false));
        p.process(b"\x1b[?1004;9001h");
        assert!(p.callbacks().win32_input() && p.callbacks().mode_on(FOCUS_REPORTS));
        p.process(b"\x1b[?1004;9001l");
        assert!(!p.callbacks().win32_input() && !p.callbacks().mode_on(FOCUS_REPORTS));
    }

    /// The mode is not one of the modes a reset clears: a full reset (RIS, as `pane::feed` sees it) keeps it, while the
    /// other tracked modes are cleared. ConPTY sets it once at startup, so a program's reset must not take it away.
    #[test]
    fn win32_input_mode_survives_a_reset() {
        let mut p = parser(10, 40);
        p.process(b"\x1b[?9001h\x1b[?1004h");
        crate::term::pane::feed(&mut p, b"\x1bc");
        assert!(p.callbacks().win32_input(), "RIS keeps it");
        assert!(!p.callbacks().mode_on(FOCUS_REPORTS), "RIS still clears the other tracked modes");
        p.callbacks_mut().reset_modes();
        assert!(p.callbacks().win32_input(), "the end of the program keeps it too");
        p.process(b"\x1b[?9001l");
        assert!(!p.callbacks().win32_input());
    }
}
