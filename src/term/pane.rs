//! A single terminal panel: a real PTY (ConPTY/Unix pty) + the vt100 emulator.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::pty::{CommandBuilder, MasterPty, PaneChild, PtySize, native_pty_system};
use anyhow::{Context, Result};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

use crate::config::TerminalCfg;
use crate::event::AppEvent;
use crate::term::colors::{SCHEME_NOTICES, SharedColors, Terminator};
use crate::term::integration;
use crate::term::layout::PaneId;
use crate::util;

use super::blocks::{CommandBlock, retain_live};
use super::input::KeyMode;
#[cfg(test)]
use super::osc::same_host;
pub use super::osc::{
    AgentReport, Callbacks, FOCUS_REPORTS, Hyperlink, Progress, ProgressState, ReportKind, ReportState,
    STATUS_QUERY_REPLY, cwd_url_host, is_network_path, msys_to_windows, parse_cwd_url, windows_cwd,
};

/// The stable number of the first line of the live screen: lines scrolled out so far plus the scrollback length.
/// Line `n` of the scrollback is `history_dropped + n`; it keeps its number while output scrolls (a full scrollback
/// included) and while the screen grows, and changes only with the `reflow_epoch`.
pub(super) fn screen_base(screen: &crate::vt100::Screen) -> usize {
    screen.history_dropped() + screen.scrollback_len()
}

/// Text of columns `from..to` on a stable line (see `screen_base`), or `None` if the line is gone. The visible
/// scroll position is preserved.
pub(super) fn span_text(screen: &mut crate::vt100::Screen, line: usize, from: u16, to: u16) -> Option<String> {
    // A line that scrolled out of the scrollback is not there any more.
    let line = line.checked_sub(screen.history_dropped())?;
    let current = screen.scrollback();
    let history = screen.scrollback_len();
    let (row, offset) = if line >= history { (line - history, 0) } else { (0, history - line) };
    screen.set_scrollback(offset);
    let text = screen.rows(from, to.saturating_sub(from)).nth(row);
    screen.set_scrollback(current);
    text
}

/// The numbers `Pane::step_command` works with: the screen's rows, the lines scrolled out of history, the scrollback
/// length and the scroll offset now.
fn view_numbers(p: &crate::vt100::Parser<Callbacks>) -> (usize, usize, usize, usize) {
    let screen = p.screen();
    (
        crate::term::screen_size(screen).0 as usize,
        screen.history_dropped(),
        screen.scrollback_len(),
        screen.scrollback(),
    )
}

/// The scroll offset that puts the stable line `line` in the middle of a view `rows` high.
fn centered_offset(line: usize, rows: usize, dropped: usize, history: usize) -> usize {
    let top = line.saturating_sub(dropped).saturating_sub(rows / 2);
    history.saturating_sub(top)
}

/// The parts of a paste: the start and end markers (empty without bracketed paste) around the body. Inside
/// bracketed paste every control character is dropped except tab and the carriage return that line breaks became
/// (C0 without `\t`/`\r`, DEL and the C1 range U+0080..U+009F): a pasted `ESC[201~` would otherwise end the paste
/// early, and a pasted Ctrl+C or Ctrl+D would reach the tty (SIGINT, end of input), the shell would leave paste
/// mode and the rest of the clipboard would run as typed commands. Other terminals sanitize the same way. Without
/// bracketed paste the text is sent as it is (a paste with line breaks is confirmed first, `App::paste_into`).
fn paste_parts(text: &str, bracketed: bool) -> (&'static str, String, &'static str) {
    let body = text.replace("\r\n", "\r").replace('\n', "\r");
    if bracketed {
        let clean = body.chars().filter(|c| matches!(c, '\t' | '\r') || !c.is_control()).collect();
        ("\x1b[200~", clean, "\x1b[201~")
    } else {
        ("", body, "")
    }
}

/// Pane title: the process name from the shell's OSC title. `C:\WINDOWS\system32\cmd.exe`
/// → `cmd`, `vim - notes.md` → `vim`. `fallback` when there is no title.
pub fn process_label(title: &str, fallback: &str) -> String {
    let source = if title.trim().is_empty() { fallback.trim() } else { title.trim() };
    if source.is_empty() {
        return "shell".into();
    }
    let head = title_head(source);
    // If it looks like a path, take the last segment.
    let leaf = if head.contains('\\') || head.contains('/') {
        head.replace('\\', "/").trim_end_matches('/').rsplit('/').next().unwrap_or(head).to_string()
    } else {
        head.to_string()
    };
    let bare = strip_program_ext(&leaf).unwrap_or(&leaf).trim();
    let label = if bare.is_empty() { "shell" } else { bare };
    util::truncate(label, 28)
}

/// The part of a title that names the program: what stands before ` - ` or ` | ` (`vim - notes.md`).
fn title_head(title: &str) -> &str {
    title.split(" - ").next().unwrap_or(title).split(" | ").next().unwrap_or(title).trim()
}

/// `name` without its program file extension; `None` when it has none.
fn strip_program_ext(name: &str) -> Option<&str> {
    // Compared by bytes: `to_lowercase` can change the length ("İ", "K") and the cut would miss.
    [".exe", ".cmd", ".bat", ".com"].iter().find_map(|ext| {
        let cut = name.len().checked_sub(ext.len())?;
        name.get(cut..).filter(|tail| tail.eq_ignore_ascii_case(ext)).map(|_| &name[..cut])
    })
}

/// Whether a window title names a folder rather than a program: it holds a path (a shell that titles its prompt with
/// the folder, `MINGW64:/c/x/claude-app`; an editor's `notes.md (~/claude-app) - VIM`) or has bash's
/// `user@host: folder` form (also what an `ssh` session shows). A path to a program file is the program itself.
pub(super) fn names_a_folder(title: &str) -> bool {
    let head = title_head(title.trim());
    let user_at_host = head.split_once(':').is_some_and(|(who, _)| {
        !who.contains(char::is_whitespace)
            && who.split_once('@').is_some_and(|(user, host)| !user.is_empty() && !host.is_empty())
    });
    user_at_host || (head.contains(['/', '\\']) && strip_program_ext(head).is_none())
}

/// The command on a command block's typed line, past the prompt before it (`~/app $ cargo test` → `cargo test`).
/// The prompt ends at the first `$ `, `# `, `% `, `> ` or `❯ `; a line with none of them has no known prompt, so
/// nothing is guessed (`None`), and neither is a prompt with nothing typed after it.
fn typed_command(line: &str) -> Option<String> {
    const MARKS: [&str; 5] = ["$ ", "# ", "% ", "> ", "❯ "];
    let past = MARKS.iter().filter_map(|mark| line.find(mark).map(|i| i + mark.len())).min()?;
    let typed = line[past..].trim();
    (!typed.is_empty()).then(|| typed.to_string())
}

#[derive(Clone, Debug)]
pub struct ShellSpec {
    pub program: String,
    pub args: Vec<String>,
    /// Directory of the bash/zsh/fish integration scripts (`term::integration`);
    /// `None` starts the shell exactly as configured.
    pub integration: Option<PathBuf>,
}

impl ShellSpec {
    pub fn new(program: impl Into<String>, args: Vec<String>) -> ShellSpec {
        ShellSpec { program: program.into(), args, integration: None }
    }

    pub fn label(&self) -> String {
        process_label("", &self.program)
    }

    fn kind(&self) -> ShellKind {
        match self.label().to_lowercase().as_str() {
            "pwsh" | "powershell" => ShellKind::PowerShell,
            "cmd" => ShellKind::Cmd,
            "wsl" if cfg!(windows) => ShellKind::Wsl,
            // `bash` on a Windows PATH is often `System32\bash.exe`, WSL's launcher: a Linux bash that
            // cannot read a Windows `--rcfile` (it would skip `~/.bashrc` too). Git Bash's is not there.
            "bash" if cfg!(windows) && is_windows_system_program(&self.program) => ShellKind::Wsl,
            "bash" => ShellKind::Bash,
            "zsh" => ShellKind::Zsh,
            "fish" => ShellKind::Fish,
            _ => ShellKind::Posix,
        }
    }

    /// The system `zshenv` that keeps NOBLE's zsh integration from loading, when this is a zsh pane
    /// that should have it (see `integration::system_zshenv_forcing_zdotdir`).
    pub fn zsh_integration_blocked(&self) -> Option<PathBuf> {
        (matches!(self.kind(), ShellKind::Zsh) && self.integration_dir().is_some())
            .then(integration::system_zshenv_forcing_zdotdir)
            .flatten()
    }

    /// cmd.exe (it cannot start in a UNC directory, see `Pane::spawn`).
    pub fn is_cmd(&self) -> bool {
        matches!(self.kind(), ShellKind::Cmd)
    }

    /// WSL (`wsl.exe` or Windows `System32\bash.exe`): runs a Linux shell where Windows file paths cannot be passed
    /// directly.
    pub fn is_wsl(&self) -> bool {
        matches!(self.kind(), ShellKind::Wsl)
    }

    /// Do the user's PowerShell arguments already run something (`-Command`, `-File`, `-EncodedCommand`,
    /// any abbreviation PowerShell accepts)? Then NOBLE adds no `-Command` of its own: PowerShell would
    /// take everything after the first one as a single command and the user's would break.
    fn pwsh_runs_own_command(&self) -> bool {
        self.args.iter().any(|a| {
            let Some(name) = a.strip_prefix('-').or_else(|| a.strip_prefix('/')) else { return false };
            let name = name.split(':').next().unwrap_or(name).to_ascii_lowercase();
            matches!(name.as_str(), "c" | "f" | "e" | "ec")
                || (name.len() >= 3 && ["command", "file", "encodedcommand"].iter().any(|full| full.starts_with(&name)))
        })
    }

    /// The integration directory, unless this shell has none or the user's
    /// arguments skip the startup files (or run a command instead).
    fn integration_dir(&self) -> Option<&Path> {
        let dir = self.integration.as_deref()?;
        let skip: &[&str] = match self.kind() {
            ShellKind::Bash => &["--norc", "--rcfile", "--init-file", "-c"],
            ShellKind::Zsh => &["-f", "--no-rcs", "-c"],
            // The README documents these as "start the shell untouched" (fish would still run
            // `--init-command` with `-N`, but the opt-out is kept for every shell alike).
            ShellKind::Fish => &["-N", "--no-config", "-c", "--command"],
            _ => return None,
        };
        (!self.args.iter().any(|a| skip.contains(&a.as_str()))).then_some(dir)
    }

    /// Does NOBLE's shell integration reach this shell with these arguments? `noble doctor` reports it. It mirrors
    /// `args_with_command`, `extra_env` and `integration_dir`: PowerShell's prompt hook is added unless its arguments
    /// run a command of their own, cmd's PROMPT only when PROMPT is unset, the Unix shells through their scripts
    /// (`integration` must be set), and the other shells (sh, WSL, …) get none.
    pub fn integration_applies(&self) -> bool {
        match self.kind() {
            ShellKind::PowerShell => !self.pwsh_runs_own_command(),
            ShellKind::Cmd => std::env::var("PROMPT").is_err(),
            ShellKind::Bash | ShellKind::Zsh | ShellKind::Fish => self.integration_dir().is_some(),
            ShellKind::Posix | ShellKind::Wsl => false,
        }
    }

    /// Writes the integration scripts. If that fails the shell starts without them
    /// (a missing `--rcfile` would also skip the user's `~/.bashrc`).
    pub fn prepared(&self) -> ShellSpec {
        let mut spec = self.clone();
        let failed = spec.integration_dir().is_some_and(|dir| integration::install(dir).is_err());
        if failed {
            spec.integration = None;
        }
        spec
    }

    /// Arguments of an interactive shell: the user's own plus the integration.
    fn interactive_args(&self) -> Vec<String> {
        let mut args = Vec::new();
        match (self.kind(), self.integration_dir()) {
            (ShellKind::Bash, Some(dir)) => {
                // A login shell never reads `--rcfile`: the login option is dropped and the
                // login script loads the profile files instead.
                let login = self.args.iter().any(|a| without_bash_login(a).as_deref() != Some(a.as_str()));
                let rc = if login { integration::bash_login_rc(dir) } else { integration::bash_rc(dir) };
                // bash wants long options before single-letter ones.
                args.extend(["--rcfile".into(), rc.display().to_string()]);
                args.extend(self.args.iter().filter_map(|a| without_bash_login(a)));
            }
            (ShellKind::Fish, Some(dir)) => {
                args.extend(self.args.iter().cloned());
                let script = integration::fish_script(dir).display().to_string();
                args.extend(["--init-command".into(), format!("source {}", self.quote(&script))]);
            }
            _ => args.extend(self.args.iter().cloned()),
        }
        args
    }

    /// Quotes one word for this Unix shell (fish escapes inside single quotes differently).
    fn quote(&self, word: &str) -> String {
        match self.kind() {
            ShellKind::Fish => format!("'{}'", word.replace('\\', r"\\").replace('\'', r"\'")),
            // Nushell's single quotes have no escape at all, so a `'` would end them: its double quotes take `\"` and
            // `\\`, and a plain (not `$"…"`) double-quoted string interpolates nothing.
            ShellKind::Posix if self.label().eq_ignore_ascii_case("nu") => {
                format!("\"{}\"", word.replace('\\', r"\\").replace('"', "\\\""))
            }
            _ => format!("'{}'", word.replace('\'', r"'\''")),
        }
    }

    /// Quotes one argument (a file name, say) so this shell passes it to the program
    /// literally, with no expansion or command substitution. `None` when the shell
    /// cannot take the text safely: cmd.exe has no escape for `"` inside quotes and
    /// expands `%…%` / `!…!` even there, so such words are refused (as is any control
    /// character there, and a NUL everywhere). PowerShell and the Unix shells take any
    /// other text.
    pub fn quote_arg(&self, word: &str) -> Option<String> {
        if word.contains('\0') {
            return None;
        }
        match self.kind() {
            ShellKind::PowerShell => Some(pwsh_quote(word)),
            ShellKind::Cmd => {
                if word.chars().any(|c| matches!(c, '"' | '%' | '!') || c.is_control()) {
                    return None;
                }
                // Inside quotes `&|<>^()` are plain text for cmd.exe. The program then splits its
                // command line with the C runtime rules, where backslashes before the closing
                // quote would escape it, so those are doubled.
                let trailing = word.len() - word.trim_end_matches('\\').len();
                Some(format!("\"{word}{}\"", "\\".repeat(trailing)))
            }
            ShellKind::Bash | ShellKind::Zsh | ShellKind::Fish | ShellKind::Posix | ShellKind::Wsl => {
                Some(self.quote(word))
            }
        }
    }

    /// `command` followed by `arg` quoted for this shell (see `quote_arg`); `None` when the
    /// shell cannot take `arg` safely. `command` itself is used as written.
    pub fn command_with_arg(&self, command: &str, arg: &str) -> Option<String> {
        Some(format!("{command} {}", self.quote_arg(arg)?))
    }

    /// Arguments that start the shell so it runs `command` first and then stays
    /// interactive. A prompt hook reporting the working directory is added as well
    /// (so the split and the session record know the real directory).
    pub fn args_with_command(&self, command: Option<&str>) -> Vec<String> {
        let mut args = self.args.clone();
        let cmd = command.filter(|c| !c.trim().is_empty());
        match self.kind() {
            ShellKind::PowerShell if self.pwsh_runs_own_command() => {}
            ShellKind::PowerShell => {
                let script = match cmd {
                    Some(c) => format!("{PWSH_CWD_HOOK}; {c}"),
                    None => PWSH_CWD_HOOK.to_string(),
                };
                args.extend(["-NoExit".into(), "-Command".into(), script]);
            }
            ShellKind::Cmd => {
                // The command is launched via the `NOBLE_LAUNCH` variable (see `extra_env`):
                // cmd.exe does not recognize the `\"` escape, so quoted paths would break.
                if cmd.is_some() {
                    args.extend(["/K".into(), "%NOBLE_LAUNCH%".into()]);
                }
            }
            // WSL: the command runs in Linux, then the user's login shell there takes over. `bash.exe`
            // takes `-c` like bash; `wsl.exe` runs a program with `-e`.
            ShellKind::Wsl => {
                if let Some(c) = cmd {
                    if self.label().eq_ignore_ascii_case("bash") {
                        args.extend(["-c".into(), format!("{c}; exec bash")]);
                    } else {
                        args.extend([
                            "-e".into(),
                            "sh".into(),
                            "-c".into(),
                            format!("{c}; exec \"${{SHELL:-/bin/sh}}\""),
                        ]);
                    }
                }
            }
            ShellKind::Bash | ShellKind::Zsh | ShellKind::Fish | ShellKind::Posix => match cmd {
                None => args = self.interactive_args(),
                Some(c) => {
                    // After the command the same shell takes over, with the integration.
                    let again: Vec<String> = std::iter::once(self.program.as_str())
                        .chain(self.interactive_args().iter().map(String::as_str))
                        .map(|w| self.quote(w))
                        .collect();
                    args.extend(["-c".into(), format!("{c}; exec {}", again.join(" "))]);
                }
            },
        }
        args
    }

    /// Prepares a launcher command for this shell: on Windows the program is
    /// resolved on PATH as `.exe`/`.cmd` and invoked with its full path, so the
    /// `.ps1` shims that trip PowerShell's script policy never come into play.
    pub fn invocation(&self, command: &str) -> String {
        let command = command.trim();
        if !cfg!(windows) {
            return command.to_string();
        }
        let (program, rest) = match command.split_once(char::is_whitespace) {
            Some((p, r)) => (p, r.trim_start()),
            None => (command, ""),
        };
        let resolved = util::which(program).filter(|p| {
            let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            matches!(ext.as_str(), "exe" | "cmd" | "bat" | "com")
        });
        let Some(path) = resolved else { return command.to_string() };
        let tail = if rest.is_empty() { String::new() } else { format!(" {rest}") };
        match self.kind() {
            ShellKind::PowerShell => format!("& {}{tail}", pwsh_quote(&path.display().to_string())),
            ShellKind::Cmd => format!("\"{}\"{tail}", path.display()),
            ShellKind::Bash | ShellKind::Zsh | ShellKind::Fish | ShellKind::Posix | ShellKind::Wsl => {
                command.to_string()
            }
        }
    }

    /// A command line that runs a program (given by full path) with its arguments
    /// (paths with spaces are quoted per the shell). `None` when cmd.exe cannot take the path
    /// safely (see `quote_arg`: a `%` or `!` in it would be expanded).
    pub fn invocation_of(&self, program: &Path, args: &str) -> Option<String> {
        let path = program.display().to_string();
        Some(match self.kind() {
            ShellKind::PowerShell => format!("& {} {args}", pwsh_quote(&path)),
            ShellKind::Cmd => format!("{} {args}", self.quote_arg(&path)?),
            ShellKind::Bash | ShellKind::Zsh | ShellKind::Fish | ShellKind::Posix => {
                format!("{} {args}", self.quote(&path))
            }
            // A Windows program from inside WSL: through its `/mnt/c/...` path (WSL interop runs it).
            ShellKind::Wsl => format!("\"$(wslpath {})\" {args}", self.quote(&path)),
        })
    }

    /// Shell-specific environment variables: for cmd a directory-reporting PROMPT
    /// and the command to run (`NOBLE_LAUNCH`, so the quotes stay untouched); for
    /// zsh the integration's `ZDOTDIR` and the user's own one.
    pub fn extra_env(&self, command: Option<&str>) -> Vec<(String, String)> {
        let mut env = Vec::new();
        match self.kind() {
            ShellKind::Cmd => {
                // cmd.exe's PROMPT cannot show `%ERRORLEVEL%` (it is not expanded there), so cmd
                // reports only the directory: its panes show how long a command took, without an
                // exit code. PowerShell and the Unix shells also send OSC 133;D;<code>.
                if std::env::var("PROMPT").is_err() {
                    env.push(("PROMPT".into(), r"$E]9;9;$P$E\$P$G".into()));
                }
                if let Some(c) = command.filter(|c| !c.trim().is_empty()) {
                    env.push(("NOBLE_LAUNCH".into(), c.to_string()));
                }
            }
            ShellKind::Zsh => {
                if let Some(dir) = self.integration_dir() {
                    let ours = integration::zsh_dir(dir);
                    // Inside a NOBLE pane ZDOTDIR may already be ours; the user's is kept aside then.
                    let user = std::env::var_os("ZDOTDIR")
                        .filter(|d| Path::new(d) != ours)
                        .or_else(|| std::env::var_os("NOBLE_USER_ZDOTDIR"))
                        .filter(|d| !d.is_empty());
                    if let Some(user) = user {
                        env.push(("NOBLE_USER_ZDOTDIR".into(), user.to_string_lossy().into_owned()));
                    }
                    env.push(("ZDOTDIR".into(), ours.display().to_string()));
                }
            }
            _ => {}
        }
        env
    }
}

/// Reports the last command's exit code (OSC 133;D) and the working directory (OSC 9;9) on
/// every prompt, wrapping the current prompt (oh-my-posh included). `$?` is read first, before
/// anything resets it: success is 0, a failure is `$LASTEXITCODE` when a program set one, else 1
/// (a failed cmdlet). A failure is handed on to the wrapped prompt (`Write-Error … Ignore` sets `$?`
/// to false without printing or recording anything), so a prompt that reports its own status (the
/// Windows Terminal snippet, oh-my-posh) still sees it. Once PSReadLine is loaded, its
/// `PSConsoleHostReadLine` is wrapped too: a line that is not blank or only a comment marks the
/// command's start (OSC 133;C) before it runs. `Get-Variable … -ErrorAction Ignore` and the
/// `$global:__nobleR` set up front keep a profile's `Set-StrictMode` from breaking the prompt.
/// It contains no double quotes so command line quoting never breaks.
pub const PWSH_CWD_HOOK: &str = r"$global:__nobleR=$null; $global:__nobleP=$function:prompt; function global:prompt { $s=$?; if (-not $global:__nobleR -and (Test-Path Function:\PSConsoleHostReadLine)) { $global:__nobleR=$function:PSConsoleHostReadLine; function global:PSConsoleHostReadLine { $l=& $global:__nobleR; if ($l -notmatch '^\s*(#.*)?$') { [Console]::Write([char]27+']133;C'+[char]7) }; $l } }; $c=Get-Variable LASTEXITCODE -Scope Global -ValueOnly -ErrorAction Ignore; $e=1; if ($s) { $e=0 } elseif ($c) { $e=$c }; [Console]::Write([char]27+']133;D;'+$e+[char]7+[char]27+']9;9;'+$executionContext.SessionState.Path.CurrentLocation.ProviderPath+[char]27+'\'); if (-not $s) { Write-Error '' -ErrorAction Ignore }; & $global:__nobleP }";

/// A PowerShell single-quoted string: nothing inside is expanded. PowerShell also takes the
/// typographic quotes `‘ ’ ‚ ‛` as single quotes, so each of them is doubled too (a file
/// name may well contain `’`).
fn pwsh_quote(word: &str) -> String {
    let mut out = String::with_capacity(word.len() + 2);
    out.push('\'');
    for c in word.chars() {
        if matches!(c, '\'' | '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}') {
            out.push(c);
        }
        out.push(c);
    }
    out.push('\'');
    out
}

/// A bash argument without its login option: `-l` and `--login` disappear, a short option
/// cluster such as `-il` becomes `-i`; anything else is returned as it is.
fn without_bash_login(arg: &str) -> Option<String> {
    if arg == "--login" {
        return None;
    }
    let short = arg.strip_prefix('-').filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphabetic()));
    match short {
        Some(flags) if flags.contains('l') => {
            let rest = flags.replace('l', "");
            (!rest.is_empty()).then(|| format!("-{rest}"))
        }
        _ => Some(arg.to_string()),
    }
}

enum ShellKind {
    PowerShell,
    Cmd,
    Bash,
    Zsh,
    Fish,
    /// Another Unix shell (sh, dash, nu …): started as configured, without integration.
    Posix,
    /// Windows: `wsl.exe` or WSL's `System32\bash.exe`. A Linux shell behind a Windows launcher: no
    /// integration (its scripts would be Windows paths), and launcher commands go through `-c` / `-e`.
    Wsl,
}

/// Windows: is `program` (a name looked up on PATH, or a path) in the Windows system folder? That is
/// where WSL's `bash.exe` lives; Git Bash, MSYS2 and Cygwin install elsewhere.
fn is_windows_system_program(program: &str) -> bool {
    let path = if Path::new(program).components().count() > 1 {
        PathBuf::from(program)
    } else {
        match util::which(program) {
            Some(p) => p,
            None => return false,
        }
    };
    let Some(root) = std::env::var_os("SystemRoot").or_else(|| std::env::var_os("windir")) else { return false };
    let lower = |p: &Path| p.to_string_lossy().to_lowercase().replace('/', "\\");
    let root = lower(Path::new(&root));
    let path = lower(&path);
    ["system32", "sysnative"].iter().any(|d| path.starts_with(&format!("{root}\\{d}\\")))
}

/// Decides which shell to use; bash/zsh/fish get the integration scripts from `<data>/shell`.
pub fn resolve_shell(cfg: &TerminalCfg, data: &Path) -> ShellSpec {
    let program = if !cfg.shell.trim().is_empty() {
        cfg.shell.trim().to_string()
    } else if cfg!(windows) {
        util::which("pwsh")
            .or_else(|| util::which("powershell"))
            .map(|p| p.display().to_string())
            .or_else(|| std::env::var("COMSPEC").ok())
            .unwrap_or_else(|| "cmd.exe".into())
    } else {
        std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/sh".into())
    };
    let mut spec = ShellSpec::new(program, cfg.shell_args.clone());
    spec.integration = Some(data.join("shell"));
    if spec.args.is_empty() && matches!(spec.kind(), ShellKind::PowerShell) {
        // macOS: a login PowerShell, like the other shells below (`-Login` must come first).
        // Windows and Linux start it as it is.
        if cfg!(target_os = "macos") {
            spec.args.push("-Login".into());
        }
        spec.args.push("-NoLogo".into());
    }
    // macOS terminals start login shells: `/etc/zprofile` (path_helper), `~/.zprofile`
    // (Homebrew's `brew shellenv`) and `~/.bash_profile` hold the PATH and prompt there.
    // Linux terminals start interactive non-login shells, so there the shell runs as it is.
    if cfg!(target_os = "macos")
        && cfg.shell_args.is_empty()
        && matches!(spec.kind(), ShellKind::Bash | ShellKind::Zsh | ShellKind::Fish)
    {
        spec.args.push("-l".into());
    }
    spec
}

/// Mouse selection; (line, col) of its two ends. Lines have their stable numbers (`screen_base`), so it stays on its
/// text while output arrives and the view scrolls. On the alternate screen, which has no history, a line number is the
/// row itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Selection {
    pub anchor: (usize, u16),
    pub head: (usize, u16),
    /// The screen it was made on and that screen's line numbering (`holds`).
    pub alternate: bool,
    pub epoch: u64,
}

impl Selection {
    pub fn ordered(&self) -> ((usize, u16), (usize, u16)) {
        if self.anchor <= self.head { (self.anchor, self.head) } else { (self.head, self.anchor) }
    }

    pub fn contains(&self, line: usize, col: u16) -> bool {
        let (s, e) = self.ordered();
        (line, col) >= s && (line, col) <= e
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    /// Whether its lines still are the ones it was made on: the same screen, no reflow or reset since, and none of
    /// them dropped from the history.
    pub fn holds(&self, screen: &crate::vt100::Screen) -> bool {
        self.alternate == screen.alternate_screen()
            && self.epoch == screen.reflow_epoch()
            && self.ordered().0.0 >= screen.history_dropped()
    }
}

/// The stable number (`screen_base`) of the line on row `row` of the view.
pub fn view_line(screen: &crate::vt100::Screen, row: u16) -> usize {
    screen_base(screen) - screen.scrollback() + usize::from(row)
}

/// The text of the selected cells, lines out of the view included. The view stays where it is.
fn selection_contents(screen: &mut crate::vt100::Screen, sel: Selection) -> String {
    let ((first, from), (last, to)) = sel.ordered();
    let (rows, cols) = crate::term::screen_size(screen);
    let (shown, history, dropped) = (screen.scrollback(), screen.scrollback_len(), screen.history_dropped());
    // The pane can be drawn larger than its screen for a moment (the PTY is resized only when a divider drag ends), so
    // the selection is kept inside the screen.
    let bottom = (dropped + history + usize::from(rows)).saturating_sub(1);
    let (first, last) = (first.min(bottom), last.min(bottom));
    let mut text = String::new();
    let mut line = first;
    while line <= last {
        // A view that starts at this line, or the live screen when the line is on it.
        let index = line.saturating_sub(dropped);
        let top = index.min(history);
        screen.set_scrollback(history - top);
        for row in (index - top) as u16..rows {
            if line > last {
                break;
            }
            let start = if line == first { from.min(cols) } else { 0 };
            let end = if line == last { to.saturating_add(1).min(cols) } else { cols };
            if end > start {
                text.push_str(&screen.rows(start, end - start).nth(usize::from(row)).unwrap_or_default());
            }
            if line != last && !screen.row_wrapped(row) {
                text.push('\n');
            }
            line += 1;
        }
    }
    screen.set_scrollback(shown);
    text
}

/// The word around `col` in a row of characters (blank = ' ', the second half of a wide character =
/// '\0'): the inclusive column range, or `None` on a blank. Quotes and brackets end a word; path and
/// URL characters (`/ . : - _ ~ \\ ...`) stay in it so a double click picks a whole path or address.
pub fn word_range(row: &[char], col: usize) -> Option<(usize, usize)> {
    let word = |c: char| c == '\0' || !(c.is_whitespace() || "\"'`()[]{}<>|;,".contains(c));
    if !row.get(col).copied().is_some_and(word) {
        return None;
    }
    let mut start = col;
    while start > 0 && word(row[start - 1]) {
        start -= 1;
    }
    let mut end = col;
    while end + 1 < row.len() && word(row[end + 1]) {
        end += 1;
    }
    Some((start, end))
}

/// Most input that may wait for a PTY whose program does not read it. Past this, input is refused (see
/// `PtyInput::send`), so a program that never reads cannot make the queue grow without limit.
const MAX_QUEUED_INPUT: usize = 8 * 1024 * 1024;
/// The largest piece a write is handed to the writer thread in. The waiting count falls as each piece is
/// written, so a big paste does not wait for one long write.
const WRITE_CHUNK: usize = 64 * 1024;

/// The bytes waiting for a pane's PTY writer thread, the only thread that writes to the PTY. Sending never
/// blocks: the main thread (keys, paste) and the reader thread (DSR/DA answers) only enqueue, and the writer
/// writes in the order they were queued, so a program that does not read its input cannot stall the UI or
/// the output.
#[derive(Clone)]
struct PtyInput {
    tx: Sender<Vec<u8>>,
    /// Bytes queued and not yet written (added by `send`, taken off by the writer thread).
    queued: Arc<AtomicUsize>,
}

impl PtyInput {
    /// The queue and the receiver the writer thread takes its bytes from.
    fn channel() -> (PtyInput, Receiver<Vec<u8>>) {
        let (tx, rx) = std::sync::mpsc::channel();
        (PtyInput { tx, queued: Arc::new(AtomicUsize::new(0)) }, rx)
    }

    /// Adds up to `want` bytes to the waiting count and returns how many were added (`0` when none fit). With
    /// `partial` false it adds all of them or none. A compare-and-swap keeps the cap exact when the reader thread
    /// queues its answers at the same time.
    fn reserve(&self, want: usize, partial: bool) -> usize {
        let mut cur = self.queued.load(Ordering::Acquire);
        loop {
            let room = MAX_QUEUED_INPUT.saturating_sub(cur);
            let take = if partial {
                want.min(room)
            } else if want <= room {
                want
            } else {
                0
            };
            if take == 0 {
                return 0;
            }
            match self.queued.compare_exchange_weak(cur, cur + take, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => return take,
                Err(now) => cur = now,
            }
        }
    }

    /// Gives back `n` reserved bytes that will not be written.
    fn release(&self, n: usize) {
        if n > 0 {
            self.queued.fetch_sub(n, Ordering::AcqRel);
        }
    }

    /// Hands reserved `bytes` to the writer thread, `WRITE_CHUNK` at a time. `false` when the writer has ended:
    /// the bytes not handed over are given back.
    fn hand_over(&self, bytes: &[u8]) -> bool {
        let mut left = bytes.len();
        for piece in bytes.chunks(WRITE_CHUNK) {
            if self.tx.send(piece.to_vec()).is_err() {
                self.release(left);
                return false;
            }
            left -= piece.len();
        }
        true
    }

    /// Queues `bytes` whole or not at all: keys and the DSR/DA answers, which must not be cut. `false` when they
    /// were refused: more than `MAX_QUEUED_INPUT` is still waiting, or the writer thread has ended (the child
    /// exited or the PTY closed).
    fn send(&self, bytes: &[u8]) -> bool {
        if bytes.is_empty() {
            return true;
        }
        self.reserve(bytes.len(), false) == bytes.len() && self.hand_over(bytes)
    }

    /// Queues a paste: `head`, then as much of `body` as fits (cut on a character boundary), then `tail`. The tail
    /// is queued even when the body was cut, so a bracketed paste always ends. `true` only when all of the body
    /// was queued; `false` when part of it was refused (too much is waiting, or the writer has ended), and then
    /// nothing of the body is written past the cut.
    fn send_paste(&self, head: &str, body: &str, tail: &str) -> bool {
        let want = head.len() + body.len() + tail.len();
        let got = self.reserve(want, true);
        if got == want {
            return self.hand_over(&[head, body, tail].concat().into_bytes());
        }
        let overhead = head.len() + tail.len();
        if got < overhead {
            self.release(got);
            return false;
        }
        let mut cut = (got - overhead).min(body.len());
        while !body.is_char_boundary(cut) {
            cut -= 1;
        }
        if cut == 0 && !body.is_empty() {
            self.release(got);
            return false;
        }
        self.release(got - overhead - cut);
        self.hand_over(&[head, &body[..cut], tail].concat().into_bytes());
        false
    }
}

/// What the pane knows about the folder the shell reported (`Pane::cwd`): the reported text the answer is for,
/// and whether that folder answered the probe (`None` while it is pending).
#[derive(Default)]
struct CwdCheck {
    raw: Option<String>,
    usable: Option<bool>,
}

/// A copy of drawn pane content, the cursor cell it had, and whether it showed the main screen (`Pane::remember_view`).
type HeldView = (Buffer, Option<(u16, u16)>, bool);

/// Draws a copy kept by `Pane::remember_view` into `inner` of `buf`. A copy of another size (the pane was resized
/// since) is cut from its top left corner or padded: the cells it does not cover keep what `buf` has, the pane's
/// background. The cursor keeps its place in the pane; a cursor the new size cuts off is not drawn. The emulator may
/// scroll a shrinking screen up instead when its cursor is low, so the copy and the screen can differ for a frame.
fn draw_copy(buf: &mut Buffer, inner: Rect, copy: &Buffer, cursor: Option<(u16, u16)>) -> Option<(u16, u16)> {
    for y in 0..inner.height {
        for x in 0..inner.width {
            let from = copy.cell((copy.area.x + x, copy.area.y + y));
            if let (Some(from), Some(to)) = (from, buf.cell_mut((inner.x + x, inner.y + y))) {
                *to = from.clone();
            }
        }
    }
    cursor.and_then(|(x, y)| {
        let (rx, ry) = (x.checked_sub(copy.area.x)?, y.checked_sub(copy.area.y)?);
        (rx < inner.width && ry < inner.height).then_some((inner.x + rx, inner.y + ry))
    })
}

pub struct Pane {
    pub id: PaneId,
    pub parser: Arc<Mutex<crate::vt100::Parser<Callbacks>>>,
    /// Input and DSR/DA answers on their way to the PTY (`PtyInput`).
    input: PtyInput,
    master: Box<dyn MasterPty + Send>,
    child: PaneChild,
    /// Set by the wait thread once the child is reaped (see `kill_child`).
    exited: Arc<AtomicBool>,
    /// Sends the folder-check answers (`AppEvent::PaneCwd`) to the main loop.
    events: Sender<AppEvent>,
    pub dirty: Arc<AtomicBool>,
    /// Output arrived inside a synchronized-output block and its `PtyOutput` event is held back
    /// (`process_output`, `release_sync`).
    held: Arc<AtomicBool>,
    /// The pane's content as it was last drawn outside a synchronized block, its cursor cell and whether it is the main
    /// screen: drawn instead of the half-written frame while a block is open (`remember_view`, `held_view`).
    view: Mutex<Option<HeldView>>,
    /// Counts the output chunks the reader thread has fed the parser (`scroll_text` keys its copy on it).
    output_gen: Arc<AtomicU64>,
    /// (row, col)
    pub size: (u16, u16),
    pty_size: (u16, u16),
    pub start_cwd: PathBuf,
    /// The last directory the shell reported and whether it is usable (`cwd`).
    cwd_check: Mutex<CwdCheck>,
    /// The shell's own process directory follows its `cd` (every shell but PowerShell, whose `Set-Location` leaves
    /// the process directory alone, and WSL, whose Linux directory is not the launcher's): `spawn_cwd` may read it.
    process_cwd_follows: bool,
    /// PowerShell: its `Set-Location` moves no process folder, but a program it starts runs in its location, and it
    /// keeps such a program in its own process group (no job control): `spawn_cwd` reads the newest child's folder.
    child_cwd_when_running: bool,
    pub shell_label: String,
    pub command: Option<String>,
    /// The quick-launch command (as configured, e.g. `claude`) this pane was opened with;
    /// saved in the session and run again on restore.
    pub launcher: Option<String>,
    /// This pane was started with NOBLE's session-only Claude hooks (`claude --settings <file>`), so hook records
    /// must be polled for it even while global hooks are off. Cleared when the shell prompt returns.
    pub session_hooks: bool,
    pub selection: Option<Selection>,
    pub pid: Option<u32>,
    /// When the command at the prompt started: the shell's `OSC 133;C` mark, or, for a shell that
    /// sends none (cmd.exe, bash 3.2, PowerShell without PSReadLine), the last Enter pressed.
    /// Reset when the prompt comes back.
    pub command_started: Option<std::time::Instant>,
    /// Key lock: NOBLE's direct shortcuts go to the app in this pane instead (prefix still works).
    pub passthrough: bool,
    /// A prompt signal arrived at least once: the shell integration works, so `command_started` is reliable.
    pub prompted: bool,
    /// Keys other than Enter (or a paste) reached the shell since its last prompt: the next Enter runs
    /// a command. An Enter on an empty line brings the prompt back too, but records no result.
    /// Only a guess, used by shells that do not mark command starts (`start_marks`).
    pub edited: bool,
    /// The shell marks when a command starts (`OSC 133;C` seen at least once). Then only that mark
    /// starts the clock and counts a command as run; Enter keys are not looked at.
    pub start_marks: bool,
    /// An Enter reached the pane since the shell's last prompt, however it was sent (a key, a paste without bracketed
    /// paste): for a shell without start marks a command may run now (`at_prompt`).
    pub entered: std::cell::Cell<bool>,
    /// A command start mark arrived since the last prompt: the shell ran what was typed.
    pub ran: bool,
    /// The pane has typed or pasted input since its last Enter (or Ctrl+C / shell prompt):
    /// agent messages wait until the user finishes or cancels the draft (`app/mail.rs`).
    pub draft: bool,
    /// When the pane's shell was started (used to keep a shell that exits right away with its output).
    pub started: std::time::Instant,
    /// Whether any user input reached this pane (a shell the user ends with `exit` or Ctrl+D closes normally).
    pub used: std::cell::Cell<bool>,
    /// Set when the shell exited right after starting (or failed before its first prompt) without being used:
    /// the pane stays open with its output and keys to restart or close.
    pub exited_early: Option<EarlyExit>,
    /// When output last arrived (set on the main thread): a working agent's spinner only turns
    /// while its pane shows it is busy.
    pub last_output: Option<std::time::Instant>,
    /// How the last command at the prompt ended; shown in the pane title until the next one starts.
    pub last_result: Option<CommandResult>,
    /// While scrolled back: the offset last chosen here and the lines that arrived before that
    /// choice. vt100 raises the offset by one for every line that arrives meanwhile (the view stays
    /// put), so the growth past the chosen offset is the new output below (`new_lines`).
    /// Only the main thread scrolls, so a `Cell` is enough.
    scroll_mark: std::cell::Cell<(usize, usize)>,
}

/// A shell that ended right after starting (or with an error before its first prompt) without having been used:
/// the pane stays on screen with its output and offers restart/close actions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EarlyExit {
    pub code: Option<u32>,
    pub signal: Option<String>,
}

/// A shell that exits within this time of starting without having been used is kept with its output.
pub const EARLY_EXIT_WINDOW: std::time::Duration = std::time::Duration::from_secs(2);

impl EarlyExit {
    pub fn from_status(status: Option<&crate::pty::ExitStatus>) -> Self {
        match status {
            Some(s) => Self { code: Some(s.exit_code()), signal: s.signal().map(str::to_string) },
            None => Self { code: None, signal: None },
        }
    }

    pub fn failed(&self) -> bool {
        self.signal.is_some() || self.code.is_some_and(|c| c != 0)
    }

    pub fn summary(&self, shell: &str) -> String {
        if let Some(sig) = &self.signal {
            format!("{shell} killed by {sig}")
        } else if let Some(code) = self.code {
            format!("{shell} exited with code {code}")
        } else {
            format!("{shell} exited")
        }
    }
}

/// A finished command: exit code (`None` when the shell does not report one, cmd.exe) and run time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandResult {
    pub code: Option<i32>,
    pub took: std::time::Duration,
    /// When it finished.
    pub at: std::time::Instant,
}

/// A running command shows its live timer in the pane title only after this long.
pub const TIMER_AFTER: std::time::Duration = std::time::Duration::from_secs(2);

/// Live timer text for a command running for `elapsed`: none before `TIMER_AFTER`, then `0:07` with
/// seconds for the first minute and `3m` / `1h02m` after it (it is redrawn once a minute then). On
/// battery it is redrawn once a minute from the start, so the first minute shows the glyph alone.
pub fn live_timer(elapsed: std::time::Duration, on_battery: bool) -> Option<String> {
    let s = elapsed.as_secs();
    Some(match s {
        _ if elapsed < TIMER_AFTER => return None,
        0..60 if on_battery => "◷".to_string(),
        0..60 => format!("◷ 0:{s:02}"),
        60..3600 => format!("◷ {}m", s / 60),
        _ => format!("◷ {}h{:02}m", s / 3600, s % 3600 / 60),
    })
}

/// When the text of `live_timer` changes next: at `TIMER_AFTER`, then every second of the first
/// minute (every minute on battery), then at each full minute.
pub fn live_timer_next(elapsed: std::time::Duration, on_battery: bool) -> std::time::Duration {
    use std::time::Duration;
    if elapsed < TIMER_AFTER {
        return TIMER_AFTER - elapsed;
    }
    let step = if elapsed.as_secs() < 60 && !on_battery { 1 } else { 60 };
    let into = Duration::new(elapsed.as_secs() % step, elapsed.subsec_nanos());
    // A little past the change, so the redraw never lands just before it.
    Duration::from_secs(step) - into + Duration::from_millis(5)
}

pub struct SpawnSpec<'a> {
    pub cwd: &'a Path,
    pub command: Option<&'a str>,
    pub shell: &'a ShellSpec,
    pub rows: u16,
    pub cols: u16,
    pub scrollback: usize,
    /// The colors the pane answers color queries with and `COLORFGBG` is taken from (`App::colors`).
    pub colors: &'a SharedColors,
}

/// The current folder of process `pid` (sysinfo: `/proc` on Linux, `proc_pidinfo` on macOS, the process block on
/// Windows), when it is a local folder that answers within `SPAWN_PROBE_TIMEOUT`. A network path is never checked.
fn usable_process_cwd(pid: u32) -> Option<PathBuf> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let pid = Pid::from_u32(pid);
    let mut sys = System::new().ok()?;
    let refresh = ProcessRefreshKind::nothing().with_cwd(UpdateKind::Always);
    sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, refresh);
    let dir = sys.process(pid)?.cwd()?.to_path_buf();
    if dir.as_os_str().is_empty() || is_network_path(&dir.to_string_lossy()) {
        return None;
    }
    util::usable_dirs(std::slice::from_ref(&dir), SPAWN_PROBE_TIMEOUT, |p| p.is_dir()).contains(&dir).then_some(dir)
}

/// The folder of the program a PowerShell (`pid`) runs: one of its child processes (`usable_process_cwd`). PowerShell
/// starts a program in its location, while its own process folder stays where it started, and so do the helpers it
/// starts for itself (short-lived, at any moment). So a child whose folder differs from PowerShell's own is preferred,
/// the newest of them; without one, the newest child.
fn newest_child_cwd(pid: u32) -> Option<PathBuf> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut sys = System::new().ok()?;
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let parent = Pid::from_u32(pid);
    let mut children: Vec<(u64, Pid)> =
        sys.processes().values().filter(|p| p.parent() == Some(parent)).map(|p| (p.start_time(), p.pid())).collect();
    if children.is_empty() {
        return None;
    }
    // Newest first; the folders are read for the shell and its children only.
    children.sort_by(|a, b| b.cmp(a));
    let mut wanted: Vec<Pid> = children.iter().map(|(_, p)| *p).collect();
    wanted.push(parent);
    let refresh = ProcessRefreshKind::nothing().with_cwd(UpdateKind::Always);
    sys.refresh_processes_specifics(ProcessesToUpdate::Some(&wanted), true, refresh);
    let own = sys.process(parent).and_then(|p| p.cwd()).map(Path::to_path_buf);
    let cwd_of = |p: &Pid| sys.process(*p).and_then(|p| p.cwd()).map(Path::to_path_buf);
    let pick = children
        .iter()
        .find(|(_, p)| cwd_of(p).is_some_and(|c| Some(&c) != own.as_ref()))
        .or_else(|| children.first())
        .map(|(_, p)| p.as_u32())?;
    usable_process_cwd(pick)
}

/// How long a newly reported working directory may take to answer before it counts as unusable.
const CWD_PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(500);

/// How long `Pane::spawn_cwd` waits for a folder to answer. It runs once for a user action (a split, a new tab), so it
/// waits longer than the background check: a busy machine (many shells starting at once) can take more than
/// `CWD_PROBE_TIMEOUT` to start the probe thread, and the split would then open in the wrong folder. A share that
/// stopped answering costs this once per split.
const SPAWN_PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the reader thread does with one chunk of a program's output: the emulator reads it, the output counter
/// moves, and the answers the chunk asks for (DSR/DA) are queued to the writer like keys, so they keep their place
/// among the input. Never blocks on the program.
///
/// Returns whether the redraw is to be held back after the chunk (`Callbacks::hold_frame`: a synchronized-output block
/// is open and its time is not up): `held` says so to the main thread (set under the parser lock, which
/// `Pane::release_sync` takes).
fn process_output(
    parser: &Mutex<crate::vt100::Parser<Callbacks>>,
    output_gen: &AtomicU64,
    held: &AtomicBool,
    input: &PtyInput,
    chunk: &[u8],
) -> bool {
    let (responses, hold) = {
        let mut p = lock(parser);
        // An emulator error must not kill the whole pane: skip this chunk.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| feed(&mut p, chunk)));
        // Bumped under the same lock `scroll_text` reads it with: a new value means new output.
        output_gen.fetch_add(1, Ordering::Release);
        let hold = p.callbacks_mut().hold_frame();
        held.store(hold, Ordering::Release);
        (std::mem::take(&mut p.callbacks_mut().responses), hold)
    };
    input.send(&responses);
    hold
}

/// Feeds a chunk to the emulator. A full reset (`ESC c`, RIS) is not reported by vt100, so the chunk is cut after it
/// and the modes NOBLE tracks itself are cleared there (an open synchronized block ends); a reset split between two
/// reads is found through `Callbacks::ended_in_esc`.
pub fn feed(p: &mut crate::vt100::Parser<Callbacks>, chunk: &[u8]) {
    let mut start = 0;
    let mut esc = p.callbacks().ended_in_esc;
    for (i, &b) in chunk.iter().enumerate() {
        if esc && b == b'c' {
            p.process(&chunk[start..=i]);
            p.callbacks_mut().reset_modes();
            start = i + 1;
        }
        esc = b == 0x1b;
        // A color query is cut off after its terminator, so its answer ends the same way (BEL or ST).
        if let Some(end) = p.callbacks_mut().osc_scan.push(b) {
            p.process(&chunk[start..=i]);
            p.callbacks_mut().seal_color_replies(end);
            start = i + 1;
        }
    }
    p.process(&chunk[start..]);
    // Answers whose terminator the scan did not see (a C1 terminator) end with BEL; one whose string the emulator
    // ended at an ESC waits for the `\` in the next chunk.
    if !p.callbacks().osc_scan.awaiting_st() {
        p.callbacks_mut().seal_color_replies(Terminator::Bel);
    }
    p.callbacks_mut().ended_in_esc = esc;
}

/// The key encoding a pane's program asked for, read from the emulator (see `KeyMode`): the cursor keys of the
/// screen that is shown, the kitty keyboard flags of that same screen and whether the program asked for the flags.
pub fn key_mode(parser: &crate::vt100::Parser<Callbacks>) -> KeyMode {
    let screen = parser.screen();
    KeyMode {
        app_cursor: screen.application_cursor(),
        kitty: parser.callbacks().kitty_flags(screen.alternate_screen()),
        kitty_asked: parser.callbacks().kitty_asked(),
        win32: parser.callbacks().win32_input(),
    }
}

/// Whether an environment variable describes the terminal around NOBLE (or its shell integration) rather than the
/// pane: a pane does not inherit it. Apps would look up the wrong terminfo, send that terminal's own sequences, or
/// pick a graphics or control protocol NOBLE does not speak (kitty, WezTerm, Ghostty, Konsole, Windows Terminal).
/// `TMUX` and `TMUX_PANE` are included: a tmux started in a pane would refuse to run as nested. VS Code's `VSCODE_*`
/// variables are not outer ones: `VSCODE_IPC_HOOK_CLI` lets `code file` reuse the window, and `VSCODE_GIT_ASKPASS_*`
/// is git's credential helper. Names compare ignoring ASCII case, as Windows environment names do. SSH and locale
/// variables are not outer ones either.
pub fn is_outer_terminal_var(name: &str) -> bool {
    const NAMES: [&str; 11] = [
        "TERMINFO",
        "TERM_PROGRAM_VERSION",
        "TERM_SESSION_ID", // Apple Terminal
        "LC_TERMINAL",     // iTerm2
        "LC_TERMINAL_VERSION",
        "WT_SESSION", // Windows Terminal
        "WT_PROFILE_ID",
        "VTE_VERSION",       // GNOME Terminal and the other VTE terminals
        "TERMINAL_EMULATOR", // JetBrains IDE terminals
        "TMUX",
        "TMUX_PANE",
    ];
    const PREFIXES: [&str; 6] = ["ITERM_", "KITTY_", "WEZTERM_", "GHOSTTY_", "ALACRITTY_", "KONSOLE_"];
    let name = name.to_ascii_uppercase();
    NAMES.contains(&name.as_str()) || PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

/// Removes the outer terminal's variables (`is_outer_terminal_var`) from a pane's command. The names are read from the
/// command's own environment, which is the base one (the process's, and on Windows the registry's) plus the entries
/// set so far.
fn remove_outer_terminal_vars(cmd: &mut CommandBuilder) {
    let outer: Vec<String> = cmd
        .iter_full_env_as_str()
        .map(|(name, _)| name)
        .filter(|name| is_outer_terminal_var(name))
        .map(str::to_owned)
        .collect();
    for name in outer {
        cmd.env_remove(name);
    }
}

impl Pane {
    pub fn spawn(id: PaneId, spec: SpawnSpec<'_>, tx: Sender<AppEvent>) -> Result<Pane> {
        Self::spawn_with_cwd(id, spec, tx, false)
    }

    /// Saved panes require the original directory so the restore can choose an explicit fallback.
    pub(crate) fn spawn_with_cwd(
        id: PaneId,
        spec: SpawnSpec<'_>,
        tx: Sender<AppEvent>,
        exact_cwd: bool,
    ) -> Result<Pane> {
        let rows = spec.rows.max(2);
        let cols = spec.cols.max(4);
        let pty = native_pty_system();
        let pair = pty
            .openpty(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 })
            .context("could not open a pseudo terminal")?;
        let shell = spec.shell.prepared();
        let mut cwd = if spec.cwd.is_dir() {
            spec.cwd.to_path_buf()
        } else if exact_cwd {
            anyhow::bail!("the saved folder is unavailable: {}", spec.cwd.display());
        } else {
            dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))
        };
        // cmd.exe cannot start in a UNC directory (`\\server\share`, `\\wsl$\…`): it falls back to
        // C:\Windows. It starts in the home folder and `pushd` maps the share to a drive letter instead.
        // PowerShell and the Unix shells start there directly.
        let unc_launch;
        let mut command = spec.command;
        if shell.is_cmd() && cwd.to_string_lossy().starts_with(r"\\") {
            let pushd = format!("pushd \"{}\"", cwd.display());
            unc_launch = match command.filter(|c| !c.trim().is_empty()) {
                Some(c) => format!("{pushd} && {c}"),
                None => pushd,
            };
            command = Some(&unc_launch);
            cwd = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        }
        let mut cmd = CommandBuilder::new(&shell.program);
        cmd.args(shell.args_with_command(command));
        if exact_cwd {
            cmd.cwd_exact(&cwd);
        } else {
            cmd.cwd(&cwd);
        }
        // bash and zsh take `PWD` as the logical directory when it matches the real one, so a
        // folder reached through a symlink keeps its name (macOS `/var` is `/private/var`).
        // Windows shells report their directory with OSC 9;9 and ignore it.
        #[cfg(unix)]
        cmd.env("PWD", &cwd);
        cmd.env("TERM", "xterm-256color");
        cmd.env("COLORTERM", "truecolor");
        cmd.env("TERM_PROGRAM", "NOBLE");
        // rxvt's hint for programs that cannot ask (OSC 11): `15;0` on a dark background, `0;15` on a light one.
        cmd.env("COLORFGBG", spec.colors.read().unwrap_or_else(|e| e.into_inner()).colorfgbg());
        remove_outer_terminal_vars(&mut cmd);
        cmd.env("NOBLE_PANE", id.to_string());
        // So the Claude Code hooks write the state to the right NOBLE instance.
        cmd.env("NOBLE_INSTANCE", std::process::id().to_string());
        // The process id alone can name two windows (a reused id); `noble send` checks this token too (`crate::mail`).
        cmd.env("NOBLE_WINDOW", crate::mail::window_token());
        for (k, v) in shell.extra_env(command) {
            cmd.env(k, v);
        }
        let child = pair.slave.spawn_command(cmd).with_context(|| format!("could not start {}", spec.shell.program))?;
        drop(pair.slave);
        let pid = child.process_id();
        let exited = Arc::new(AtomicBool::new(false));
        let child = PaneChild::watch(child, format!("pty-wait-{id}"), {
            let tx = tx.clone();
            let exited = exited.clone();
            move |status| {
                exited.store(true, Ordering::Release);
                let _ = tx.send(AppEvent::PtyExit(id, status));
            }
        })
        .context("pty child waiter")?;
        let mut reader = pair.master.try_clone_reader().context("pty reader")?;
        let mut writer = pair.master.take_writer().context("pty writer")?;
        let (input, queue) = PtyInput::channel();
        let parser = Arc::new(Mutex::new(crate::vt100::Parser::new_with_callbacks(
            crate::term::vt_size(rows),
            crate::term::vt_size(cols),
            spec.scrollback,
            Callbacks::with_colors(spec.colors.clone()),
        )));
        // Every platform reflows the rows on a width change (measured with cmd, PowerShell and Git Bash: without it a
        // line that was wrapped at the old width stays cut when ConPTY does not repaint it). Windows: ConPTY answers
        // every resize with a repaint of its own viewport from the top row, which it does not join to the history
        // above it, so the history is not pulled down on a taller pane (the rows are added at the bottom) and a wider
        // screen keeps its first row apart from the scrollback (`Grid::reflow_rows`); `Pane::resize` also resizes the
        // emulator before the PTY. Measured with real ConPTY (`numbered_lines_survive_pane_resizes_exactly_once`):
        // without these, rows were lost and doubled. Linux and macOS: the kernel PTY repaints nothing and the screen
        // stays bottom-anchored, so history is pulled down and wrapped lines are joined across the screen's top.
        if let Ok(mut p) = parser.lock() {
            p.screen_mut().set_reflow(true);
            p.screen_mut().set_pull_history(!cfg!(windows));
        }
        let dirty = Arc::new(AtomicBool::new(false));
        let output_gen = Arc::new(AtomicU64::new(0));
        let held = Arc::new(AtomicBool::new(false));

        // The writer thread is the only one that writes to the PTY, so a child that does not read its input
        // blocks this thread alone. It ends when the queue closes (the pane and its reader are gone) or on the
        // first write error (the child exited or the PTY closed).
        {
            let queued = input.queued.clone();
            std::thread::Builder::new().name(format!("pty-write-{id}")).spawn(move || {
                for bytes in queue {
                    let ok = writer.write_all(&bytes).and_then(|()| writer.flush()).is_ok();
                    queued.fetch_sub(bytes.len(), Ordering::AcqRel);
                    if !ok {
                        break;
                    }
                }
            })?;
        }
        {
            let parser = parser.clone();
            let input = input.clone();
            let dirty = dirty.clone();
            let output_gen = output_gen.clone();
            let held = held.clone();
            let tx = tx.clone();
            std::thread::Builder::new().name(format!("pty-read-{id}")).spawn(move || {
                let mut buf = vec![0u8; 64 * 1024];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            // Inside a synchronized block the output is fed to the emulator but not announced: the
                            // main thread draws the frame when the block ends, or when `Pane::release_sync` finds its
                            // time is up (this thread may be blocked in `read` by then).
                            if process_output(&parser, &output_gen, &held, &input, &buf[..n]) {
                                continue;
                            }
                            if !dirty.swap(true, Ordering::AcqRel) && tx.send(AppEvent::PtyOutput).is_err() {
                                break;
                            }
                        }
                    }
                }
                // The program is gone: a block it left open is over, and the output held back is announced.
                lock(&parser).callbacks_mut().reset_modes();
                if held.swap(false, Ordering::AcqRel) && !dirty.swap(true, Ordering::AcqRel) {
                    let _ = tx.send(AppEvent::PtyOutput);
                }
            })?;
        }

        Ok(Pane {
            id,
            parser,
            input,
            master: pair.master,
            child,
            exited,
            events: tx,
            dirty,
            held,
            view: Mutex::new(None),
            output_gen,
            size: (rows, cols),
            pty_size: (rows, cols),
            start_cwd: cwd,
            cwd_check: Mutex::new(CwdCheck::default()),
            process_cwd_follows: !matches!(spec.shell.kind(), ShellKind::PowerShell | ShellKind::Wsl),
            child_cwd_when_running: matches!(spec.shell.kind(), ShellKind::PowerShell),
            shell_label: spec.shell.label(),
            command: spec.command.map(str::to_string),
            launcher: None,
            session_hooks: false,
            selection: None,
            pid,
            command_started: None,
            passthrough: false,
            prompted: false,
            edited: false,
            start_marks: false,
            entered: Default::default(),
            ran: false,
            draft: false,
            started: std::time::Instant::now(),
            used: std::cell::Cell::new(false),
            exited_early: None,
            last_output: None,
            last_result: None,
            scroll_mark: std::cell::Cell::new((0, 0)),
        })
    }

    /// Queues `bytes` for the program and returns at once (see `PtyInput`). `false` when they were refused:
    /// the program has not read more than `MAX_QUEUED_INPUT` already, or it has exited.
    pub fn write(&self, bytes: &[u8]) -> bool {
        self.used.set(true);
        if bytes.contains(&b'\r') {
            self.entered.set(true);
        }
        self.input.send(bytes)
    }

    /// Sends a terminal report (focus change, color scheme notice) without counting as user input.
    pub(crate) fn write_report(&self, bytes: &[u8]) -> bool {
        self.input.send(bytes)
    }

    /// Pastes text; wraps it in bracketed paste when the app wants that. `false` when part of the text was
    /// refused (too much is waiting for the program, or it has exited): see `PtyInput::send_paste`.
    pub fn paste(&mut self, text: &str) -> bool {
        self.used.set(true);
        self.edited = true;
        let bracketed = lock(&self.parser).screen().bracketed_paste();
        let (head, body, tail) = paste_parts(text, bracketed);
        if !bracketed && body.contains('\r') {
            self.entered.set(true);
        }
        self.input.send_paste(head, &body, tail)
    }

    /// Whether this pane is being kept open after an early exit (`exited_early`).
    pub fn is_exited(&self) -> bool {
        self.exited_early.is_some()
    }

    /// Whether a `PtyExit` for this pane should keep the pane open with its output instead of closing it:
    /// only when the user never interacted with it, and either it ended within `EARLY_EXIT_WINDOW` of starting
    /// or it exited with a non-zero status before its first prompt.
    pub fn should_keep_on_exit(&self, status: Option<&crate::pty::ExitStatus>) -> bool {
        if self.used.get() {
            return false;
        }
        let failed = status.is_some_and(|s| !s.success());
        self.started.elapsed() < EARLY_EXIT_WINDOW || (failed && !self.prompted)
    }

    /// The program in the pane asked for bracketed paste (`CSI ? 2004 h`): a paste reaches it as input, not as typed
    /// lines a shell would run one by one.
    pub fn bracketed_paste(&self) -> bool {
        lock(&self.parser).screen().bracketed_paste()
    }

    /// Resizes the PTY and the emulator. `true` when the emulator size changed.
    pub fn resize(&mut self, rows: u16, cols: u16) -> bool {
        let (rows, cols) = (rows.max(2), cols.max(4));
        if self.size == (rows, cols) {
            sync_pty_size(&mut self.pty_size, (rows, cols), |size| self.master.resize(size));
            return false;
        }
        self.size = (rows, cols);
        let epoch = lock(&self.parser).screen().reflow_epoch();
        // The emulator is resized before the PTY: ConPTY answers a resize with a repaint of its viewport that the
        // reader thread feeds to the emulator at once; at the old size it would write over rows that are reflowed a
        // moment later (lost and doubled lines). Unix kernels repaint nothing, so the order does not matter there.
        set_screen_size(&self.parser, &self.output_gen, rows, cols);
        sync_pty_size(&mut self.pty_size, (rows, cols), |size| self.master.resize(size));
        self.selection = None;
        if lock(&self.parser).screen().reflow_epoch() != epoch {
            // The lines were renumbered: the count of lines that arrived while scrolled back starts over.
            let offset = self.scroll_offset();
            self.scroll_mark.set(if offset == 0 { (0, 0) } else { (offset, 0) });
            // The width change rewrapped the main screen's lines. A copy of the main screen (`remember_view`) shows the
            // old wrap, so a synchronized block that is open now draws the live screen for one frame instead. The
            // alternate screen never reflows: its copy is kept and cut or padded to the new size when it is drawn.
            let mut view = lock(&self.view);
            if view.as_ref().is_some_and(|(_, _, main)| *main) {
                *view = None;
            }
        }
        // Otherwise the copy is cut or padded to the new size when it is drawn (`held_view`): a block still open then
        // keeps showing the last complete frame, not a half of the new one.
        true
    }

    /// Announces the output held back by a synchronized block whose time is up (`Callbacks::hold_left`). The
    /// reader thread does it itself when a byte ends the block; this covers the case where no byte comes. Called from
    /// `App::tick`; costs one atomic load when nothing is held.
    pub fn release_sync(&self) {
        if !self.held.load(Ordering::Acquire) {
            return;
        }
        let holds = lock(&self.parser).callbacks().hold_left().is_some();
        if !holds && self.held.swap(false, Ordering::AcqRel) && !self.dirty.swap(true, Ordering::AcqRel) {
            let _ = self.events.send(AppEvent::PtyOutput);
        }
    }

    /// How long until the held output must be released (`None`: nothing is held; zero: overdue).
    pub fn sync_wake(&self) -> Option<std::time::Duration> {
        if !self.held.load(Ordering::Acquire) {
            return None;
        }
        Some(lock(&self.parser).callbacks().hold_left().unwrap_or_default())
    }

    /// Keeps a copy of the content just drawn (`inner` of `buf`), its cursor cell, and whether it is the main screen
    /// (`main`), for `held_view`.
    pub fn remember_view(&self, buf: &Buffer, inner: Rect, cursor: Option<(u16, u16)>, main: bool) {
        let mut copy = Buffer::empty(inner);
        for y in inner.top()..inner.bottom() {
            for x in inner.left()..inner.right() {
                if let (Some(from), Some(to)) = (buf.cell((x, y)), copy.cell_mut((x, y))) {
                    *to = from.clone();
                }
            }
        }
        *lock(&self.view) = Some((copy, cursor, main));
        lock(&self.parser).callbacks_mut().frame_shown();
    }

    /// While a synchronized block is open: draws the last complete content into `buf` and returns its cursor cell
    /// (`Some(cursor)`). `None` when no block is open or its time is up (`Callbacks::hold_left`), or no copy exists
    /// (the first block of the pane). A copy of another size is cut or padded to `inner` (`draw_copy`).
    pub fn held_view(&self, buf: &mut Buffer, inner: Rect) -> Option<Option<(u16, u16)>> {
        lock(&self.parser).callbacks().hold_left()?;
        let view = lock(&self.view);
        let (copy, cursor, _) = view.as_ref()?;
        Some(draw_copy(buf, inner, copy, *cursor))
    }

    pub fn parser(&self) -> MutexGuard<'_, crate::vt100::Parser<Callbacks>> {
        lock(&self.parser)
    }

    /// Scrolls the scrollback; positive = up (older).
    pub fn scroll(&self, delta: i32) {
        let mut p = lock(&self.parser);
        let cur = p.screen().scrollback() as i64;
        self.set_offset(&mut p, (cur + delta as i64).max(0) as usize);
    }

    pub fn scroll_reset(&self) {
        let mut p = lock(&self.parser);
        if p.screen().scrollback() != 0 {
            self.set_offset(&mut p, 0);
        }
    }

    /// Sets the scroll offset and keeps `scroll_mark` (the count of new lines below) in step.
    fn set_offset(&self, p: &mut crate::vt100::Parser<Callbacks>, offset: usize) {
        let arrived = self.arrived(p.screen().scrollback());
        p.screen_mut().set_scrollback(offset);
        let now = p.screen().scrollback();
        self.scroll_mark.set(if now == 0 { (0, 0) } else { (now, arrived) });
    }

    /// Lines that arrived since scrolling back, at the current offset `cur`.
    fn arrived(&self, cur: usize) -> usize {
        if cur == 0 {
            return 0;
        }
        let (chosen, before) = self.scroll_mark.get();
        before + cur.saturating_sub(chosen)
    }

    /// New output lines that arrived below the view while it was scrolled back (0 when live).
    /// Once the scrollback is full the offset stops growing, so the count stops there too.
    pub fn new_lines(&self) -> usize {
        self.arrived(self.scroll_offset())
    }

    /// The scrollback length (lines above the screen), without moving the view.
    pub fn history_len(&self) -> usize {
        lock(&self.parser).screen().scrollback_len()
    }

    /// The launcher command the pane was opened with is still running: no prompt has come
    /// back since. Without shell integration (no prompt signal) this stays true.
    pub fn launch_running(&self) -> bool {
        self.command.is_some() && !self.prompted
    }

    pub fn scroll_offset(&self) -> usize {
        lock(&self.parser).screen().scrollback()
    }

    pub fn label(&self) -> String {
        let p = lock(&self.parser);
        process_label(&p.callbacks().title, &self.shell_label)
    }

    /// The label to guess the running program from (`App::agent_state`): empty when the title names a folder, since
    /// a folder named like a program (`~/claude-app`) is none.
    pub fn program_label(&self) -> String {
        let p = lock(&self.parser);
        let title = &p.callbacks().title;
        if names_a_folder(title) { String::new() } else { process_label(title, &self.shell_label) }
    }

    /// The typed command line of the command running now (from the open `OSC 133;C` command block, past its prompt).
    pub fn running_command(&self) -> Option<String> {
        let p = lock(&self.parser);
        let running = p.callbacks().blocks.back().filter(|b| b.end.is_none())?;
        typed_command(running.line.as_deref()?)
    }

    /// Whether a window title since the last prompt (or command start) named Claude Code (not a folder).
    pub fn saw_claude_title(&self) -> bool {
        lock(&self.parser).callbacks().saw_claude_title
    }

    /// Whether this pane is running Claude Code right now: never while the shell waits at its prompt; otherwise from
    /// its launcher command (while it still runs), the running command line's program word (`ai::program_word`), or a
    /// window title that named Claude since the last prompt (Claude later changes its title to the task's title).
    pub fn runs_claude(&self) -> bool {
        if self.at_prompt() {
            return false;
        }
        if self.launch_running() && self.command.as_deref().and_then(crate::ai::command_agent) == Some("claude") {
            return true;
        }
        if self.running_command().as_deref().and_then(crate::ai::command_agent) == Some("claude") {
            return true;
        }
        self.saw_claude_title()
    }

    /// The shell waits at its prompt, so no program runs: it has signalled a prompt and nothing was started since. A
    /// shell that marks command starts (`start_marks`) is believed; for one that does not (cmd.exe, bash 3.2) an Enter
    /// since the prompt may have started a command.
    pub fn at_prompt(&self) -> bool {
        self.prompted && self.command_started.is_none() && (self.start_marks || !self.entered.get())
    }

    /// The folder commands and the UI act on: the directory the shell reported when it is usable, otherwise the
    /// start directory. Drawing never touches the disk, and nothing here waits for it: a reported directory is
    /// checked once on a background thread (`util::usable_dirs`, time-limited, so a share that stopped answering
    /// counts as unusable). Until that answers, and whenever the answer is no, this returns the start directory.
    /// The answer comes back as `AppEvent::PaneCwd` and is stored with `set_cwd_usable`. A network path is never
    /// checked: it is not a folder this pane acts on (`shown_cwd` shows it). The start folder can be a network path
    /// (the pane was opened in a share): callers that touch the disk with it refuse that (`link::classify` resolves
    /// no relative name against it, `app::git` asks for no git status there).
    pub fn cwd(&self) -> PathBuf {
        let Some(reported) = lock(&self.parser).callbacks().cwd.clone() else { return self.start_cwd.clone() };
        if is_network_path(&reported) {
            return self.start_cwd.clone();
        }
        let mut check = lock(&self.cwd_check);
        if check.raw.as_deref() != Some(reported.as_str()) {
            let dir = PathBuf::from(&reported);
            let events = self.events.clone();
            let id = self.id;
            let probe_reported = reported.clone();
            let probe = std::thread::Builder::new().name("cwd-probe".into()).spawn(move || {
                let usable =
                    util::usable_dirs(std::slice::from_ref(&dir), CWD_PROBE_TIMEOUT, |p| p.is_dir()).contains(&dir);
                let _ = events.send(AppEvent::PaneCwd { pane: id, reported: probe_reported, usable });
            });
            check.raw = Some(reported);
            // No thread to spare: the folder counts as unusable rather than being checked on this thread.
            check.usable = if probe.is_ok() { None } else { Some(false) };
        }
        match (check.usable, check.raw.as_deref()) {
            (Some(true), Some(raw)) => PathBuf::from(raw),
            _ => self.start_cwd.clone(),
        }
    }

    /// The folder a new pane opened from this one starts in (a split, a new tab): the folder the user is in now.
    /// Unlike `cwd` it may wait, at most `SPAWN_PROBE_TIMEOUT` for each folder it checks, because a user action asks
    /// for it once. In order:
    /// - Unix, a program runs in the foreground (`cd app && claude`, a subshell): that program's folder. The shell
    ///   reports its folder only at a prompt, so the last report is the folder before the `cd`.
    /// - PowerShell running a program (`cd app; claude`): the folder of its newest child process, on every platform.
    /// - Windows, every shell but PowerShell and WSL, a command running: the shell process's own folder (there is no
    ///   foreground group to ask).
    /// - The folder the shell reported, checked now when its background check has not answered yet.
    /// - Every shell but PowerShell and WSL: the shell process's own folder (a shell without integration, cmd.exe
    ///   with its own `PROMPT`).
    /// - The start folder.
    ///
    /// A network path is never checked or used, as in `cwd`.
    pub fn spawn_cwd(&self) -> PathBuf {
        if let Some(dir) = self.foreground_cwd() {
            return dir;
        }
        let running = if self.prompted { self.command_started.is_some() } else { self.command.is_some() };
        if running
            && self.child_cwd_when_running
            && !self.has_exited()
            && let Some(dir) = self.pid.and_then(newest_child_cwd)
        {
            return dir;
        }
        // Windows has no foreground group: a command still running may have changed the shell's own folder
        // (`cd /d x && claude` in cmd.exe) after the last report.
        if cfg!(windows)
            && running
            && let Some(dir) = self.process_cwd()
        {
            return dir;
        }
        self.reported_cwd_now().or_else(|| self.process_cwd()).unwrap_or_else(|| self.start_cwd.clone())
    }

    /// The reported folder when it is usable, checked now (bounded) when its background check is still out.
    fn reported_cwd_now(&self) -> Option<PathBuf> {
        let reported = lock(&self.parser).callbacks().cwd.clone()?;
        if is_network_path(&reported) {
            return None;
        }
        // Starts the background check (and records the folder) when nothing asked for it yet.
        let current = self.cwd();
        let dir = PathBuf::from(&reported);
        if current == dir {
            return Some(dir);
        }
        let pending = {
            let check = lock(&self.cwd_check);
            check.raw.as_deref() == Some(reported.as_str()) && check.usable.is_none()
        };
        if !pending {
            return None;
        }
        // Only an answer is stored: a folder that did not answer in time is checked again by the next caller, instead
        // of counting as unusable for good.
        let answer = util::dir_answers(std::slice::from_ref(&dir), SPAWN_PROBE_TIMEOUT, |p| p.is_dir())
            .get(&dir)
            .copied()
            .flatten();
        if let Some(usable) = answer {
            self.set_cwd_usable(&reported, usable);
        }
        (answer == Some(true)).then_some(dir)
    }

    /// The folder of the shell process itself, when it follows the shell's `cd` (`process_cwd_follows`).
    fn process_cwd(&self) -> Option<PathBuf> {
        if !self.process_cwd_follows || self.has_exited() {
            return None;
        }
        usable_process_cwd(self.pid?)
    }

    /// Unix: the folder of the program in the pane's foreground (the terminal's foreground process group), when it is
    /// not the shell itself. Windows has no foreground group (ConPTY does not expose one): `None`.
    fn foreground_cwd(&self) -> Option<PathBuf> {
        #[cfg(unix)]
        {
            let leader = u32::try_from(self.master.process_group_leader()?).ok()?;
            if Some(leader) == self.pid || self.has_exited() {
                return None;
            }
            usable_process_cwd(leader)
        }
        #[cfg(not(unix))]
        {
            None
        }
    }

    /// The folder as the title shows it: the reported text itself for a network path (shown, never touched),
    /// otherwise `cwd`.
    pub fn shown_cwd(&self) -> PathBuf {
        let reported = lock(&self.parser).callbacks().cwd.clone();
        match reported {
            Some(reported) if is_network_path(&reported) => PathBuf::from(reported),
            _ => self.cwd(),
        }
    }

    /// Stores the answer of a folder check (`AppEvent::PaneCwd`). An answer for a folder the shell has since
    /// left is ignored. `true` when it was stored.
    pub fn set_cwd_usable(&self, reported: &str, usable: bool) -> bool {
        let mut check = lock(&self.cwd_check);
        if check.raw.as_deref() != Some(reported) || check.usable.is_some() {
            return false;
        }
        check.usable = Some(usable);
        true
    }

    /// Name of the folder the shell last reported (or started in). No file system access, so
    /// it is cheap enough for every frame (the tab strip); a root has no name and shows whole.
    pub fn dir_name(&self) -> String {
        let p = lock(&self.parser);
        let path = p.callbacks().cwd.as_ref().map(PathBuf::from).unwrap_or_else(|| self.start_cwd.clone());
        path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string())
    }

    /// Clipboard content the app requested via OSC 52 (once).
    pub fn take_clipboard(&self) -> Option<String> {
        lock(&self.parser).callbacks_mut().clipboard.take()
    }

    pub fn take_bell(&self) -> bool {
        std::mem::take(&mut lock(&self.parser).callbacks_mut().bell)
    }

    /// The prompt signal since the last call: `Some` with the exit code the shell reported with it
    /// (`Some(None)` when it reported none).
    pub fn take_prompt(&self) -> Option<Option<i32>> {
        let mut p = lock(&self.parser);
        let cb = p.callbacks_mut();
        let exit = cb.exit.take();
        std::mem::take(&mut cb.prompt).then_some(exit)
    }

    /// When the shell last marked a command start (`OSC 133;C`), once.
    pub fn take_started(&self) -> Option<std::time::Instant> {
        lock(&self.parser).callbacks_mut().started.take()
    }

    /// Whether the prompt that just came back ends a command that ran: one the shell marked as
    /// started (`ran`), or, without such marks, a line that was typed (`edited`). Never for the
    /// shell's first prompt (`prompted`), which also follows a launcher command.
    pub fn command_ran(&self) -> bool {
        self.prompted && if self.start_marks { self.ran } else { self.edited }
    }

    /// How long the command started at the prompt has been running. Only with a working shell
    /// integration (`prompted`): without prompt signals `command_started` would never reset.
    pub fn running_for(&self) -> Option<std::time::Duration> {
        self.command_started.filter(|_| self.prompted).map(|t| t.elapsed())
    }

    pub fn take_notice(&self) -> Option<String> {
        lock(&self.parser).callbacks_mut().notice.take()
    }

    /// The progress report the program set (OSC 9;4): `None` after state 0 or once the shell prompt came back.
    pub fn progress(&self) -> Option<Progress> {
        lock(&self.parser).callbacks().progress
    }

    /// Whether the progress report changed since the last call (a changed bar redraws the pane's title and tab).
    pub fn take_progress_changed(&self) -> bool {
        std::mem::take(&mut lock(&self.parser).callbacks_mut().progress_changed)
    }

    /// The state the agent in the pane reported itself (OSC 7501, `osc::AgentReport`): `None` after `state=clear`,
    /// a full reset (RIS) or once the shell prompt came back.
    pub fn agent_report(&self) -> Option<AgentReport> {
        lock(&self.parser).callbacks().agent_report.clone()
    }

    /// Whether the agent's state report changed since the last call (the pane's title and tab show it).
    pub fn take_agent_report_changed(&self) -> bool {
        std::mem::take(&mut lock(&self.parser).callbacks_mut().agent_report_changed)
    }

    /// Whether the program in the pane set focus reports (`CSI ? 1004 h`, not reset since).
    pub fn wants_focus_reports(&self) -> bool {
        lock(&self.parser).callbacks().mode_on(FOCUS_REPORTS)
    }

    /// Whether the program in the pane set color scheme notices (`CSI ? 2031 h`, not reset since).
    pub fn wants_scheme_notices(&self) -> bool {
        lock(&self.parser).callbacks().mode_on(SCHEME_NOTICES)
    }

    /// The visible characters of a row (blank = ' ', second half of a wide character = '\0').
    fn row_chars(&self, row: u16) -> Vec<char> {
        let p = lock(&self.parser);
        let screen = p.screen();
        let (_, cols) = crate::term::screen_size(screen);
        (0..cols)
            .map(|c| match screen.cell(row, c) {
                Some(cell) if cell.is_wide_continuation() => '\0',
                Some(cell) => cell.contents().chars().next().unwrap_or(' '),
                None => ' ',
            })
            .collect()
    }

    /// A selection of the columns `from` to `to` on row `row` of the view.
    fn select_on_row(&self, row: u16, from: u16, to: u16) -> Selection {
        let p = lock(&self.parser);
        let screen = p.screen();
        let line = view_line(screen, row);
        Selection {
            anchor: (line, from),
            head: (line, to),
            alternate: screen.alternate_screen(),
            epoch: screen.reflow_epoch(),
        }
    }

    /// An empty selection on the cell (row, col) of the view, where a drag starts.
    pub fn selection_at(&self, row: u16, col: u16) -> Selection {
        self.select_on_row(row, col, col)
    }

    /// Moves the selection's end to the cell (row, col) of the view.
    pub fn drag_selection(&mut self, row: u16, col: u16) {
        let line = view_line(lock(&self.parser).screen(), row);
        if let Some(sel) = &mut self.selection {
            sel.head = (line, col);
        }
    }

    /// Forgets a selection whose lines are gone (`Selection::holds`), so it cannot come back over other text.
    pub fn drop_stale_selection(&mut self) {
        if self.selection.is_some_and(|s| !s.holds(lock(&self.parser).screen())) {
            self.selection = None;
        }
    }

    /// Selection of the word under (row, col), for a double click.
    pub fn word_selection(&self, row: u16, col: u16) -> Option<Selection> {
        let (s, e) = word_range(&self.row_chars(row), col as usize)?;
        Some(self.select_on_row(row, s as u16, e as u16))
    }

    /// Selection of the whole row up to its last character, for a triple click.
    pub fn line_selection(&self, row: u16) -> Option<Selection> {
        let chars = self.row_chars(row);
        let end = chars.iter().rposition(|c| *c != ' ')?;
        Some(self.select_on_row(row, 0, end as u16))
    }

    pub fn selected_text(&self) -> Option<String> {
        let sel = self.selection?;
        if sel.is_empty() {
            return None;
        }
        let mut p = lock(&self.parser);
        if !sel.holds(p.screen()) {
            return None;
        }
        let text = selection_contents(p.screen_mut(), sel);
        let text: Vec<&str> = text.lines().map(|l| l.trim_end()).collect();
        let joined = text.join("\n");
        (!joined.trim().is_empty()).then_some(joined)
    }

    pub fn kill(&mut self) {
        self.kill_child();
    }

    fn kill_child(&mut self) {
        if !self.exited.load(Ordering::Acquire) {
            let _ = self.child.close();
        }
    }

    /// Whether the child has exited (its wait thread reaped it).
    pub fn has_exited(&self) -> bool {
        self.exited.load(Ordering::Acquire)
    }

    /// All lines including the scrollback (0 = oldest) and the scrollback length.
    /// The visible scroll position is preserved.
    pub fn all_lines(&self) -> (Vec<String>, usize) {
        scrollback_lines(&mut lock(&self.parser))
    }

    /// The text search works on: `have` (the copy the caller holds) is returned as it is while the pane has
    /// produced no output since it was read and kept its size, so a query typed without new output does not
    /// read the whole scrollback again. Output or a resize reads it anew.
    pub fn scroll_text(&self, have: Option<&ScrollText>) -> ScrollText {
        let mut p = lock(&self.parser);
        let generation = self.output_gen.load(Ordering::Acquire);
        read_scroll_text(&mut p, generation, have)
    }

    /// The command blocks still valid in the scrollback, oldest first (`retain_live` drops the rest).
    pub fn command_blocks(&self) -> Vec<CommandBlock> {
        let mut p = lock(&self.parser);
        let (dropped, epoch) = (p.screen().history_dropped(), p.screen().reflow_epoch());
        let cb = p.callbacks_mut();
        retain_live(&mut cb.blocks, dropped, epoch);
        cb.blocks.iter().cloned().collect()
    }

    /// The newest block whose command has finished: the one the copy and send actions take.
    pub fn last_output_block(&self) -> Option<CommandBlock> {
        self.command_blocks().into_iter().rev().find(|b| b.end.is_some())
    }

    /// The text of a block's output lines, trailing spaces trimmed; `None` when a line is no longer in the
    /// scrollback. The block must come from `command_blocks` (its numbers are valid now).
    pub fn block_lines(&self, block: &CommandBlock) -> Option<Vec<String>> {
        let end = block.end?;
        let mut p = lock(&self.parser);
        let screen = p.screen_mut();
        let cols = crate::term::screen_size(screen).1;
        (block.start..end).map(|line| span_text(screen, line, 0, cols).map(|t| t.trim_end().to_string())).collect()
    }

    /// Moves the view to the command before (`forward` false) or after the middle line of the view, the one a jump
    /// last centered on. Past the newest command the view returns to the live screen. `None` when the view does not
    /// move (no such command, and already at the edge or live).
    pub fn step_command(&self, forward: bool) -> Option<()> {
        let blocks = self.command_blocks();
        let mut p = lock(&self.parser);
        let (rows, dropped, history, current) = view_numbers(&p);
        let reference = dropped + history - current + rows / 2;
        let target = if forward {
            blocks.iter().map(|b| b.start).find(|&s| s > reference)
        } else {
            blocks.iter().rev().map(|b| b.start).find(|&s| s < reference)
        };
        let offset = match target {
            Some(line) => centered_offset(line, rows, dropped, history),
            None if forward => 0,
            None => return None,
        };
        if offset == current {
            return None;
        }
        self.set_offset(&mut p, offset);
        Some(())
    }

    /// Scrolls to the output of the newest finished command (the ✗ badge's click). `false` when there is none.
    pub fn show_last_output(&self) -> bool {
        let Some(start) = self.last_output_block().map(|b| b.start) else { return false };
        let mut p = lock(&self.parser);
        let (rows, dropped, history, _) = view_numbers(&p);
        self.set_offset(&mut p, centered_offset(start, rows, dropped, history));
        true
    }

    /// Scrolls so the absolute line (0 = oldest) lands in the middle of the screen.
    pub fn scroll_to_line(&self, line: usize, history: usize) {
        let rows = self.size.0 as usize;
        let top = line.saturating_sub(rows / 2);
        let offset = history.saturating_sub(top);
        self.set_offset(&mut lock(&self.parser), offset);
    }

    /// The OSC 8 link at on-screen (row, col): address and column span.
    pub fn hyperlink_at(&self, row: u16, col: u16) -> Option<(String, u16, u16)> {
        hyperlink_in(&mut lock(&self.parser), row, col)
    }

    /// What is still running in the pane (its name), if closing it would stop something:
    /// a full-screen app, a command started at the prompt, or a launcher command before its first prompt.
    /// The name is the command as typed (the running block's line, past its prompt), else the program's title,
    /// else the launcher command; "a command" when none of them names it (a shell rarely sets a title).
    pub fn busy(&self) -> Option<String> {
        if self.is_exited() {
            return None;
        }
        let alt = lock(&self.parser).screen().alternate_screen();
        let typed = self.running_command();
        let command = if self.prompted { self.command_started.is_some() } else { self.command.is_some() };
        if !(alt || command) {
            return None;
        }
        let label = self.label();
        // The shell's own name is no command: the launcher's command (only before the first prompt) is named then.
        let name = typed
            .or_else(|| (label != self.shell_label).then_some(label))
            .or_else(|| self.command.as_deref().filter(|_| !self.prompted).map(str::to_string));
        Some(name.map_or_else(|| "a command".into(), |n| util::truncate(&n, 60)))
    }

    /// The text of every row of the live screen (trailing blanks trimmed), whatever the scroll position: the Agent
    /// Inbox reads what a waiting agent shows now, also from a pane that is scrolled back. The view stays where it was.
    pub fn live_rows(&self) -> Vec<String> {
        let mut p = lock(&self.parser);
        let screen = p.screen_mut();
        let original = screen.scrollback();
        if original != 0 {
            screen.set_scrollback(0);
        }
        let cols = crate::term::screen_size(screen).1;
        let rows = screen.rows(0, cols).map(|r| r.trim_end().to_string()).collect();
        if original != 0 {
            screen.set_scrollback(original);
        }
        rows
    }

    /// Visible line text (for link detection).
    pub fn visible_row(&self, row: u16) -> Option<String> {
        let p = lock(&self.parser);
        let cols = crate::term::screen_size(p.screen()).1;
        p.screen().rows(0, cols).nth(row as usize)
    }
}

/// All lines including the scrollback (0 = oldest) and the scrollback length, read from `p`.
/// The visible scroll position is preserved.
fn scrollback_lines(p: &mut crate::vt100::Parser<Callbacks>) -> (Vec<String>, usize) {
    let screen = p.screen_mut();
    let original = screen.scrollback();
    screen.set_scrollback(usize::MAX);
    let history = screen.scrollback();
    let (rows, cols) = crate::term::screen_size(screen);
    let total = history + rows as usize;
    let mut lines: Vec<String> = Vec::with_capacity(total);
    let mut top = 0usize;
    while top < total {
        let offset = history.saturating_sub(top);
        screen.set_scrollback(offset);
        let start = history - offset;
        for (i, row) in screen.rows(0, cols).enumerate() {
            if start + i == lines.len() {
                lines.push(row);
            }
        }
        top = start + rows as usize;
        if offset == 0 {
            break;
        }
    }
    screen.set_scrollback(original);
    (lines, history)
}

/// The scrollback text search works on (`Pane::scroll_text`), with the output generation and screen size it
/// was read at.
#[derive(Clone, Debug)]
pub struct ScrollText {
    /// Every line, 0 = oldest. Shared, so a reused copy costs a pointer, not the lines.
    pub lines: Arc<Vec<String>>,
    /// Scrollback length (see `all_lines`).
    pub history: usize,
    /// Lines above the first one (`Screen::history_dropped`): `dropped + index` is a line's stable number.
    pub dropped: usize,
    /// The numbering this copy belongs to (`Screen::reflow_epoch`).
    pub epoch: u64,
    generation: u64,
    size: (u16, u16),
}

/// Keep native resize success separate so failure can retry without reflowing the emulator again.
fn sync_pty_size(current: &mut (u16, u16), requested: (u16, u16), resize: impl FnOnce(PtySize) -> Result<()>) {
    if *current != requested {
        let (rows, cols) = requested;
        match resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }) {
            Ok(()) => *current = requested,
            Err(err) => log::debug!("could not resize PTY to {cols}x{rows}: {err}"),
        }
    }
}

/// Resizes the emulator's screen and moves the output generation with it, under the lock `scroll_text` reads both
/// with. Without the bump a copy taken before a resize stays valid after it, even when the size returns to the one
/// it was read at (A → B → A with no output in between).
fn set_screen_size(parser: &Mutex<crate::vt100::Parser<Callbacks>>, output_gen: &AtomicU64, rows: u16, cols: u16) {
    let mut p = lock(parser);
    // vt100 returns to the live screen on a resize (as xterm does); a pane scrolled back stays where it was.
    let offset = p.screen().scrollback();
    p.screen_mut().set_size(crate::term::vt_size(rows), crate::term::vt_size(cols));
    p.screen_mut().set_scrollback(offset);
    output_gen.fetch_add(1, Ordering::Release);
}

/// The text of `p` at output generation `generation`: `have` itself when it was read at the same generation
/// and size, otherwise read anew.
fn read_scroll_text(p: &mut crate::vt100::Parser<Callbacks>, generation: u64, have: Option<&ScrollText>) -> ScrollText {
    let size = crate::term::screen_size(p.screen());
    if let Some(text) = have.filter(|t| t.generation == generation && t.size == size) {
        return text.clone();
    }
    let (lines, history) = scrollback_lines(p);
    let (dropped, epoch) = (p.screen().history_dropped(), p.screen().reflow_epoch());
    ScrollText { lines: Arc::new(lines), history, dropped, epoch, generation, size }
}

/// The OSC 8 link at on-screen (row, col): address and column span.
fn hyperlink_in(p: &mut crate::vt100::Parser<Callbacks>, row: u16, col: u16) -> Option<(String, u16, u16)> {
    let screen = p.screen();
    let line = screen_base(screen) - screen.scrollback() + row as usize;
    let epoch = screen.reflow_epoch();
    p.callbacks()
        .hyperlinks
        .iter()
        .rev()
        // Links of another numbering (a reflow) are gone; the text check is a last guard against a mismatch.
        .find(|h| {
            h.epoch == epoch
                && h.line == line
                && col >= h.from
                && col < h.to
                && screen.rows(h.from, h.to - h.from).nth(row as usize).is_some_and(|t| t == h.text)
        })
        .map(|h| (h.url.clone(), h.from, h.to))
}

/// A search match: absolute line (0 = oldest scrollback line) and column span.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    pub line: usize,
    pub col: u16,
    pub width: u16,
}

/// The most matches a search keeps (`find_matches`): the newest ones, when there are more.
pub const MAX_MATCHES: usize = 10_000;

/// Case-insensitive plain text search; columns are computed with display width. At most `MAX_MATCHES` matches
/// come back, the newest ones; the flag says whether there were more. The lines are searched from the newest
/// back, so a capped search stops early instead of scanning all of a long scrollback.
pub fn find_matches(lines: &[String], query: &str) -> (Vec<Match>, bool) {
    let fold = |c: char| c.to_lowercase().next().unwrap_or(c);
    let q: Vec<char> = query.chars().map(fold).collect();
    if q.is_empty() {
        return (Vec::new(), false);
    }
    // Newest first; the matches of one line are pushed in reverse too, so the whole list is reversed at the end.
    let mut newest_first: Vec<Match> = Vec::new();
    let mut line_matches = Vec::new();
    let mut chars: Vec<(char, u16)> = Vec::new();
    for (line_no, line) in lines.iter().enumerate().rev() {
        chars.clear();
        chars.extend(line.chars().map(|c| (fold(c), unicode_width::UnicodeWidthChar::width(c).unwrap_or(0) as u16)));
        if chars.len() < q.len() {
            continue;
        }
        line_matches.clear();
        let mut col = 0u16;
        let mut i = 0;
        while i + q.len() <= chars.len() {
            if chars[i..i + q.len()].iter().zip(&q).all(|((a, _), b)| a == b) {
                let width = chars[i..i + q.len()].iter().map(|(_, w)| *w).sum();
                line_matches.push(Match { line: line_no, col, width });
                col += width;
                i += q.len();
            } else {
                col += chars[i].1;
                i += 1;
            }
        }
        newest_first.extend(line_matches.iter().rev());
        // One more than the cap is enough to know that there are more.
        if newest_first.len() > MAX_MATCHES {
            break;
        }
    }
    newest_first.reverse();
    let capped = newest_first.len() > MAX_MATCHES;
    newest_first.drain(..newest_first.len().saturating_sub(MAX_MATCHES));
    (newest_first, capped)
}

impl Drop for Pane {
    fn drop(&mut self) {
        self.kill_child();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn outer_terminal_variable_names_are_recognized() {
        for name in [
            "TERMINFO",
            "TERM_PROGRAM_VERSION",
            "TERM_SESSION_ID",
            "LC_TERMINAL",
            "LC_TERMINAL_VERSION",
            "WT_SESSION",
            "WT_PROFILE_ID",
            "VTE_VERSION",
            "TERMINAL_EMULATOR",
            "TMUX",
            "TMUX_PANE",
            "ITERM_SESSION_ID",
            "KITTY_WINDOW_ID",
            "KITTY_PID",
            "KITTY_LISTEN_ON",
            "KITTY_PUBLIC_KEY",
            "WEZTERM_PANE",
            "WEZTERM_UNIX_SOCKET",
            "GHOSTTY_RESOURCES_DIR",
            "GHOSTTY_BIN_DIR",
            "KONSOLE_VERSION",
            "KONSOLE_DBUS_SESSION",
            "ALACRITTY_WINDOW_ID",
        ] {
            assert!(is_outer_terminal_var(name), "{name} describes the outer terminal");
        }
        for name in [
            "TERM",
            "TERM_PROGRAM",
            "COLORTERM",
            "TERMINFO_DIRS",
            "SSH_CONNECTION",
            "SSH_TTY",
            "LC_ALL",
            "LANG",
            "KITTY",
            "WT",
            "NOBLE_PANE",
            "PATH",
            "VSCODE_INJECTION",
            "VSCODE_IPC_HOOK_CLI",
            "vscode_git_askpass_main",
        ] {
            assert!(!is_outer_terminal_var(name), "{name} is the pane's or the user's");
        }
    }

    #[test]
    fn a_pane_command_loses_the_outer_terminal_and_keeps_ssh_locale_and_vscode() {
        let mut cmd = crate::pty::CommandBuilder::new("shell");
        let outer = ["KITTY_WINDOW_ID", "TMUX", "WT_SESSION", "VTE_VERSION", "ITERM_PROFILE", "TERMINFO"];
        for name in outer {
            cmd.env(name, "1");
        }
        cmd.env("SSH_CONNECTION", "10.0.0.2 50000 10.0.0.1 22");
        cmd.env("LC_ALL", "en_US.UTF-8");
        // TERMINFO names the outer terminal's terminfo directory; TERMINFO_DIRS is the user's search path and stays.
        cmd.env("TERMINFO_DIRS", "/home/u/.terminfo");
        cmd.env("VSCODE_IPC_HOOK_CLI", "/run/user/1000/vscode-ipc.sock");
        cmd.env("VSCODE_GIT_ASKPASS_MAIN", "/usr/share/code/askpass-main.js");
        remove_outer_terminal_vars(&mut cmd);
        for name in outer {
            assert!(cmd.get_env(name).is_none(), "{name} reached the pane");
        }
        assert_eq!(cmd.get_env("SSH_CONNECTION"), Some(std::ffi::OsStr::new("10.0.0.2 50000 10.0.0.1 22")));
        assert_eq!(cmd.get_env("LC_ALL"), Some(std::ffi::OsStr::new("en_US.UTF-8")));
        assert_eq!(cmd.get_env("TERMINFO_DIRS"), Some(std::ffi::OsStr::new("/home/u/.terminfo")));
        assert_eq!(cmd.get_env("VSCODE_IPC_HOOK_CLI"), Some(std::ffi::OsStr::new("/run/user/1000/vscode-ipc.sock")));
        assert_eq!(
            cmd.get_env("VSCODE_GIT_ASKPASS_MAIN"),
            Some(std::ffi::OsStr::new("/usr/share/code/askpass-main.js"))
        );
        // The base environment is the test process's own: whatever terminal runs the tests is removed too.
        assert!(cmd.iter_full_env_as_str().all(|(name, _)| !is_outer_terminal_var(name)));
    }

    #[test]
    fn word_range_picks_paths_and_stops_at_delimiters() {
        let row: Vec<char> = "cd ~/code/app; echo \"hi there\"  ".chars().collect();
        assert_eq!(word_range(&row, 4), Some((3, 12)), "a path is one word");
        assert_eq!(word_range(&row, 3), Some((3, 12)));
        assert_eq!(word_range(&row, 2), None, "blank");
        assert_eq!(word_range(&row, 100), None, "past the row");
        let s = row.iter().collect::<String>();
        let hi = s.find("hi").unwrap();
        assert_eq!(word_range(&row, hi), Some((hi, hi + 1)), "quotes end the word");
    }

    use super::*;

    /// An emulator of `rows` x `cols` with `scrollback` lines and NOBLE's callbacks.
    fn test_parser(rows: u16, cols: u16, scrollback: usize) -> crate::vt100::Parser<Callbacks> {
        crate::vt100::Parser::new_with_callbacks(
            crate::term::vt_size(rows),
            crate::term::vt_size(cols),
            scrollback,
            Callbacks::default(),
        )
    }

    #[test]
    fn labels() {
        assert_eq!(process_label("C:\\WINDOWS\\system32\\cmd.exe", "x"), "cmd");
        assert_eq!(process_label("", "C:\\Program Files\\PowerShell\\7\\pwsh.exe"), "pwsh");
        assert_eq!(process_label("vim - notes.md", "bash"), "vim");
        assert_eq!(process_label("", ""), "shell");
        assert_eq!(process_label("/bin/zsh", "x"), "zsh");
        assert_eq!(process_label("✳ Claude Code", "pwsh"), "✳ Claude Code");
        assert_eq!(process_label("C:\\Tools\\NODE.EXE", "x"), "NODE");
        // Titles whose lowercase form has a different byte length must not panic.
        assert_eq!(process_label("\u{212A}x.exe", "x"), "\u{212A}x");
        assert_eq!(process_label("İİİİİ.exe", "x"), "İİİİİ");
    }

    #[test]
    fn a_title_with_a_folder_names_no_program() {
        for folder in [
            "MINGW64:/c/x/claude-app",
            "~/codex-fork",
            r"C:\Users\me\claude",
            "mert@box: ~/claude-app",
            "mert@claude-box: ~",
            "notes.md (~/claude-app) - VIM",
        ] {
            assert!(names_a_folder(folder), "{folder}");
        }
        for program in ["Claude Code", "codex", "claude-app", "", r"C:\Tools\claude.EXE", "Administrator: codex"] {
            assert!(!names_a_folder(program), "{program}");
        }
    }

    #[test]
    fn typed_command_drops_the_prompt() {
        assert_eq!(typed_command("~/app $ cargo test").as_deref(), Some("cargo test"));
        assert_eq!(typed_command("PS C:\\x> cargo test  ").as_deref(), Some("cargo test"));
        assert_eq!(typed_command("❯ npm run dev").as_deref(), Some("npm run dev"));
        // The first mark ends the prompt; later ones belong to the command.
        assert_eq!(typed_command("~/app $ echo # hi").as_deref(), Some("echo # hi"));
        // No known prompt, or nothing typed after it: no name.
        assert_eq!(typed_command("app main ~ cargo test"), None);
        assert_eq!(typed_command("~/app $ "), None);
    }

    #[test]
    fn cwd_urls() {
        assert_eq!(parse_cwd_url("file://host/home/me/my%20dir"), "/home/me/my dir");
        assert_eq!(parse_cwd_url("file://DESKTOP/C:/Users/Mert"), "C:/Users/Mert");
        assert_eq!(parse_cwd_url("C:\\x"), "C:\\x");
        // A '%' before a multi-byte character is kept as it is (used to panic).
        assert_eq!(parse_cwd_url("file://h/tmp/%aé"), "/tmp/%aé");
        assert_eq!(parse_cwd_url("file://h/tmp/%+a"), "/tmp/%+a");
        assert_eq!(msys_to_windows("/c/Users/me"), "C:/Users/me");
        assert_eq!(msys_to_windows("/d"), "D:/");
        assert_eq!(msys_to_windows("/home/me"), "/home/me");
        assert_eq!(msys_to_windows("/tmp"), "/tmp");
        assert_eq!(windows_cwd("/c/Users/me"), r"C:\Users\me");
        assert_eq!(windows_cwd("C:/Program Files/Git/usr"), r"C:\Program Files\Git\usr");
        assert_eq!(windows_cwd("//server/share/x"), r"\\server\share\x");
        assert_eq!(windows_cwd("/home/me"), "/home/me");
        assert_eq!(cwd_url_host("file://box/home"), Some("box".into()));
        assert_eq!(cwd_url_host("file:///home"), None);
        assert!(same_host("Box", "box.lan") && !same_host("box", "other"));
    }

    /// `key_mode` reads the flags of the screen that is shown: a push on the main screen is not seen on the alternate
    /// screen, and comes back when the main screen is shown again.
    #[test]
    fn key_mode_follows_the_shown_screen() {
        let mut p = test_parser(10, 40, 0);
        assert_eq!(key_mode(&p), KeyMode::default());
        p.process(b"\x1b[>1u\x1b[?1h");
        assert_eq!(key_mode(&p), KeyMode { app_cursor: true, kitty: 1, kitty_asked: false, win32: false });
        p.process(b"\x1b[?1049h");
        assert_eq!(key_mode(&p).kitty, 0, "the alternate screen has its own, empty, stack");
        p.process(b"\x1b[>1u");
        assert_eq!(key_mode(&p).kitty, 1);
        p.process(b"\x1b[?1049l");
        assert_eq!(key_mode(&p).kitty, 1, "the main stack is active again");
    }

    /// win32-input-mode is not per screen: `key_mode` reports it on the alternate screen too.
    #[test]
    fn key_mode_carries_win32_input_mode() {
        let mut p = test_parser(10, 40, 0);
        assert!(!key_mode(&p).win32);
        p.process(b"\x1b[?9001h\x1b[?1049h");
        assert!(key_mode(&p).win32);
    }

    /// `key_mode` carries the kitty ask: a query sets it, a push on the other screen clears it, and the prompt mark
    /// clears it too, so the shell that follows a program gets its Shift+Enter as before.
    #[test]
    fn key_mode_carries_kitty_asked() {
        let mut p = test_parser(10, 40, 0);
        assert!(!key_mode(&p).kitty_asked);
        p.process(b"\x1b[?u");
        assert!(key_mode(&p).kitty_asked);
        p.process(b"\x1b[?1049h");
        assert!(key_mode(&p).kitty_asked, "the ask is not per screen");
        p.process(b"\x1b[>0u");
        assert!(!key_mode(&p).kitty_asked, "a push clears it");
        p.process(b"\x1b[?u\x1b]133;A\x07");
        assert!(!key_mode(&p).kitty_asked, "the prompt mark clears it");
    }

    /// OSC 9;9 (Windows Terminal's cwd report) never records a network path: the pane falls back to the folder
    /// it started in and nothing probes the share (on Windows that would send the user's credentials to it).
    #[test]
    fn osc_9_9_refuses_network_paths() {
        assert!(is_network_path(r"\\server\share") && is_network_path("//server/share"));
        assert!(!is_network_path("/home/me") && !is_network_path(r"C:\x") && !is_network_path("/"));
        // A verbatim local path is a local folder (`canonicalize` writes them); a verbatim UNC path is a share.
        assert!(!is_network_path(r"\\?\C:\work") && !is_network_path("//?/c:/work") && !is_network_path(r"\\?\C:"));
        assert!(is_network_path(r"\\?\UNC\server\share") && is_network_path(r"\\?\UNC\server\share\x"));
        let mut parser = test_parser(10, 40, 0);
        parser.process(b"\x1b]9;9;C:\\work\\proj\x1b\\");
        assert_eq!(parser.callbacks().cwd.as_deref(), Some(r"C:\work\proj"));
        for hostile in [r"\\attacker\share", r#""\\attacker\share""#, " //attacker/share", r"\\?\UNC\attacker\share"] {
            parser.process(format!("\x1b]9;9;{hostile}\x1b\\").as_bytes());
            assert_eq!(parser.callbacks().cwd, None, "{hostile}");
        }
    }

    #[test]
    fn shell_command_args() {
        let pwsh = ShellSpec::new("C:\\pwsh.exe", vec!["-NoLogo".into()]);
        let with = pwsh.args_with_command(Some("claude"));
        assert_eq!(&with[..3], ["-NoLogo", "-NoExit", "-Command"]);
        assert!(with[3].starts_with(PWSH_CWD_HOOK) && with[3].ends_with("; claude"));
        assert!(!PWSH_CWD_HOOK.contains('"'));
        // The exit code is read first thing in the prompt and reported before the directory.
        assert!(PWSH_CWD_HOOK.contains("function global:prompt { $s=$?;"));
        assert!(PWSH_CWD_HOOK.find("]133;D;").unwrap() < PWSH_CWD_HOOK.find("]9;9;").unwrap());
        // The wrapped prompt still sees a failure in `$?` (a prompt may report its own status).
        assert!(PWSH_CWD_HOOK.ends_with("if (-not $s) { Write-Error '' -ErrorAction Ignore }; & $global:__nobleP }"));
        // PSReadLine's read-line is wrapped to mark a command's start, not for a blank line.
        assert!(PWSH_CWD_HOOK.contains("function global:PSConsoleHostReadLine {"));
        assert!(
            PWSH_CWD_HOOK.contains("if ($l -notmatch '^\\s*(#.*)?$') { [Console]::Write([char]27+']133;C'+[char]7) }")
        );
        // Set up front, so `Set-StrictMode` does not trip over it in the prompt.
        assert!(PWSH_CWD_HOOK.starts_with("$global:__nobleR=$null; "));
        assert_eq!(pwsh.args_with_command(None)[3], PWSH_CWD_HOOK);
        assert!(pwsh.extra_env(Some("claude")).is_empty());
        // The user's own `-Command` / `-File` (or an abbreviation) is left alone: no second `-Command`.
        for own in [["-Command", "Import-Module x"], ["-c", "x"], ["-File", "a.ps1"], ["-EncodedCommand", "AA"]] {
            let user: Vec<String> = own.iter().map(|a| a.to_string()).collect();
            let spec = ShellSpec::new("pwsh", user.clone());
            assert_eq!(spec.args_with_command(None), user, "{own:?}");
        }
        assert!(!ShellSpec::new("pwsh", vec!["-NoProfile".into()]).pwsh_runs_own_command());
        assert!(!ShellSpec::new("pwsh", vec!["-ConfigurationName".into(), "x".into()]).pwsh_runs_own_command());
        let cmd = ShellSpec::new("cmd.exe", vec![]);
        assert_eq!(cmd.args_with_command(Some("codex")), vec!["/K", "%NOBLE_LAUNCH%"]);
        let quoted = r#""C:\Program Files\x\claude.exe" --resume"#;
        assert!(cmd.extra_env(Some(quoted)).contains(&("NOBLE_LAUNCH".into(), quoted.into())));
        assert!(cmd.args_with_command(None).is_empty());
        let bash = ShellSpec::new("/bin/bash", vec![]);
        assert_eq!(bash.args_with_command(Some("gemini")), vec!["-c", "gemini; exec '/bin/bash'"]);
        assert!(bash.args_with_command(None).is_empty());
    }

    #[test]
    fn unix_shell_integration() {
        let dir = PathBuf::from("/data/shell");
        let with = |program: &str, args: Vec<String>| {
            let mut spec = ShellSpec::new(program, args);
            spec.integration = Some(dir.clone());
            spec
        };
        let rc = integration::bash_rc(&dir).display().to_string();
        let bash = with("/usr/bin/bash", vec!["-i".into()]);
        assert_eq!(bash.args_with_command(None), vec!["--rcfile".to_string(), rc.clone(), "-i".into()]);
        // After a launcher command the shell comes back with the integration.
        let launched = bash.args_with_command(Some("claude"));
        assert_eq!(launched[..2], ["-i", "-c"]);
        assert_eq!(launched[2], format!("claude; exec '/usr/bin/bash' '--rcfile' '{rc}' '-i'"));
        // Arguments that skip the startup files turn it off.
        assert_eq!(with("bash", vec!["--norc".into()]).args_with_command(None), vec!["--norc"]);
        // A login shell never reads `--rcfile`: the login script replaces the option.
        let login_rc = integration::bash_login_rc(&dir).display().to_string();
        for (args, rest) in [(vec!["-l"], vec![]), (vec!["--login", "-i"], vec!["-i"]), (vec!["-il"], vec!["-i"])] {
            let spec = with("bash", args.iter().map(|a| a.to_string()).collect());
            let want: Vec<String> = ["--rcfile", login_rc.as_str()].into_iter().chain(rest).map(Into::into).collect();
            assert_eq!(spec.args_with_command(None), want, "{args:?}");
        }
        // The launcher command itself still runs in a login shell.
        assert_eq!(with("bash", vec!["-l".into()]).args_with_command(Some("x"))[..2], ["-l", "-c"]);
        assert_eq!(without_bash_login("-O"), Some("-O".into()));
        assert_eq!(without_bash_login("--rcfile"), Some("--rcfile".into()));

        let zsh = with("/bin/zsh", vec![]);
        assert!(zsh.args_with_command(None).is_empty());
        let env = zsh.extra_env(None);
        let zdotdir = integration::zsh_dir(&dir).display().to_string();
        assert!(env.contains(&("ZDOTDIR".into(), zdotdir)), "{env:?}");
        assert!(with("zsh", vec!["-f".into()]).extra_env(None).is_empty());

        let fish = with("fish", vec![]);
        let args = fish.args_with_command(None);
        assert_eq!(args[0], "--init-command");
        assert!(args[1].starts_with("source '") && args[1].contains("noble.fish"), "{args:?}");
        assert_eq!(with("fish", vec!["-N".into()]).args_with_command(None), vec!["-N"]);

        // Other shells start as configured.
        assert!(with("/bin/dash", vec![]).args_with_command(None).is_empty());
        assert!(with("/bin/dash", vec![]).extra_env(None).is_empty());
    }

    #[test]
    fn unix_quoting() {
        let sh = ShellSpec::new("/bin/sh", vec![]);
        assert_eq!(sh.quote("it's"), r"'it'\''s'");
        let fish = ShellSpec::new("fish", vec![]);
        assert_eq!(fish.quote(r"a\b'c"), r"'a\\b\'c'");
        assert_eq!(sh.invocation_of(Path::new("/opt/my tool/x"), "--y").as_deref(), Some("'/opt/my tool/x' --y"));
        // cmd.exe: the path is quoted as any argument is; a `%` or `!` in it is refused (cmd would expand it).
        let cmd = ShellSpec::new("cmd.exe", vec![]);
        assert_eq!(
            cmd.invocation_of(Path::new(r"C:\Tools\noble.exe"), "update").as_deref(),
            Some(r#""C:\Tools\noble.exe" update"#)
        );
        assert_eq!(cmd.invocation_of(Path::new(r"C:\50%\noble.exe"), "update"), None);
        assert_eq!(cmd.invocation_of(Path::new(r"C:\hi!\noble.exe"), "update"), None);
    }

    /// Hostile file names are quoted so each shell takes them literally; what cmd.exe cannot
    /// take safely is refused. (The PTY test `hostile_file_name_is_not_executed` runs them.)
    #[test]
    fn argument_quoting_per_shell() {
        let hostile = "a $(touch x) `id` ' \" ; & | %PATH% !x! ^ ü 日本";
        let pwsh = ShellSpec::new(r"C:\Program Files\PowerShell\7\pwsh.exe", vec![]);
        assert_eq!(pwsh.quote_arg("C:\\a b\\x.rs").as_deref(), Some(r"'C:\a b\x.rs'"));
        assert_eq!(pwsh.quote_arg(hostile), Some(format!("'{}'", hostile.replace('\'', "''"))));
        // Typographic single quotes end a PowerShell string as well.
        assert_eq!(pwsh.quote_arg("it’s‘x‚y‛").as_deref(), Some("'it’’s‘‘x‚‚y‛‛'"));
        assert_eq!(ShellSpec::new("powershell", vec![]).quote_arg("$env:X").as_deref(), Some("'$env:X'"));

        let cmd = ShellSpec::new(r"C:\WINDOWS\system32\cmd.exe", vec![]);
        assert_eq!(
            cmd.quote_arg(r"C:\a&b^c|d<e>(f) ü 日本;'`.rs").as_deref(),
            Some(r#""C:\a&b^c|d<e>(f) ü 日本;'`.rs""#)
        );
        assert_eq!(cmd.quote_arg(r"C:\dir\").as_deref(), Some(r#""C:\dir\\""#));
        for refused in ["a\"b", "100%", "%PATH%", "hi!", "a\nb", "a\rb", hostile] {
            assert_eq!(cmd.quote_arg(refused), None, "{refused:?}");
        }
        assert_eq!(cmd.command_with_arg("notepad", "50%.txt"), None);

        for program in ["/bin/bash", "zsh", "/bin/sh", "dash"] {
            let sh = ShellSpec::new(program, vec![]);
            assert_eq!(sh.quote_arg(hostile), Some(format!("'{}'", hostile.replace('\'', r"'\''"))), "{program}");
            assert_eq!(sh.quote_arg("it's").as_deref(), Some(r"'it'\''s'"), "{program}");
            assert_eq!(sh.quote_arg(r"a\b").as_deref(), Some(r"'a\b'"), "{program}");
        }
        let fish = ShellSpec::new("/usr/bin/fish", vec![]);
        assert_eq!(fish.quote_arg(r"a\b'c $(x) ü").as_deref(), Some(r"'a\\b\'c $(x) ü'"));
        // Nushell: double quotes with `\"` and `\\`, since its single quotes cannot hold a `'`.
        for program in ["nu", "/usr/local/bin/nu"] {
            let nu = ShellSpec::new(program, vec![]);
            assert_eq!(nu.quote_arg("it's").as_deref(), Some(r#""it's""#), "{program}");
            assert_eq!(nu.quote_arg(r#"a\b"c $x (ls) ü"#).as_deref(), Some(r#""a\\b\"c $x (ls) ü""#), "{program}");
            assert_eq!(nu.command_with_arg("claude", "fix 'it'").as_deref(), Some(r#"claude "fix 'it'""#));
        }

        let bash = ShellSpec::new("bash", vec![]);
        assert_eq!(bash.command_with_arg("vim +3", "/tmp/a b;c").as_deref(), Some("vim +3 '/tmp/a b;c'"));
        // A NUL cannot be part of any argument.
        for spec in [&pwsh, &cmd, &bash, &fish] {
            assert_eq!(spec.quote_arg("a\0b"), None);
        }
    }

    /// `noble doctor` reports the integration per shell: the prompt hooks and scripts reach the shells that have
    /// them, and the arguments that replace the user's startup files turn them off.
    #[test]
    fn integration_applies_per_shell() {
        let with = |program: &str, args: &[&str]| ShellSpec {
            integration: Some(std::path::PathBuf::from("/data/shell")),
            ..ShellSpec::new(program, args.iter().map(|a| a.to_string()).collect())
        };
        assert!(with("pwsh", &["-NoProfile"]).integration_applies());
        assert!(!with("pwsh", &["-Command", "echo hi"]).integration_applies(), "its own command");
        assert!(with("/bin/bash", &[]).integration_applies());
        assert!(!with("/bin/bash", &["--norc"]).integration_applies());
        assert!(with("/usr/bin/zsh", &["-l"]).integration_applies());
        assert!(!with("/usr/bin/zsh", &["-f"]).integration_applies());
        assert!(with("/usr/bin/fish", &[]).integration_applies());
        assert!(!with("/usr/bin/fish", &["-N"]).integration_applies());
        assert!(!with("/bin/sh", &[]).integration_applies(), "sh has no integration");
        assert!(!ShellSpec::new("/bin/bash", vec![]).integration_applies(), "no integration folder: none");
    }

    #[test]
    fn launcher_invocation() {
        let pwsh = ShellSpec::new("powershell.exe", vec![]);
        // A command that is not on PATH stays as it is.
        assert_eq!(pwsh.invocation("definitely-not-a-real-tool --x"), "definitely-not-a-real-tool --x");
        if cfg!(windows) {
            let inv = pwsh.invocation("cmd /c echo hi");
            assert!(
                inv.starts_with("& '") && inv.to_lowercase().contains("cmd.exe'") && inv.ends_with(" /c echo hi"),
                "{inv}"
            );
            let cmd = ShellSpec::new("cmd.exe", vec![]);
            assert!(cmd.invocation("cmd").starts_with('"'));
        } else {
            // On Unix the command runs as written: the shell finds it on PATH itself.
            let bash = ShellSpec::new("/bin/bash", vec![]);
            assert_eq!(bash.invocation("sh -c 'echo hi'"), "sh -c 'echo hi'");
        }
    }

    /// A title set by a program that has since exited (the shell prompt came back) is
    /// dropped; one the shell sets for its prompt, after the mark, is kept.
    #[test]
    fn prompt_signal_drops_the_finished_programs_title() {
        for mark in [&b"\x1b]7;file://h/tmp\x07"[..], b"\x1b]9;9;C:\\x\x1b\\", b"\x1b]133;A\x07", b"\x1b]133;D;0\x07"] {
            let mut parser = test_parser(10, 40, 0);
            parser.process("\x1b]0;\u{2733} Claude Code\x07".as_bytes());
            assert_eq!(parser.callbacks().title, "\u{2733} Claude Code");
            // Agent progress (OSC 9;4) and notifications are not prompt marks.
            parser.process(b"\x1b]9;4;3;0\x07\x1b]9;done\x07");
            assert!(!parser.callbacks().prompt);
            assert_eq!(parser.callbacks().title, "\u{2733} Claude Code");
            parser.process(mark);
            assert!(parser.callbacks().prompt, "{mark:?}");
            assert_eq!(parser.callbacks().title, "", "{mark:?}");
            parser.process(b"\x1b]0;user@host: ~\x07");
            assert_eq!(parser.callbacks().title, "user@host: ~");
        }
    }

    #[test]
    fn callbacks_answer_queries() {
        let mut parser = test_parser(10, 40, 0);
        parser.process(b"abc\x1b[6n\x1b]7;file://h/tmp/x\x07\x1b]0;C:\\bin\\cmd.exe\x07");
        let cb = parser.callbacks();
        assert_eq!(cb.responses, b"\x1b[1;4R");
        assert_eq!(cb.title, "C:\\bin\\cmd.exe");
        assert_eq!(cb.cwd.as_deref(), Some("/tmp/x"));
        assert!(cb.prompt);
    }

    #[test]
    fn osc8_hyperlinks_are_tracked() {
        let mut parser = test_parser(5, 40, 100);
        parser.process(b"see \x1b]8;id=1;https://example.com/a;b\x1b\\docs\x1b]8;;\x1b\\ now");
        let links = &parser.callbacks().hyperlinks;
        assert_eq!(links.len(), 1);
        assert_eq!(
            links[0],
            Hyperlink { line: 0, from: 4, to: 8, url: "https://example.com/a;b".into(), text: "docs".into(), epoch: 0 }
        );
        // The absolute line number stays fixed while the screen scrolls.
        parser.process(b"\r\n\n\n\n\n\n\x1b]8;;file:///tmp/x.rs\x07x.rs\x1b]8;;\x07");
        let last = parser.callbacks().hyperlinks.back().unwrap().clone();
        assert_eq!((last.from, last.to), (0, 4));
        assert!(last.line >= 6, "{last:?}");
    }

    /// Once the scrollback is full its length stops growing while lines still scroll out. The stable line numbers
    /// (`screen_base`) follow the lines anyway: the link is found where it moved to, and not where it was.
    #[test]
    fn osc8_hyperlink_follows_a_full_scrollback() {
        let mut parser = test_parser(4, 40, 3);
        // Fill the scrollback (3 lines) first, then write a link on the bottom row.
        parser.process(b"1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n");
        parser.process(b"\x1b]8;;https://a.example/\x1b\\alpha\x1b]8;;\x1b\\");
        assert_eq!(hyperlink_in(&mut parser, 3, 2).map(|l| l.0).as_deref(), Some("https://a.example/"));
        // Two more lines scroll out: the link moved up to row 1 while the scrollback length is unchanged.
        parser.process(b"\r\nx\r\ny");
        assert_eq!(hyperlink_in(&mut parser, 3, 2), None);
        assert_eq!(hyperlink_in(&mut parser, 1, 2).map(|l| l.0).as_deref(), Some("https://a.example/"));
        // A link written after the scroll works too, and the first one is gone once its line left the scrollback.
        parser.process(b"\r\n\x1b]8;;https://b.example/\x1b\\beta\x1b]8;;\x1b\\");
        assert_eq!(hyperlink_in(&mut parser, 3, 1).map(|l| l.0).as_deref(), Some("https://b.example/"));
        parser.process(b"\r\n\r\n\r\n");
        let a_links = (0..4).filter(|&r| hyperlink_in(&mut parser, r, 1).is_some_and(|l| l.0 == "https://a.example/"));
        assert_eq!(a_links.count(), 0);
    }

    /// A growing screen pulls history back: the link keeps its line number, so it is found on its new row.
    #[test]
    fn osc8_hyperlink_survives_a_row_grow() {
        let mut parser = test_parser(3, 40, 100);
        parser.process(b"1\r\n2\r\n3\r\n\x1b]8;;https://a.example/\x1b\\alpha\x1b]8;;\x1b\\");
        assert_eq!(hyperlink_in(&mut parser, 2, 1).map(|l| l.0).as_deref(), Some("https://a.example/"));
        parser.screen_mut().set_size(crate::term::vt_size(6), crate::term::vt_size(40));
        assert_eq!(hyperlink_in(&mut parser, 2, 1), None);
        let row = parser.screen().cursor_position().0;
        assert_eq!(hyperlink_in(&mut parser, row, 1).map(|l| l.0).as_deref(), Some("https://a.example/"));
    }

    /// A reflow renumbers the lines: links of before it are gone (they would point at other text), links written
    /// after it work.
    #[test]
    fn osc8_hyperlinks_are_cleared_by_a_reflow() {
        let mut parser = test_parser(4, 40, 100);
        parser.process(b"\x1b]8;;https://a.example/\x1b\\alpha\x1b]8;;\x1b\\");
        assert_eq!(hyperlink_in(&mut parser, 0, 1).map(|l| l.0).as_deref(), Some("https://a.example/"));
        parser.screen_mut().set_size(crate::term::vt_size(4), crate::term::vt_size(20));
        assert_eq!(hyperlink_in(&mut parser, 0, 1), None);
        parser.process(b"\r\n\x1b]8;;https://b.example/\x1b\\beta\x1b]8;;\x1b\\");
        assert_eq!(parser.callbacks().hyperlinks.len(), 1, "the old link was dropped");
        assert_eq!(hyperlink_in(&mut parser, 1, 1).map(|l| l.0).as_deref(), Some("https://b.example/"));
        // A link still open across a reflow has no valid start: it is not recorded.
        parser.process(b"\x1b]8;;https://c.example/\x1b\\gam");
        parser.screen_mut().set_size(crate::term::vt_size(4), crate::term::vt_size(10));
        parser.process(b"ma\x1b]8;;\x1b\\");
        assert!(parser.callbacks().hyperlinks.iter().all(|h| h.url != "https://c.example/"));
    }

    /// The scrollback bar's length is the live scrollback after a reflow (a narrower pane has more lines).
    #[test]
    fn the_history_length_follows_a_reflow() {
        let mut parser = test_parser(4, 40, 1000);
        for i in 0..10 {
            parser.process(format!("{i} {}\r\n", "x".repeat(30)).as_bytes());
        }
        let before = parser.screen().scrollback_len();
        parser.screen_mut().set_size(crate::term::vt_size(4), crate::term::vt_size(20));
        assert!(parser.screen().scrollback_len() > before, "the lines wrap to more rows");
        parser.screen_mut().set_size(crate::term::vt_size(4), crate::term::vt_size(40));
        assert!(parser.screen().scrollback_len().abs_diff(before) <= 1, "the screen may start a row later");
    }

    #[test]
    fn bracketed_paste_drops_escape_characters() {
        // A pasted end marker must not close the paste early.
        let payload = |text: &str, bracketed: bool| {
            let (head, body, tail) = paste_parts(text, bracketed);
            format!("{head}{body}{tail}")
        };
        let evil = "ls\x1b[201~\nrm -rf x";
        assert_eq!(payload(evil, true), "\x1b[200~ls[201~\rrm -rf x\x1b[201~");
        assert_eq!(payload("a\r\nb\nc", true), "\x1b[200~a\rb\rc\x1b[201~");
        assert_eq!(payload("a\r\nb\nc", false), "a\rb\rc");
    }

    /// Control characters other than tab and line breaks never reach the tty from a bracketed paste; text,
    /// tabs, line breaks and non-ASCII letters survive. Without bracketed paste the text is untouched.
    #[test]
    fn bracketed_paste_drops_control_characters() {
        let payload = |text: &str, bracketed: bool| {
            let (head, body, tail) = paste_parts(text, bracketed);
            format!("{head}{body}{tail}")
        };
        let bracketed = |inner: &str| format!("\x1b[200~{inner}\x1b[201~");
        assert_eq!(payload("a\x03b\x04c\x1ad\x7fe\u{9b}f\u{85}g\x00h\x08i", true), bracketed("abcdefghi"));
        assert_eq!(payload("a\tb\nc\r\nd\re", true), bracketed("a\tb\rc\rd\re"));
        assert_eq!(payload("héllo wörld — 日本語 🙂 ¡ÿ!", true), bracketed("héllo wörld — 日本語 🙂 ¡ÿ!"));
        assert_eq!(payload("a\x03b", false), "a\x03b");
    }

    #[test]
    fn notifications_and_prompt_marks() {
        let mut parser = test_parser(10, 40, 0);
        // A progress bar (9;4) is not a notification.
        parser.process(b"]9;4;1;50");
        assert_eq!(parser.callbacks().notice, None);
        assert!(!parser.callbacks().prompt);
        parser.process(
            b"]9;

Claude needs your permission",
        );
        assert_eq!(parser.callbacks().notice.as_deref(), Some("Claude needs your permission"));
        parser.process(b"]777;notify;Build;done in 3s");
        assert_eq!(parser.callbacks().notice.as_deref(), Some("Build · done in 3s"));
        parser.process(b"]133;D;0");
        assert!(parser.callbacks().prompt);
    }

    /// `133;D;<code>` carries the exit code with the prompt signal; a bare `133;D` or `133;A` is a
    /// prompt without one and does not wipe a code that came just before it.
    #[test]
    fn exit_codes_from_prompt_marks() {
        let mut parser = test_parser(10, 40, 0);
        parser.process(b"\x1b]133;D;2\x07\x1b]7;file://h/tmp\x07");
        assert!(parser.callbacks().prompt);
        assert_eq!(parser.callbacks().exit, Some(2));
        parser.process(b"\x1b]133;D\x07\x1b]133;A\x07");
        assert_eq!(parser.callbacks().exit, Some(2));
        let cb = parser.callbacks_mut();
        cb.exit = None;
        cb.prompt = false;
        parser.process(b"\x1b]133;D\x07");
        assert!(parser.callbacks().prompt);
        assert_eq!(parser.callbacks().exit, None);
        // PowerShell's $LASTEXITCODE for a crashed Windows program, as signed or unsigned text.
        for (text, want) in [("0", 0), ("130", 130), ("-1073741510", -1073741510), ("3221225786", -1073741510)] {
            parser.callbacks_mut().exit = None;
            parser.process(format!("\x1b]133;D;{text}\x1b\\").as_bytes());
            assert_eq!(parser.callbacks().exit, Some(want), "{text}");
        }
        // Not a number: the prompt still counts, the code is unknown.
        parser.callbacks_mut().exit = None;
        parser.process(b"\x1b]133;D;x\x07");
        assert_eq!(parser.callbacks().exit, None);
    }

    /// A user's prompt that sends its own `133;D;<code>` right after NOBLE's hook (the Windows
    /// Terminal snippet, oh-my-posh) cannot hide the real code: the first one of a prompt wins.
    #[test]
    fn first_exit_code_of_a_prompt_wins() {
        let mut parser = test_parser(10, 40, 0);
        parser.process(b"\x1b]133;D;3\x07\x1b]9;9;C:/x\x1b\\\x1b]133;D;0\x07\x1b]133;A\x07PS> ");
        assert_eq!(parser.callbacks().exit, Some(3));
        let cb = parser.callbacks_mut();
        let exit = cb.exit.take();
        cb.prompt = false;
        assert_eq!(exit, Some(3));
        // The next prompt reports its own.
        parser.process(b"\x1b]133;D;0\x07\x1b]133;D;1\x07");
        assert_eq!(parser.callbacks().exit, Some(0));
    }

    /// `133;C` marks a command's start without being a prompt signal.
    #[test]
    fn command_start_mark() {
        let mut parser = test_parser(10, 40, 0);
        parser.process(b"ls\r\n\x1b]133;C\x07out\r\n");
        assert!(parser.callbacks().started.is_some());
        assert!(!parser.callbacks().prompt);
        parser.callbacks_mut().started = None;
        parser.process(b"\x1b]133;D;0\x07\x1b]133;A\x07");
        assert!(parser.callbacks().started.is_none() && parser.callbacks().prompt);
    }

    #[test]
    fn live_timer_text_and_schedule() {
        use std::time::Duration;
        let ms = Duration::from_millis;
        assert_eq!(live_timer(ms(1500), false), None);
        assert_eq!(live_timer(ms(7200), false).as_deref(), Some("◷ 0:07"));
        assert_eq!(live_timer(ms(7200), true).as_deref(), Some("◷"));
        assert_eq!(live_timer(ms(185_000), false).as_deref(), Some("◷ 3m"));
        assert_eq!(live_timer(ms(185_000), true).as_deref(), Some("◷ 3m"));
        assert_eq!(live_timer(ms(3_720_000), false).as_deref(), Some("◷ 1h02m"));
        // Redraws: when the timer appears, every second in the first minute, then each minute.
        assert_eq!(live_timer_next(ms(500), false), ms(1500));
        assert_eq!(live_timer_next(ms(7250), false), ms(755));
        assert_eq!(live_timer_next(ms(7250), true), ms(52_755));
        assert_eq!(live_timer_next(ms(185_000), false), ms(55_005));
        for t in [2000, 7250, 59_900, 60_000, 185_000, 4_000_000] {
            for battery in [false, true] {
                let next = live_timer_next(ms(t), battery);
                // The text never changes before the next redraw.
                assert_eq!(live_timer(ms(t), battery), live_timer(ms(t) + next - ms(10), battery), "{t} {battery}");
                assert!(next <= ms(60_005), "{t}");
            }
        }
    }

    #[test]
    fn search_is_case_insensitive_and_width_aware() {
        let lines = vec!["Error: x".to_string(), "日本 error error".to_string(), "none".to_string()];
        let (m, capped) = find_matches(&lines, "ERROR");
        assert_eq!(
            m,
            vec![
                Match { line: 0, col: 0, width: 5 },
                Match { line: 1, col: 5, width: 5 },
                Match { line: 1, col: 11, width: 5 },
            ]
        );
        assert!(!capped);
        assert!(find_matches(&lines, "").0.is_empty());
    }

    /// Past the cap the newest matches are kept, in order, and the flag says there were more; a cap that is
    /// exactly reached is not reported as one that cut anything.
    #[test]
    fn search_keeps_the_newest_matches_up_to_the_cap() {
        let lines: Vec<String> = (0..MAX_MATCHES + 5).map(|i| format!("x{i} x")).collect();
        let (m, capped) = find_matches(&lines, "x");
        assert!(capped);
        assert_eq!(m.len(), MAX_MATCHES);
        assert_eq!(m.last().unwrap().line, MAX_MATCHES + 4);
        assert!(m.windows(2).all(|w| (w[0].line, w[0].col) < (w[1].line, w[1].col)), "in order");
        let (m, capped) = find_matches(&["x".repeat(MAX_MATCHES)], "x");
        assert!(!capped && m.len() == MAX_MATCHES, "exactly the cap cuts nothing");
        // A single line over the cap is cut from its oldest match: the first match of the line goes.
        let line = "ab".repeat(MAX_MATCHES + 1);
        let (m, capped) = find_matches(&[line], "ab");
        assert!(capped);
        assert_eq!(m.len(), MAX_MATCHES);
        assert_eq!((m[0].col, m.last().unwrap().col), (2, 2 * MAX_MATCHES as u16));
    }

    #[test]
    fn selection_order() {
        let s = Selection { anchor: (3, 5), head: (1, 2), alternate: false, epoch: 0 };
        assert_eq!(s.ordered(), ((1, 2), (3, 5)));
        assert!(s.contains(2, 0));
        assert!(!s.contains(3, 6));
    }

    /// The copy of the scrollback is reused while neither output nor the size changed; new output or a
    /// resize reads the lines anew, and the history follows.
    #[test]
    fn scroll_text_is_reused_until_output_or_resize() {
        use std::sync::Arc;
        let mut p = test_parser(4, 20, 100);
        for i in 0..10 {
            p.process(format!("line {i}\r\n").as_bytes());
        }
        let a = super::read_scroll_text(&mut p, 1, None);
        assert!(a.history > 0 && a.lines.iter().any(|l| l.trim_end() == "line 0"));
        let b = super::read_scroll_text(&mut p, 1, Some(&a));
        assert!(Arc::ptr_eq(&a.lines, &b.lines), "same generation and size: the copy is reused");
        // Scrolling the view back does not change the text, so the copy is still reused.
        p.screen_mut().set_scrollback(3);
        let c = super::read_scroll_text(&mut p, 1, Some(&b));
        assert!(Arc::ptr_eq(&a.lines, &c.lines));
        p.screen_mut().set_scrollback(0);
        p.process(b"line 10\r\n");
        let d = super::read_scroll_text(&mut p, 2, Some(&c));
        assert!(!Arc::ptr_eq(&a.lines, &d.lines), "new output: fresh lines");
        assert!(d.lines.iter().any(|l| l.trim_end() == "line 10"));
        assert_eq!(d.history, a.history + 1);
        assert_eq!((d.dropped, d.epoch), (0, 0));
        p.screen_mut().set_size(crate::term::vt_size(4), crate::term::vt_size(10));
        let e = super::read_scroll_text(&mut p, 2, Some(&d));
        assert!(!Arc::ptr_eq(&d.lines, &e.lines), "resize: fresh lines");
        assert!(e.lines.iter().all(|l| l.chars().count() <= 10 || l.is_empty()));
    }

    /// A resize that returns the screen to the size the copy was read at must still read the lines anew: the
    /// generation moves with every resize (`set_screen_size`), so A → B → A with no output reuses nothing.
    #[test]
    fn resize_back_to_the_same_size_reads_anew() {
        use std::sync::Arc;
        let parser = Mutex::new(test_parser(4, 20, 100));
        let output_gen = AtomicU64::new(0);
        for i in 0..10 {
            lock(&parser).process(format!("line {i}\r\n").as_bytes());
        }
        let a = read_scroll_text(&mut lock(&parser), output_gen.load(Ordering::Acquire), None);
        set_screen_size(&parser, &output_gen, 4, 10);
        set_screen_size(&parser, &output_gen, 4, 20);
        let b = read_scroll_text(&mut lock(&parser), output_gen.load(Ordering::Acquire), Some(&a));
        assert!(!Arc::ptr_eq(&a.lines, &b.lines), "A to B to A: the copy from before the resizes is stale");
        assert_eq!(b.lines.len(), a.lines.len());
    }

    /// A resize keeps a pane that is scrolled back where it was (vt100 alone returns to the live screen).
    #[test]
    fn resize_keeps_the_scroll_position() {
        let parser = Mutex::new(test_parser(4, 20, 100));
        let output_gen = AtomicU64::new(0);
        for i in 0..30 {
            lock(&parser).process(format!("line {i}\r\n").as_bytes());
        }
        lock(&parser).screen_mut().set_scrollback(5);
        set_screen_size(&parser, &output_gen, 4, 10);
        assert_eq!(lock(&parser).screen().scrollback(), 5);
    }

    /// A kept copy drawn into another size is cut from its top left corner, padded with what the caller drew, and its
    /// cursor keeps its place when the new size still has it. No PTY is needed.
    #[test]
    fn a_kept_copy_is_cut_or_padded_to_the_new_size() {
        let mut copy = Buffer::empty(Rect::new(2, 1, 4, 3));
        for y in 0..3u16 {
            for x in 0..4u16 {
                copy[(2 + x, 1 + y)].set_symbol(&char::from(b'a' + (y * 4 + x) as u8).to_string());
            }
        }
        let mut buf = Buffer::empty(Rect::new(0, 0, 8, 4));
        for y in 0..4 {
            for x in 0..8 {
                buf[(x, y)].set_symbol(".");
            }
        }
        // Two rows and six columns from column 1: the copy's third row is cut, and its columns past 4 are padded.
        let inner = Rect::new(1, 0, 6, 2);
        // The copy's cursor (row 1, column 2 of the copy) keeps its place: column 1 + 2, row 0 + 1.
        assert_eq!(draw_copy(&mut buf, inner, &copy, Some((4, 2))), Some((3, 1)));
        let rows: Vec<String> = (0..4).map(|y| (0..8).map(|x| buf[(x, y)].symbol()).collect::<String>()).collect();
        assert_eq!(rows, [".abcd...", ".efgh...", "........", "........"]);
        // A cursor the new size cuts off is not drawn: left of or above the copy, or below the new height.
        assert_eq!(draw_copy(&mut buf, inner, &copy, Some((1, 1))), None);
        assert_eq!(draw_copy(&mut buf, inner, &copy, Some((3, 3))), None);
    }

    /// Color queries are answered with the pane's colors and end the way the query ended (BEL or ST), also when the
    /// query is cut between two reads; a color being set answers nothing. Runs on every OS (no PTY is needed).
    #[test]
    fn color_answers_end_like_the_query() {
        let colors = SharedColors::default();
        colors.write().unwrap().bg = [0x1e, 0x2f, 0x3c];
        let parser = Mutex::new(crate::vt100::Parser::new_with_callbacks(
            crate::term::vt_size(10),
            crate::term::vt_size(40),
            0,
            Callbacks::with_colors(colors.clone()),
        ));
        let output = AtomicU64::new(0);
        let (input, queue) = PtyInput::channel();
        let held = AtomicBool::new(false);
        let queued = || -> String { String::from_utf8(queue.try_iter().flatten().collect()).unwrap() };
        process_output(&parser, &output, &held, &input, b"\x1b]11;?\x07");
        assert_eq!(queued(), "\x1b]11;rgb:1e1e/2f2f/3c3c\x07");
        process_output(&parser, &output, &held, &input, b"\x1b]11;?\x1b\\");
        assert_eq!(queued(), "\x1b]11;rgb:1e1e/2f2f/3c3c\x1b\\");
        // Cut between two reads, in the middle of the terminator.
        process_output(&parser, &output, &held, &input, b"\x1b]11;?\x1b");
        assert_eq!(queued(), "");
        process_output(&parser, &output, &held, &input, b"\\");
        assert_eq!(queued(), "\x1b]11;rgb:1e1e/2f2f/3c3c\x1b\\");
        // Each query keeps its own terminator, in order with the other answers.
        process_output(&parser, &output, &held, &input, b"\x1b]10;?\x07\x1b[5n\x1b]4;1;?\x1b\\");
        let text = queued();
        assert!(text.starts_with("\x1b]10;rgb:cccc/cccc/cccc\x07\x1b[0n\x1b]4;1;rgb:c5c5/0f0f/1f1f\x1b\\"), "{text:?}");
        // Setting a color, or resetting it, is answered with nothing and does not break what follows.
        process_output(&parser, &output, &held, &input, b"\x1b]11;#102030\x07\x1b]4;1;rgb:ff/00/00\x07\x1b]111\x07ok");
        assert_eq!(queued(), "");
        assert!(lock(&parser).screen().contents().contains("ok"));
    }

    /// The reader thread's step on one chunk of output (`process_output`): the answers a program asks for are queued
    /// to the writer, in order, with nothing else. Runs on every OS: no PTY is needed to check the queue.
    #[test]
    fn query_answers_are_queued_to_the_writer() {
        let parser = Mutex::new(test_parser(10, 40, 0));
        let output = AtomicU64::new(0);
        let (input, queue) = PtyInput::channel();
        let held = AtomicBool::new(false);
        process_output(&parser, &output, &held, &input, b"ab\x1b[6n");
        process_output(&parser, &output, &held, &input, b"plain text\r\n");
        process_output(&parser, &output, &held, &input, b"\x1b[c\x1b[5n");
        let queued: Vec<u8> = queue.try_iter().flatten().collect();
        assert_eq!(queued, b"\x1b[1;3R\x1b[?1;2c\x1b[0n", "cursor position, primary DA, status");
        assert_eq!(input.queued.load(Ordering::Acquire), queued.len());
        assert_eq!(output.load(Ordering::Acquire), 3, "every chunk counts as output");
        assert!(lock(&parser).callbacks().responses.is_empty(), "the answers were taken out of the emulator");
    }

    /// The reader thread's step on synchronized output: a chunk that leaves a block open is held back (`true`, `held`
    /// set), a chunk that ends it releases it, several blocks in a chunk and a block split across chunks both work, and
    /// a full reset ends an open block, also when its `ESC` and `c` come in different reads.
    #[test]
    fn synchronized_blocks_are_held_until_they_end() {
        let parser = Mutex::new(test_parser(10, 40, 0));
        let output = AtomicU64::new(0);
        let held = AtomicBool::new(false);
        let (input, _queue) = PtyInput::channel();
        let step = |chunk: &[u8]| process_output(&parser, &output, &held, &input, chunk);
        assert!(!step(b"plain\r\n"), "no block: announced at once");
        assert!(step(b"\x1b[?2026hfirst half"), "the block is open after the chunk");
        assert!(held.load(Ordering::Acquire));
        assert!(step(b" second half"), "still open");
        assert!(!step(b"\x1b[?2026l"), "the `l` ends it");
        assert!(!held.load(Ordering::Acquire));
        assert!(!step(b"\x1b[?2026ha\x1b[?2026l\x1b[?2026hb\x1b[?2026l"), "two whole blocks in one chunk");
        assert!(step(b"\x1b[?2026ha\x1b[?2026lb\x1b[?2026hc"), "a block opened at the end of the chunk");
        assert!(!step(b"\x1b[?2026l"));
        assert!(!step(b"\x1b[?20"), "a sequence cut in two: no block yet");
        assert!(step(b"26h"), "its second half opens the block");
        assert!(!step(b"\x1bc"), "a full reset ends the block");
        assert!(!lock(&parser).callbacks().sync_open());
        assert!(step(b"\x1b[?2026htext\x1b"));
        assert!(!step(b"c"), "ESC at the end of one read, `c` at the start of the next");
        // A block opened after the reset in the same chunk stays open.
        assert!(step(b"\x1bc\x1b[?2026h"));
        assert_eq!(output.load(Ordering::Acquire), 13, "every chunk counts as output");
    }

    /// A block left open stays held while its time runs, and the held flag is what `release_sync` and `sync_wake` read:
    /// the block is over by itself at the timeout, with no byte arriving (the reader may be blocked in `read`).
    #[test]
    fn a_forgotten_block_is_over_after_the_timeout() {
        use std::time::Duration;
        let parser = Mutex::new(test_parser(10, 40, 0));
        lock(&parser).callbacks_mut().set_sync_timeout(Some(Duration::from_millis(60)));
        let output = AtomicU64::new(0);
        let held = AtomicBool::new(false);
        let (input, _queue) = PtyInput::channel();
        assert!(process_output(&parser, &output, &held, &input, b"\x1b[?2026hhalf a frame"));
        assert!(held.load(Ordering::Acquire));
        let left = lock(&parser).callbacks().sync_left().expect("the block is open");
        assert!(left <= Duration::from_millis(60));
        std::thread::sleep(Duration::from_millis(80));
        assert!(!lock(&parser).callbacks().sync_open(), "no `l` came, the time is up");
        assert!(held.load(Ordering::Acquire), "held until the main thread releases it");
        // The next chunk, whatever it is, is announced again.
        assert!(!process_output(&parser, &output, &held, &input, b"more"));
        assert!(!held.load(Ordering::Acquire));
    }

    /// Frames written back to back, every read ending inside the next one, keep a block open whenever NOBLE looks. The
    /// redraw still comes: the wait is counted from the last frame shown, not only from the newest block.
    #[test]
    fn back_to_back_split_frames_are_still_announced() {
        use std::time::{Duration, Instant};
        let parser = Mutex::new(test_parser(10, 40, 0));
        lock(&parser).callbacks_mut().set_sync_timeout(Some(Duration::from_millis(100)));
        let output = AtomicU64::new(0);
        let held = AtomicBool::new(false);
        let (input, _queue) = PtyInput::channel();
        let start = Instant::now();
        let mut announced = 0;
        let mut frame = 0;
        while announced < 3 {
            assert!(start.elapsed() < Duration::from_secs(20), "{announced} of {frame} chunks announced");
            frame += 1;
            let chunk = format!("\x1b[?2026l\x1b[?2026h\x1b[Hframe {frame}");
            if !process_output(&parser, &output, &held, &input, chunk.as_bytes()) {
                announced += 1;
                assert!(lock(&parser).callbacks().hold_left().is_none(), "drawing takes the screen as it is");
                lock(&parser).callbacks_mut().frame_shown();
                assert!(lock(&parser).callbacks().hold_left().is_some(), "and then holds again");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        // The chunk after a shown frame is held again, however slow the machine.
        assert!(announced <= frame / 2, "{announced} of {frame} chunks announced");
    }

    /// Input is written in the order it was queued, and nothing is queued past the cap: the program that does
    /// not read it cannot grow the queue, and a sender after the writer is gone is refused at once.
    #[test]
    fn queued_input_keeps_order_and_is_capped() {
        let (input, queue) = PtyInput::channel();
        assert!(input.send(b"ab") && input.send(b"") && input.send(b"c"));
        // The writer thread takes each chunk off the count once it is written.
        for want in [&b"ab"[..], b"c"] {
            let got = queue.recv().unwrap();
            assert_eq!(got, want);
            input.queued.fetch_sub(got.len(), Ordering::AcqRel);
        }
        assert!(input.send(&vec![0u8; MAX_QUEUED_INPUT]));
        assert!(!input.send(b"x"), "past the cap");
        assert_eq!(input.queued.load(Ordering::Acquire), MAX_QUEUED_INPUT, "the refused bytes are not counted");
        drop(queue);
        assert!(!input.send(b"y"), "the writer thread has ended");
    }

    /// A paste that fits is queued whole, in pieces of at most `WRITE_CHUNK`, with its markers around it.
    #[test]
    fn a_paste_is_queued_in_pieces_with_its_markers() {
        let (input, queue) = PtyInput::channel();
        let body = "x".repeat(WRITE_CHUNK * 2 + 5);
        assert!(input.send_paste("\x1b[200~", &body, "\x1b[201~"));
        let pieces: Vec<Vec<u8>> = queue.try_iter().collect();
        assert!(pieces.iter().all(|p| p.len() <= WRITE_CHUNK), "{:?}", pieces.iter().map(Vec::len).collect::<Vec<_>>());
        let all = pieces.concat();
        assert_eq!(all, format!("\x1b[200~{body}\x1b[201~").into_bytes());
        assert_eq!(input.queued.load(Ordering::Acquire), all.len());
    }

    /// A paste bigger than the queue keeps what fits, cut on a character boundary, and still gets its end marker: a
    /// bracketed paste left open would swallow the input typed after it. The refusal is reported (`false`).
    #[test]
    fn a_paste_past_the_cap_is_cut_but_still_ends() {
        let (input, queue) = PtyInput::channel();
        let body = "\u{e9}".repeat(MAX_QUEUED_INPUT);
        assert!(!input.send_paste("\x1b[200~", &body, "\x1b[201~"), "part of it was refused");
        let all: Vec<u8> = queue.try_iter().flatten().collect();
        assert_eq!(all.len(), MAX_QUEUED_INPUT, "the queue is full and nothing past it is written");
        assert!(all.starts_with(b"\x1b[200~") && all.ends_with(b"\x1b[201~"));
        let text = std::str::from_utf8(&all[6..all.len() - 6]).expect("the cut keeps the characters whole");
        assert!(text.chars().all(|c| c == '\u{e9}'));
        assert_eq!(input.queued.load(Ordering::Acquire), MAX_QUEUED_INPUT);
    }

    /// A paste that finds no room at all is refused whole: no marker is sent without the text, and the count
    /// does not change. Keys (`send`) are never cut: they are refused whole too.
    #[test]
    fn a_paste_without_room_is_refused_whole() {
        let (input, queue) = PtyInput::channel();
        assert!(input.send(&vec![0u8; MAX_QUEUED_INPUT]));
        assert!(!input.send_paste("\x1b[200~", "abc", "\x1b[201~"));
        assert!(!input.send(b"k"));
        let all: Vec<u8> = queue.try_iter().flatten().collect();
        assert_eq!(all, vec![0u8; MAX_QUEUED_INPUT], "only the first write is queued");
        assert_eq!(input.queued.load(Ordering::Acquire), MAX_QUEUED_INPUT);
    }

    /// The wait thread records the exit before it reports `PtyExit`, so a pane closed afterwards never signals
    /// the pid it reaped (`kill_child`).
    #[test]
    fn exit_is_recorded_before_pty_exit_is_sent() {
        let (program, args) = if cfg!(windows) { ("cmd", vec!["/C", "exit 0"]) } else { ("sh", vec!["-c", "exit 0"]) };
        let spec = ShellSpec::new(program, args.into_iter().map(String::from).collect());
        let (tx, rx) = std::sync::mpsc::channel();
        let cwd = std::env::temp_dir();
        let colors: SharedColors = Default::default();
        let spec_in =
            SpawnSpec { cwd: &cwd, command: None, shell: &spec, rows: 10, cols: 40, scrollback: 10, colors: &colors };
        let pane = Pane::spawn(7, spec_in, tx).unwrap();
        loop {
            match rx.recv_timeout(std::time::Duration::from_secs(20)) {
                Ok(AppEvent::PtyExit(7, _)) => break,
                Ok(_) => {}
                Err(e) => panic!("no PtyExit: {e}"),
            }
        }
        assert!(pane.exited.load(Ordering::Acquire));
    }

    /// A pane whose shell has already exited, so a test feeds its emulator alone (the reader thread is gone).
    fn exited_pane(scrollback: usize) -> Pane {
        let (program, args) = if cfg!(windows) { ("cmd", vec!["/C", "exit 0"]) } else { ("sh", vec!["-c", "exit 0"]) };
        let spec = ShellSpec::new(program, args.into_iter().map(String::from).collect());
        let (tx, rx) = std::sync::mpsc::channel();
        let cwd = std::env::temp_dir();
        let colors: SharedColors = Default::default();
        let spec_in =
            SpawnSpec { cwd: &cwd, command: None, shell: &spec, rows: 6, cols: 40, scrollback, colors: &colors };
        let pane = Pane::spawn(9, spec_in, tx).unwrap();
        loop {
            match rx.recv_timeout(std::time::Duration::from_secs(20)) {
                Ok(AppEvent::PtyExit(9, _)) => break,
                Ok(_) => {}
                Err(e) => panic!("no PtyExit: {e}"),
            }
        }
        pane
    }

    /// Ten commands of four lines each (the command, then three output lines), marked as the shells mark them.
    fn feed_commands(pane: &Pane, count: usize) {
        for i in 0..count {
            let bytes = format!("~ $ cmd{i}\r\n\x1b]133;C\x07a{i}\r\nb{i}\r\nc{i}\r\n\x1b]133;D;{i}\x07");
            pane.parser().process(bytes.as_bytes());
        }
    }

    #[test]
    fn command_blocks_hold_each_output_range_and_its_typed_line() {
        let pane = exited_pane(100);
        feed_commands(&pane, 3);
        let blocks = pane.command_blocks();
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[1].line.as_deref(), Some("~ $ cmd1"));
        assert_eq!(blocks[1].exit, Some(1));
        assert_eq!(pane.block_lines(&blocks[1]).unwrap(), vec!["a1", "b1", "c1"]);
        assert_eq!(pane.last_output_block().map(|b| b.exit), Some(Some(2)));
        // A command still running has no output yet.
        pane.parser().process(b"~ $ sleep\r\n\x1b]133;C\x07running\r\n");
        assert_eq!(pane.last_output_block().map(|b| b.exit), Some(Some(2)), "the finished one stays the last");
        assert!(pane.command_blocks().last().unwrap().end.is_none());
    }

    #[test]
    fn stepping_centers_each_command_and_returns_to_the_live_screen() {
        let pane = exited_pane(100);
        feed_commands(&pane, 10);
        // From the live view the previous command is the newest one; the middle row of the view shows it.
        assert!(pane.step_command(false).is_some());
        assert_eq!(pane.visible_row(3).unwrap().trim_end(), "a9");
        assert!(pane.step_command(false).is_some());
        assert_eq!(pane.visible_row(3).unwrap().trim_end(), "a8");
        assert!(pane.step_command(true).is_some());
        assert_eq!(pane.visible_row(3).unwrap().trim_end(), "a9");
        // Past the newest command the view returns to the live screen; there it stops.
        assert!(pane.step_command(true).is_some());
        assert_eq!(pane.scroll_offset(), 0);
        assert!(pane.step_command(true).is_none());
        assert_eq!(pane.scroll_offset(), 0);
    }

    #[test]
    fn stepping_stops_at_the_first_command() {
        let pane = exited_pane(100);
        feed_commands(&pane, 3);
        assert!(pane.step_command(false).is_some());
        assert_eq!(pane.visible_row(3).unwrap().trim_end(), "a2");
        assert!(pane.step_command(false).is_some());
        assert_eq!(pane.visible_row(3).unwrap().trim_end(), "a1");
        // The first command is at the top of the history, so it cannot be centered: the view shows it from the top.
        assert!(pane.step_command(false).is_some());
        assert_eq!(pane.visible_row(1).unwrap().trim_end(), "a0");
        assert!(pane.step_command(false).is_none(), "no earlier command: the view does not move");
        assert_eq!(pane.visible_row(1).unwrap().trim_end(), "a0");
    }

    #[test]
    fn the_failed_badge_scrolls_to_the_newest_command_output() {
        let pane = exited_pane(100);
        assert!(!pane.show_last_output(), "no command yet");
        feed_commands(&pane, 10);
        assert!(pane.show_last_output());
        assert_eq!(pane.visible_row(3).unwrap().trim_end(), "a9");
    }

    #[test]
    fn command_blocks_go_with_the_reflow_and_with_their_lines() {
        let pane = exited_pane(3);
        feed_commands(&pane, 2);
        assert_eq!(pane.command_blocks().len(), 2);
        // A column change renumbers the lines: no block survives it.
        pane.parser().screen_mut().set_size(crate::term::vt_size(6), crate::term::vt_size(20));
        assert!(pane.command_blocks().is_empty());
        // Output that scrolls the lines out of the 3-line history drops the block of the lines that went.
        feed_commands(&pane, 4);
        let blocks = pane.command_blocks();
        assert!(!blocks.is_empty() && blocks.len() < 4, "{blocks:?}");
        assert!(blocks.iter().all(|b| b.start >= pane.parser().screen().history_dropped()));
    }
    #[test]
    fn failed_pty_resize_can_retry_the_same_dimensions() {
        let mut current = (24, 80);
        super::sync_pty_size(&mut current, (30, 100), |_| anyhow::bail!("injected resize error"));
        assert_eq!(current, (24, 80));
        super::sync_pty_size(&mut current, (30, 100), |size| {
            assert_eq!((size.rows, size.cols), (30, 100));
            Ok(())
        });
        assert_eq!(current, (30, 100));
        super::sync_pty_size(&mut current, (30, 100), |_| panic!("already at size"));
    }
}
