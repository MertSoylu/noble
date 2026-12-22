//! Small, pure helpers: formatting, fuzzy matching, PATH lookup.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// Now as unix seconds (the format every stored timestamp uses).
pub fn unix_now() -> i64 {
    jiff::Timestamp::now().as_second()
}

/// Now as unix milliseconds.
pub fn unix_now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// Is this a dev install: `install.cmd` / `install.sh` install the binary as `noble-dev` so it
/// runs side by side with the stable `noble`.
pub fn is_dev_build() -> bool {
    static DEV: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *DEV.get_or_init(|| {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().eq_ignore_ascii_case("noble-dev")))
            .unwrap_or(false)
    })
}

/// Turns a byte count into a short human readable form: 1536 → "1.5K".
pub fn fmt_bytes(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "K", "M", "G", "T", "P"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        return format!("{bytes}B");
    }
    // The unit is checked against the value as it is shown: 1048575 bytes would round to "1024K", so it is "1.0M".
    // A value that rounds to 100 or more drops its decimal, so 99.96K is "100K", not "100.0K".
    let whole = |v: f64| v >= 99.95;
    let shown = |v: f64| if whole(v) { v.round() } else { (v * 10.0).round() / 10.0 };
    if shown(value) >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if whole(value) { format!("{value:.0}{}", UNITS[unit]) } else { format!("{value:.1}{}", UNITS[unit]) }
}

/// Bytes per second: "1.2M/s".
pub fn fmt_rate(bytes_per_sec: f64) -> String {
    format!("{}/s", fmt_bytes(bytes_per_sec.max(0.0) as u64))
}

/// Writes a duration with its two largest units: "2h 14m", "4d 3h", "45s".
pub fn fmt_duration(d: Duration) -> String {
    let s = d.as_secs();
    let (days, hours, mins) = (s / 86_400, (s % 86_400) / 3600, (s % 3600) / 60);
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {mins:02}m")
    } else if mins > 0 {
        format!("{mins}m")
    } else {
        format!("{s}s")
    }
}

/// Writes how long a command ran, compactly: "2.4s" (one decimal under 10 s), "12s", "1m05s", "1h02m".
pub fn fmt_took(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..10 => format!("{s}.{}s", d.subsec_millis() / 100),
        10..60 => format!("{s}s"),
        60..3600 => format!("{}m{:02}s", s / 60, s % 60),
        _ => format!("{}h{:02}m", s / 3600, s % 3600 / 60),
    }
}

/// Writes a past time in one compact unit: "now", "5m", "2h", "3d", "6w".
pub fn fmt_ago(d: Duration) -> String {
    let s = d.as_secs();
    if s < 60 {
        "now".into()
    } else if s < 3600 {
        format!("{}m", s / 60)
    } else if s < 86_400 {
        format!("{}h", s / 3600)
    } else if s < 86_400 * 14 {
        format!("{}d", s / 86_400)
    } else if s < 86_400 * 365 {
        format!("{}w", s / (86_400 * 7))
    } else {
        format!("{}y", s / (86_400 * 365))
    }
}

/// Display width (column) calculation.
pub fn width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

/// Fits text into `max` columns; appends "…" when it overflows.
pub fn truncate(s: &str, max: usize) -> String {
    if max == 0 {
        return String::new();
    }
    if width(s) <= max {
        return s.to_string();
    }
    let mut out = String::new();
    let mut w = 0;
    for ch in s.chars() {
        let cw = ch.width().unwrap_or(0);
        if w + cw + 1 > max {
            break;
        }
        out.push(ch);
        w += cw;
    }
    out.push('…');
    out
}

/// Cuts the start of text (for paths): "…\Desktop\noble".
pub fn truncate_left(s: &str, max: usize) -> String {
    if max == 0 {
        return String::new();
    }
    if width(s) <= max {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let mut out: Vec<char> = Vec::new();
    let mut w = 0;
    for ch in chars.iter().rev() {
        let cw = ch.width().unwrap_or(0);
        if w + cw + 1 > max {
            break;
        }
        out.push(*ch);
        w += cw;
    }
    out.push('…');
    out.iter().rev().collect()
}

/// Fills text right-aligned into `w` columns.
pub fn pad_left(s: &str, w: usize) -> String {
    let cur = width(s);
    if cur >= w { s.to_string() } else { format!("{}{s}", " ".repeat(w - cur)) }
}

/// Fills text left-aligned into `w` columns (truncates when it overflows).
pub fn pad_right(s: &str, w: usize) -> String {
    let t = truncate(s, w);
    let cur = width(&t);
    format!("{t}{}", " ".repeat(w.saturating_sub(cur)))
}

/// JSONC → JSON: drops `//` and `/* */` comments and trailing commas
/// (without touching the inside of strings).
pub fn strip_jsonc(text: &str) -> String {
    // Comments go first; then a second pass keeps only whitespace after a comma.
    strip_pass(&strip_pass(text, true), false)
}

fn strip_pass(text: &str, comments: bool) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut in_str = false;
    while i < chars.len() {
        let c = chars[i];
        if in_str {
            out.push(c);
            if c == '\\' && i + 1 < chars.len() {
                out.push(chars[i + 1]);
                i += 2;
                continue;
            }
            if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        match (c, chars.get(i + 1)) {
            ('"', _) => {
                in_str = true;
                out.push(c);
                i += 1;
            }
            ('/', Some('/')) if comments => {
                while i < chars.len() && chars[i] != '\n' {
                    i += 1;
                }
            }
            ('/', Some('*')) if comments => {
                i += 2;
                while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                    i += 1;
                }
                i += 2;
            }
            (',', _) if !comments => {
                // The comma is redundant when the next meaningful character closes.
                let mut j = i + 1;
                while j < chars.len() && chars[j].is_whitespace() {
                    j += 1;
                }
                if !matches!(chars.get(j), Some('}' | ']')) {
                    out.push(c);
                }
                i += 1;
            }
            _ => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// Drops a UTF-8 byte order mark: JSON written by Windows tools (PowerShell 5
/// `Set-Content -Encoding utf8`, Notepad) may start with one and serde rejects it.
pub fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

/// Shortens the home directory to "~".
pub fn tilde(path: &Path) -> String {
    // Compared by path components: "C:\Users\Mert2" is not under "C:\Users\Mert".
    if let Some(home) = dirs::home_dir()
        && let Ok(rest) = path.strip_prefix(&home)
    {
        if rest.as_os_str().is_empty() {
            return "~".into();
        }
        return format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display());
    }
    path.display().to_string()
}

/// A comparable key for a path: `/` separators, no trailing separator. Windows and macOS (APFS)
/// ignore case, so the key is lowercased there; Linux file systems are case-sensitive.
pub fn path_key(path: &Path) -> String {
    let input = path.to_string_lossy();
    let s = if cfg!(windows) { input.replace('\\', "/") } else { input.into_owned() };
    let s = s.trim_end_matches('/');
    // Keep the root itself ("/" or "C:/") recognizable.
    let s = if s.is_empty() && !path.as_os_str().is_empty() { "/" } else { s };
    if cfg!(any(windows, target_os = "macos")) { s.to_lowercase() } else { s.to_string() }
}

/// Whether two paths name the same folder (see `path_key`).
pub fn same_path(a: &Path, b: &Path) -> bool {
    path_key(a) == path_key(b)
}

/// Fuzzy substring match. `None` when there is no match; otherwise a score
/// (higher is better). Consecutive letters, word starts and an exact prefix are rewarded.
pub fn fuzzy_score(query: &str, text: &str) -> Option<i32> {
    fuzzy_match(query, text).map(|(score, _)| score)
}

/// `fuzzy_score` plus the positions (char indices into `text`) of the matched letters, in order.
pub fn fuzzy_match(query: &str, text: &str) -> Option<(i32, Vec<usize>)> {
    // One lowercase char per char, so that positions index `text` as it is written.
    let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
    let q: Vec<char> = query.chars().filter(|c| !c.is_whitespace()).map(lower).collect();
    if q.is_empty() {
        return Some((0, Vec::new()));
    }
    let orig: Vec<char> = text.chars().collect();
    let t: Vec<char> = orig.iter().map(|c| lower(*c)).collect();
    let mut score = 0i32;
    let mut positions = Vec::with_capacity(q.len());
    let mut qi = 0;
    let mut prev_match: Option<usize> = None;
    for (i, ch) in t.iter().enumerate() {
        if qi < q.len() && *ch == q[qi] {
            let mut s = 1;
            if let Some(p) = prev_match
                && p + 1 == i
            {
                s += 5;
            }
            let boundary = i == 0
                || matches!(t[i - 1], ' ' | '-' | '_' | ':' | '/' | '\\' | '.')
                || (orig[i].is_uppercase() && orig[i - 1].is_lowercase());
            if boundary {
                s += 8;
            }
            if i == 0 {
                s += 6;
            }
            score += s;
            positions.push(i);
            prev_match = Some(i);
            qi += 1;
        }
    }
    if qi < q.len() {
        return None;
    }
    // Short texts get a slight edge.
    score -= (t.len() as i32) / 8;
    Some((score, positions))
}

/// When the process `pid` started (seconds since the epoch), or `None` if it is not running.
/// Same on Windows, Linux and macOS (sysinfo); only that one process is read.
pub fn process_start(pid: u32) -> Option<u64> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let pid = Pid::from_u32(pid);
    let Ok(mut sys) = System::new() else {
        return None;
    };
    sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, ProcessRefreshKind::nothing());
    sys.process(pid).map(|p| p.start_time())
}

/// The directory named by the `noble <dir>` command line argument: `~` and `~/x` expand to the
/// home directory (a shell that did not expand it, e.g. cmd.exe), a relative path is taken from `cwd`.
/// Errors with a message for anything that is not an existing directory.
pub fn resolve_start_dir(arg: &str, cwd: &Path, home: Option<&Path>) -> Result<PathBuf, String> {
    resolve_start_dir_os(OsStr::new(arg), cwd, home)
}

/// Like `resolve_start_dir`, but does not require directory names to be valid Unicode.
pub fn resolve_start_dir_os(arg: &OsStr, cwd: &Path, home: Option<&Path>) -> Result<PathBuf, String> {
    let path = if let Some(home) = home
        && let Some(rest) = arg.as_encoded_bytes().strip_prefix(b"~")
        && rest.first().is_none_or(|&byte| matches!(byte, b'/' | b'\\'))
    {
        // Inspect only ASCII separators; the rest stays in its native encoding.
        let skip = rest.iter().take_while(|&&byte| matches!(byte, b'/' | b'\\')).count();
        // SAFETY: the bytes come from this OsStr and the skipped prefix consists solely of
        // ASCII characters, so the split is at a boundary in the native encoding.
        let tail = unsafe { OsStr::from_encoded_bytes_unchecked(&rest[skip..]) };
        home.join(tail)
    } else {
        PathBuf::from(arg)
    };
    // `absolute` rather than `canonicalize`, which gives `\\?\` paths on Windows; the current
    // directory is passed in (not read) so this stays testable.
    let path = if path.is_absolute() { path } else { cwd.join(path) };
    let path = std::path::absolute(&path).unwrap_or(path);
    if path.is_dir() { Ok(path) } else { Err(format!("'{}' is not a directory", arg.to_string_lossy())) }
}

/// Which of `dirs` pass `probe` within `timeout`; a probe that does not answer in time counts as unusable
/// (`dir_answers`).
pub fn usable_dirs(dirs: &[PathBuf], timeout: Duration, probe: fn(&Path) -> bool) -> HashSet<PathBuf> {
    dir_answers(dirs, timeout, probe).into_iter().filter(|(_, answer)| *answer == Some(true)).map(|(d, _)| d).collect()
}

/// What `probe` answered for each of `dirs` within `timeout`; all are probed in parallel. `Some` for an answer in
/// time, `None` for no answer. A stat on a network share that stopped answering (SMB/UNC on Windows,
/// NFS/SMB/sshfs mounts on Linux) can block for tens of seconds; a probe that does not answer in time is
/// `None`, and its thread is left to finish on its own.
pub fn dir_answers(dirs: &[PathBuf], timeout: Duration, probe: fn(&Path) -> bool) -> HashMap<PathBuf, Option<bool>> {
    let (tx, rx) = std::sync::mpsc::channel();
    for dir in dirs {
        let (thread_tx, thread_dir) = (tx.clone(), dir.clone());
        let spawned = std::thread::Builder::new().name("dir-probe".into()).spawn(move || {
            let ok = probe(&thread_dir);
            let _ = thread_tx.send((thread_dir, ok));
        });
        if spawned.is_err() {
            // No thread to spare: probe inline rather than drop the directory.
            let _ = tx.send((dir.clone(), probe(dir)));
        }
    }
    drop(tx);
    let deadline = std::time::Instant::now() + timeout;
    let mut answers: HashMap<PathBuf, Option<bool>> = dirs.iter().map(|d| (d.clone(), None)).collect();
    while let Ok((dir, ok)) = rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now())) {
        answers.insert(dir, Some(ok));
    }
    answers
}

/// Is there a graphical session to open files, folders and URLs in? Not over SSH (the user sits at
/// another machine: `open`, `explorer` or `xdg-open` would show things on this machine's screen), except
/// for a forwarded X11 display (`ssh -X`, `DISPLAY=localhost:10.0`), which is the user's own screen.
/// Windows: otherwise always; macOS: otherwise always; Linux and the BSDs: an X11/Wayland display and
/// `xdg-open` are needed (not on a text console).
pub fn has_desktop() -> bool {
    let ssh = over_ssh();
    if cfg!(windows) || cfg!(target_os = "macos") {
        return !ssh;
    }
    let var = |v: &str| std::env::var(v).ok().filter(|d| !d.is_empty());
    let display = if ssh {
        // A local display name (`:0`, `unix:0`) seen from SSH is the remote machine's own screen (tmux
        // started on the desktop, attached later over SSH); a forwarded one names a host.
        var("DISPLAY").is_some_and(|d| forwarded_display(&d))
    } else {
        var("DISPLAY").is_some() || var("WAYLAND_DISPLAY").is_some()
    };
    display && which("xdg-open").is_some()
}

/// An X11 `DISPLAY` that goes over the network (`localhost:10.0`, `host:0`), not this machine's screen.
fn forwarded_display(display: &str) -> bool {
    match display.split_once(':') {
        Some((host, _)) => !host.is_empty() && host != "unix" && !host.starts_with('/'),
        None => false,
    }
}

/// Does the outer terminal lack 24-bit color? Terminal.app before macOS 26 reads a truecolor sequence
/// as other attributes, which garbles the whole HUD; every other terminal NOBLE supports has truecolor
/// (Windows Terminal, the Linux terminals, iTerm2). `COLORTERM=truecolor` (or `24bit`) set by the user
/// is trusted. Over SSH `TERM_PROGRAM` is not forwarded, so this only applies on the Mac itself.
pub fn lacks_truecolor() -> bool {
    let colorterm = std::env::var("COLORTERM").unwrap_or_default().to_ascii_lowercase();
    if matches!(colorterm.as_str(), "truecolor" | "24bit") {
        return false;
    }
    if std::env::var("TERM_PROGRAM").ok().as_deref() != Some("Apple_Terminal") {
        return false;
    }
    let major = sysinfo::System::os_version()
        .ok()
        .and_then(|v| v.split('.').next().and_then(|m| m.parse::<u32>().ok()))
        .unwrap_or(0);
    major < 26
}

/// Running in an SSH session (the user sits at another machine).
pub fn over_ssh() -> bool {
    ["SSH_CONNECTION", "SSH_TTY"].iter().any(|v| std::env::var_os(v).is_some_and(|s| !s.is_empty()))
}

/// Creates a folder (and missing parents) for NOBLE's own files. Unix: a folder made here is 0700, so only
/// the owner can list the session, the state or the agent records in it; an existing folder keeps its mode.
/// Windows: nothing is set, the folder takes the ACL of the user profile it sits in (private to the user).
pub fn create_private_dir(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        return Ok(());
    }
    #[allow(unused_mut)]
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

/// Options for creating one of NOBLE's files (with `create_new`, `create`, …). Unix: the file is 0600 from
/// the moment it exists, so its text is never readable by others, even for a moment. Windows: a new file takes
/// the ACL of its folder (the user profile), so nothing is set here.
pub fn private_file_options() -> std::fs::OpenOptions {
    #[allow(unused_mut)]
    let mut options = std::fs::OpenOptions::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options
}

/// Moves `path` to `path` + ".1" when it is larger than `max` bytes, replacing an older ".1" (`store::replace_file`
/// renames over it on every platform). The next file at `path` starts empty. A missing or smaller file is left
/// alone, and every error is ignored: a log that cannot be moved is no reason to fail a start.
pub fn rotate_log(path: &Path, max: u64) {
    let Ok(meta) = std::fs::metadata(path) else { return };
    if meta.len() <= max {
        return;
    }
    let mut rotated = path.as_os_str().to_os_string();
    rotated.push(".1");
    let _ = crate::store::replace_file(path, Path::new(&rotated));
}

/// Appends `line` and a newline to the log at `path`, creating the folder and the file (0600 on Unix) when they are
/// missing. Nothing is written once the file has reached `cap` bytes, so a run that panics in a loop cannot fill the
/// disk. Errors are ignored: this runs inside the panic hook, and a log line is never a reason to fail.
pub fn append_log_line(path: &Path, cap: u64, line: &str) {
    if std::fs::metadata(path).is_ok_and(|m| m.len() >= cap) {
        return;
    }
    if let Some(dir) = path.parent() {
        let _ = create_private_dir(dir);
    }
    if let Ok(mut f) = private_file_options().create(true).append(true).open(path) {
        use std::io::Write;
        let _ = writeln!(f, "{line}");
    }
}

/// Git Bash on Windows (other platforms have their own bash): `bin\bash.exe` of the Git installation that owns `git`
/// on PATH, else of one in the usual folders, Program Files or the user's own `%LOCALAPPDATA%\Programs`.
pub fn git_bash() -> Option<PathBuf> {
    let folder = |name: &str| std::env::var_os(name).map(PathBuf::from);
    git_bash_in(which("git"), folder("ProgramFiles"), folder("LOCALAPPDATA"))
}

fn git_bash_in(git: Option<PathBuf>, programs: Option<PathBuf>, local: Option<PathBuf>) -> Option<PathBuf> {
    // `git` is `<Git>\cmd\git.exe`.
    let of_git = git.and_then(|g| Some(g.parent()?.parent()?.to_path_buf()));
    let usual = [programs.map(|p| p.join("Git")), local.map(|p| p.join("Programs").join("Git"))];
    let mut installs = of_git.into_iter().chain(usual.into_iter().flatten());
    installs.find_map(|git| Some(git.join("bin").join("bash.exe")).filter(|bash| bash.is_file()))
}

/// The command-line tool of an editor: on PATH, or on macOS inside its app bundle (`bundle_cli`). Windows and Linux
/// installers put the command on PATH.
pub fn editor_cli(name: &str) -> Option<PathBuf> {
    which(name).or_else(|| {
        if !cfg!(target_os = "macos") {
            return None;
        }
        let user_apps = dirs::home_dir().map(|h| h.join("Applications"));
        bundle_cli(name, [Some(PathBuf::from("/Applications")), user_apps].into_iter().flatten())
    })
}

/// macOS: an editor installed by dragging it to Applications has its command-line tool inside the app bundle, often
/// without a PATH entry ("Install 'code' command" is a separate step). `folders` are the Applications folders.
fn bundle_cli(name: &str, mut folders: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    let inner = match name {
        "code" => "Visual Studio Code.app/Contents/Resources/app/bin/code",
        "cursor" => "Cursor.app/Contents/Resources/app/bin/cursor",
        "windsurf" => "Windsurf.app/Contents/Resources/app/bin/windsurf",
        "zed" => "Zed.app/Contents/MacOS/cli",
        _ => return None,
    };
    folders.find_map(|folder| Some(folder.join(inner)).filter(|p| p.is_file()))
}

/// Finds an executable on PATH (checks PATHEXT on Windows).
pub fn which(name: &str) -> Option<PathBuf> {
    let candidate = Path::new(name);
    if candidate.components().count() > 1 {
        return candidate.exists().then(|| candidate.to_path_buf());
    }
    find_in_path(name, &std::env::var_os("PATH")?)
}

/// The absolute directories of a PATH value, in order. An empty or relative entry (`""`, `.`, `bin`) is
/// skipped: it would run a program from the folder NOBLE was started in, which the user did not choose.
fn path_dirs(path: &std::ffi::OsStr) -> impl Iterator<Item = PathBuf> + '_ {
    std::env::split_paths(path).filter(|dir| dir.is_absolute())
}

/// `which` for a bare program name, searching the absolute entries of `path` (see [`path_dirs`]).
fn find_in_path(name: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    let exts: Vec<String> = if cfg!(windows) {
        let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        let mut v: Vec<String> = pathext.split(';').filter(|e| !e.is_empty()).map(|e| e.to_lowercase()).collect();
        if Path::new(name).extension().is_some() {
            v.insert(0, String::new());
        }
        v
    } else {
        vec![String::new()]
    };
    for dir in path_dirs(path) {
        for ext in &exts {
            let full = dir.join(format!("{name}{ext}"));
            if full.is_file() {
                return Some(full);
            }
        }
    }
    None
}

/// Prepares a `Command` to run a program in the background; on Windows no console
/// window is opened. On Unix the program simply runs.
///
/// Windows `.cmd/.bat` shims (VS Code's `code.cmd`, npm tools) are started directly as
/// well: the standard library then runs them through cmd.exe itself and escapes every
/// argument for it (or refuses one it cannot pass safely). Going through `cmd /C` by
/// hand would leave `&`, `|` or `%` in an argument, e.g. a file name, to cmd.exe as
/// command syntax.
pub fn command_for(program: &Path) -> std::process::Command {
    #[allow(unused_mut)]
    let mut cmd = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.stdin(std::process::Stdio::null());
    cmd
}

/// Starts a program and does not wait for it (opening a browser, an editor, a file manager): all
/// three standard streams go to null. The child is reaped on a small background thread so it never
/// stays a zombie process.
pub fn spawn_detached(cmd: &mut std::process::Command) -> std::io::Result<()> {
    spawn_reporting(cmd, None)
}

/// `spawn_detached`, and on Unix a failed exit (an `xdg-open` with no handler, `open` on a missing app)
/// is sent back as `AppEvent::LaunchFailed(failed)` so the "opened" toast is corrected. Windows: the
/// launchers' exit codes say nothing (explorer.exe exits with 1 after opening a folder), so none is sent.
pub fn spawn_reporting(
    cmd: &mut std::process::Command,
    report: Option<(crate::event::Tx, String)>,
) -> std::io::Result<()> {
    use std::process::Stdio;
    // Unix: a process group of its own, so the SIGHUP that closing NOBLE's terminal window sends to
    // NOBLE's group does not take the browser or editor down with it. Windows: CREATE_NO_WINDOW already
    // detaches it from the console (`command_for`).
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    drop_pane_identity(cmd);
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    if cfg!(unix) {
        // Unix (Linux/macOS): an unwaited child stays a zombie until NOBLE exits, so wait for it on a thread.
        // If the thread cannot be started the child is left as it is (no worse than before).
        let _ = std::thread::Builder::new().name("reap".into()).spawn(move || {
            let failed = child.wait().is_ok_and(|s| !s.success());
            if failed && let Some((tx, text)) = report {
                let _ = tx.send(crate::event::AppEvent::LaunchFailed(text));
            }
        });
    } else {
        // Windows: dropping the handle is enough, the process table entry goes away with it.
        drop((child, report));
    }
    Ok(())
}

/// Removes `NOBLE_INSTANCE`, `NOBLE_WINDOW` and `NOBLE_PANE` from a program NOBLE starts itself. They name the pane whose agent hooks
/// write its state: a GUI program that inherits them (a browser, an editor, a file manager) would have the hooks of
/// the agents it runs report to that pane. The same on every platform: the variables are the command's environment.
fn drop_pane_identity(cmd: &mut std::process::Command) {
    cmd.env_remove("NOBLE_INSTANCE").env_remove("NOBLE_WINDOW").env_remove("NOBLE_PANE");
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Simple base64 encoder (to send OSC 52 to the outer terminal).
pub fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let acc = chunk.iter().enumerate().fold(0u32, |acc, (i, b)| acc | (*b as u32) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(BASE64[(acc >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Simple base64 decoder (for OSC 52 clipboard requests).
pub fn base64_decode(input: &[u8]) -> Option<Vec<u8>> {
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
    let clean: Vec<u8> = input.iter().copied().filter(|c| *c != b'=' && !c.is_ascii_whitespace()).collect();
    // One character left over holds 6 bits, less than a byte: the input was cut or is not base64. Decoding it would
    // invent a byte (a NUL for `A`), so the request is refused instead.
    if clean.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(clean.len() * 3 / 4);
    for chunk in clean.chunks(4) {
        let mut acc = 0u32;
        for (i, c) in chunk.iter().enumerate() {
            acc |= val(*c)? << (18 - 6 * i);
        }
        out.push((acc >> 16) as u8);
        if chunk.len() > 2 {
            out.push((acc >> 8) as u8);
        }
        if chunk.len() > 3 {
            out.push(acc as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_bash_is_found_next_to_git_or_in_the_usual_folders() {
        let base = std::env::temp_dir().join(format!("noble-gitbash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let install = |git: PathBuf| {
            std::fs::create_dir_all(git.join("bin")).unwrap();
            std::fs::write(git.join("bin").join("bash.exe"), "").unwrap();
            git.join("bin").join("bash.exe")
        };
        let (scoop, programs, local) = (base.join("apps"), base.join("programs"), base.join("local"));
        let find = |git: Option<&PathBuf>| {
            git_bash_in(git.map(|g| g.join("cmd").join("git.exe")), Some(programs.clone()), Some(local.clone()))
        };
        assert_eq!(find(None), None);
        let own = install(local.join("Programs").join("Git"));
        assert_eq!(find(None), Some(own.clone()), "a per-user install");
        let machine = install(programs.join("Git"));
        assert_eq!(find(None), Some(machine.clone()), "Program Files before it");
        let on_path = install(scoop.clone());
        assert_eq!(find(Some(&scoop)), Some(on_path), "the install git on PATH belongs to comes first");
        assert_eq!(find(Some(&base.join("elsewhere"))), Some(machine));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn an_editor_without_a_path_entry_is_found_in_its_app_bundle() {
        let base = std::env::temp_dir().join(format!("noble-bundle-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (system, user) = (base.join("system"), base.join("user"));
        let folders = || [system.clone(), user.clone()].into_iter();
        assert_eq!(bundle_cli("code", folders()), None);
        let code = user.join("Visual Studio Code.app/Contents/Resources/app/bin/code");
        std::fs::create_dir_all(code.parent().unwrap()).unwrap();
        std::fs::write(&code, "").unwrap();
        assert_eq!(bundle_cli("code", folders()), Some(code));
        assert_eq!(bundle_cli("vim", folders()), None);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn gui_programs_do_not_inherit_the_pane_identity() {
        let mut cmd = std::process::Command::new("browser");
        drop_pane_identity(&mut cmd);
        // A removed variable shows up in `get_envs` with no value.
        let removed: Vec<&str> =
            cmd.get_envs().filter(|(_, value)| value.is_none()).filter_map(|(name, _)| name.to_str()).collect();
        assert!(
            removed.contains(&"NOBLE_INSTANCE") && removed.contains(&"NOBLE_WINDOW") && removed.contains(&"NOBLE_PANE"),
            "{removed:?}"
        );
    }

    #[test]
    fn forwarded_x11_display_is_told_from_a_local_one() {
        assert!(forwarded_display("localhost:10.0"));
        assert!(forwarded_display("host.lan:0"));
        assert!(!forwarded_display(":0"));
        assert!(!forwarded_display(":1.0"));
        assert!(!forwarded_display("unix:0"));
        assert!(!forwarded_display("/tmp/launch-x/org.xquartz:0"));
    }

    #[test]
    fn start_dir_argument_resolves_relative_and_tilde() {
        let base = std::env::temp_dir().join(format!("noble-startdir-{}", std::process::id()));
        let sub = base.join("proj");
        std::fs::create_dir_all(&sub).unwrap();
        assert_eq!(resolve_start_dir("proj", &base, None).unwrap(), sub);
        assert_eq!(resolve_start_dir(".", &sub, None).unwrap(), sub, "'.' has no trailing component");
        assert_eq!(resolve_start_dir("~", Path::new("."), Some(&sub)).unwrap(), sub);
        assert_eq!(resolve_start_dir("~/x", Path::new("."), Some(&base)).unwrap_err(), "'~/x' is not a directory");
        assert_eq!(resolve_start_dir("~/proj", Path::new("."), Some(&base)).unwrap(), sub);
        assert!(resolve_start_dir("~\\proj", Path::new("."), Some(&base)).is_ok());
        assert_eq!(resolve_start_dir(&sub.to_string_lossy(), Path::new("."), None).unwrap(), sub);
        assert!(resolve_start_dir("missing", &base, None).is_err());
        // A file is not a directory.
        std::fs::write(base.join("f.txt"), "x").unwrap();
        assert!(resolve_start_dir("f.txt", &base, None).is_err());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn usable_dirs_gives_up_on_a_hanging_probe() {
        fn probe(p: &Path) -> bool {
            if p.ends_with("hangs") {
                std::thread::sleep(Duration::from_secs(60));
            }
            !p.ends_with("missing")
        }
        let dirs: Vec<PathBuf> = ["ok", "missing", "hangs"].iter().map(PathBuf::from).collect();
        let started = std::time::Instant::now();
        let usable = usable_dirs(&dirs, Duration::from_millis(300), probe);
        assert!(started.elapsed() < Duration::from_secs(5), "waited {:?}", started.elapsed());
        assert_eq!(usable, HashSet::from([PathBuf::from("ok")]));
        assert!(usable_dirs(&[], Duration::from_secs(5), probe).is_empty());
    }

    /// A script shim gets a hostile argument (a file name full of shell syntax) as plain
    /// text: nothing in it runs. Windows checks a `.cmd` shim (run through cmd.exe), Unix
    /// an executable `sh` script.
    /// NOBLE's folders and files are private on Unix (0700 / 0600) when they are created here.
    #[test]
    fn private_folders_and_files_are_owner_only() {
        let base = std::env::temp_dir().join(format!("noble-private-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let dir = base.join("data").join("agents");
        create_private_dir(&dir).unwrap();
        let file = dir.join("record.json");
        {
            use std::io::Write;
            let mut f = private_file_options().write(true).create_new(true).open(&file).unwrap();
            f.write_all(b"{}").unwrap();
        }
        // Unix: the modes are checked. Windows: the folder and file take the ACL of the profile, nothing to check.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
            assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A fresh folder for a log rotation test; named after the test, since the tests run in parallel.
    fn log_test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("noble-rotate-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn rotate_log_leaves_a_log_up_to_the_limit_alone() {
        let dir = log_test_dir("small");
        let log = dir.join("noble.log");
        std::fs::write(&log, "0123456789").unwrap();
        // Exactly `max` bytes is not larger than `max`.
        rotate_log(&log, 10);
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "0123456789");
        assert!(!dir.join("noble.log.1").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotate_log_moves_a_big_log_to_dot_one() {
        let dir = log_test_dir("big");
        let log = dir.join("noble.log");
        std::fs::write(&log, "x".repeat(200)).unwrap();
        rotate_log(&log, 100);
        assert!(!log.exists(), "the log must start again empty or absent");
        assert_eq!(std::fs::read_to_string(dir.join("noble.log.1")).unwrap(), "x".repeat(200));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotate_log_replaces_an_older_dot_one() {
        let dir = log_test_dir("replace");
        let log = dir.join("noble.log");
        std::fs::write(dir.join("noble.log.1"), "older rotated text").unwrap();
        std::fs::write(&log, "the newer log, larger than the limit").unwrap();
        rotate_log(&log, 10);
        assert!(!log.exists());
        assert_eq!(std::fs::read_to_string(dir.join("noble.log.1")).unwrap(), "the newer log, larger than the limit");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn append_log_line_stops_at_the_cap() {
        let dir = log_test_dir("append");
        // A folder that does not exist yet is created.
        let log = dir.join("logs").join("noble.log");
        append_log_line(&log, 40, "first line");
        append_log_line(&log, 40, "second");
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "first line\nsecond\n");
        // At the cap nothing more is written, and the file is left as it was.
        std::fs::write(&log, "x".repeat(40)).unwrap();
        append_log_line(&log, 40, "never written");
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "x".repeat(40));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotate_log_ignores_a_missing_log() {
        let dir = log_test_dir("missing");
        let log = dir.join("noble.log");
        rotate_log(&log, 10);
        assert!(!log.exists());
        assert!(!dir.join("noble.log.1").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn which_skips_empty_and_relative_path_entries() {
        // Relative to the test's folder, which holds a program of this name: it must not be found through
        // the relative entry, but is found through the absolute one.
        let name = format!("noble-which-{}", std::process::id());
        // Windows finds a program only through a PATHEXT extension (`.exe`), so the file carries one there;
        // Unix runs any executable file, so the file keeps the bare name.
        let file = if cfg!(windows) { format!("{name}.exe") } else { name.clone() };
        let rel = Path::new("target").join(format!("which-rel-{}", std::process::id()));
        std::fs::create_dir_all(&rel).unwrap();
        let program = rel.join(&file);
        std::fs::write(&program, "").unwrap();
        let abs = std::env::current_dir().unwrap().join(&rel);
        let relative_only = std::env::join_paths([PathBuf::new(), rel.clone(), PathBuf::from(".")]).unwrap();
        let with_abs = std::env::join_paths([PathBuf::new(), rel.clone(), abs.clone()]).unwrap();
        let found_relative = find_in_path(&name, &relative_only);
        let found_absolute = find_in_path(&name, &with_abs);
        let _ = std::fs::remove_dir_all(&rel);
        assert_eq!(found_relative, None);
        assert_eq!(found_absolute, Some(abs.join(&file)));
        let dirs: Vec<PathBuf> = path_dirs(&with_abs).collect();
        assert_eq!(dirs, vec![abs]);
    }

    #[test]
    fn command_for_passes_hostile_arguments_literally() {
        let dir = std::env::temp_dir().join(format!("noble-command-for-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("out.txt");
        let (shim, arg) = if cfg!(windows) {
            // `%1` keeps the quotes cmd.exe needs, so the batch file itself stays safe too.
            let shim = dir.join("args.cmd");
            std::fs::write(&shim, "@(echo(%1)> \"%~dp0out.txt\"\r\n").unwrap();
            (shim, "a&mkdir pwned&b|x ^y %PATH% (z)")
        } else {
            let shim = dir.join("args.sh");
            std::fs::write(&shim, "#!/bin/sh\nprintf '%s' \"$1\" > \"$(dirname \"$0\")/out.txt\"\n").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&shim, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            (shim, "a;mkdir pwned;$(mkdir pwned)`mkdir pwned`'\"b %PATH%")
        };
        // Without spaces as well: such an argument is not even quoted by the default rules.
        let tight = arg.replace(' ', "");
        for arg in [arg, tight.as_str()] {
            let status = command_for(&shim).arg(arg).current_dir(&dir).status().unwrap();
            assert!(status.success());
            let got = std::fs::read_to_string(&out).unwrap();
            assert!(got.contains(arg), "{got:?}");
            assert!(!dir.join("pwned").exists(), "an argument ran as a command: {arg}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn base64_round_trip() {
        for text in ["", "f", "fo", "foo", "foob", "fooba", "foobar", "çğ ✓"] {
            let encoded = base64_encode(text.as_bytes());
            assert_eq!(base64_decode(encoded.as_bytes()).unwrap(), text.as_bytes(), "{encoded}");
        }
        assert_eq!(base64_encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
    }

    #[test]
    fn tilde_only_shortens_paths_under_home() {
        let home = dirs::home_dir().unwrap();
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(tilde(&home), "~");
        assert_eq!(tilde(&home.join("src")), format!("~{sep}src"));
        // A sibling that only shares the name as a text prefix stays as it is.
        let sibling = PathBuf::from(format!("{}2", home.display())).join("x");
        assert_eq!(tilde(&sibling), sibling.display().to_string());
    }

    #[test]
    fn bytes_format() {
        assert_eq!(fmt_bytes(512), "512B");
        assert_eq!(fmt_bytes(1536), "1.5K");
        assert_eq!(fmt_bytes(32 * 1024 * 1024 * 1024), "32.0G");
        assert_eq!(fmt_bytes(300 * 1024 * 1024), "300M");
        // Just under a unit: the next unit, not "1024K" / "1024M".
        assert_eq!(fmt_bytes(1024 * 1024 - 1), "1.0M");
        assert_eq!(fmt_bytes(1024 * 1024 * 1024 - 1), "1.0G");
        assert_eq!(fmt_bytes(1023 * 1024 + 600), "1.0M");
        assert_eq!(fmt_bytes(1023 * 1024), "1023K");
        assert_eq!(fmt_bytes(1023), "1023B");
        // A value that rounds up to 100 has no decimal, like every value from 100 on.
        assert_eq!(fmt_bytes(102_350), "100K");
        assert_eq!(fmt_bytes(102_348), "99.9K");
        assert_eq!(fmt_bytes(u64::MAX), "16384P");
    }

    #[test]
    fn durations() {
        assert_eq!(fmt_duration(Duration::from_secs(45)), "45s");
        assert_eq!(fmt_duration(Duration::from_secs(2 * 3600 + 14 * 60)), "2h 14m");
        assert_eq!(fmt_duration(Duration::from_secs(4 * 86_400 + 3 * 3600)), "4d 3h");
        assert_eq!(fmt_ago(Duration::from_secs(30)), "now");
        assert_eq!(fmt_ago(Duration::from_secs(7200)), "2h");
        let ms = Duration::from_millis;
        assert_eq!(fmt_took(ms(40)), "0.0s");
        assert_eq!(fmt_took(ms(2_460)), "2.4s");
        assert_eq!(fmt_took(ms(9_999)), "9.9s");
        assert_eq!(fmt_took(ms(12_700)), "12s");
        assert_eq!(fmt_took(ms(65_000)), "1m05s");
        assert_eq!(fmt_took(ms(3_720_000)), "1h02m");
    }

    #[test]
    fn truncation() {
        assert_eq!(truncate("hello world", 8), "hello w…");
        assert_eq!(truncate("hi", 8), "hi");
        assert_eq!(truncate_left("C:\\Users\\Mert\\Desktop", 10), "…t\\Desktop");
        assert_eq!(pad_left("7", 3), "  7");
        assert_eq!(pad_right("abc", 5), "abc  ");
    }

    #[test]
    fn fuzzy() {
        assert!(fuzzy_score("spr", "Split Pane Right").is_some());
        assert!(fuzzy_score("xyz", "Split Pane Right").is_none());
        let a = fuzzy_score("new", "New Tab").unwrap();
        let b = fuzzy_score("new", "Go to Next Window").unwrap_or(-100);
        assert!(a > b);
    }

    #[test]
    fn fuzzy_match_positions() {
        // "spr" in "Split Pane Right": the first s, the first p after it, then the r of "Right" (char indices).
        let (score, at) = fuzzy_match("spr", "Split Pane Right").unwrap();
        assert_eq!(at, vec![0, 1, 11]);
        assert_eq!(Some(score), fuzzy_score("spr", "Split Pane Right"));
        assert_eq!(fuzzy_match("xyz", "Split Pane Right"), None);
        // Case-insensitive, and the positions index the text as written (not its lowercase form).
        assert_eq!(fuzzy_match("NEW", "New Tab").unwrap().1, vec![0, 1, 2]);
        assert_eq!(fuzzy_match("ta", "Tät Alpha").unwrap().1, vec![0, 4]);
        // An empty query matches with no positions.
        assert_eq!(fuzzy_match("  ", "anything"), Some((0, Vec::new())));
    }

    #[test]
    fn base64() {
        assert_eq!(base64_decode(b"aGVsbG8=").unwrap(), b"hello");
        assert_eq!(base64_decode(b"aGk=").unwrap(), b"hi");
        // Unpadded input and line breaks are taken (some programs send them).
        assert_eq!(base64_decode(b"aGk").unwrap(), b"hi");
        assert_eq!(base64_decode(b"aGVs\nbG8=").unwrap(), b"hello");
        assert_eq!(base64_decode(b"").unwrap(), b"");
        // One character left over is not a byte: cut or broken input is refused, not decoded into an invented byte.
        assert_eq!(base64_decode(b"A"), None);
        assert_eq!(base64_decode(b"QUJDR"), None);
        assert_eq!(base64_decode(b"QUJDRA=="), Some(b"ABCD".to_vec()));
        assert_eq!(base64_decode(b"aG!k"), None);
    }
}
