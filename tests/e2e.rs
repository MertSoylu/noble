//! End to end: the compiled `noble` runs in a real pseudo-terminal, keys are
//! sent and the screen is read with vt100. `NOBLE_HOME` is pointed at a temp
//! folder so the user's config is never touched.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Once};
use std::time::{Duration, Instant};

use noble::pty::{CommandBuilder, PtySize, native_pty_system};

use noble::term::pane::Callbacks;

/// The word the shell prints in `wait_shell_ready`. The command typed for it spells the word as `$((6*7))`, so
/// the echo of the typed line never contains the word: only the shell's output does.
const READY_WORD: &str = "e2e-ready-42";
const READY_COMMAND: &[u8] = b"echo e2e-ready-$((6*7))\r";

/// The screen as text, one line per row. `vt100::Screen::contents()` joins a row that wrapped onto the next one with
/// no line break, so a shell's output can end up on one long line with the text around it (on Windows the whole
/// screen was one such line in the failing run).
fn screen_text(screen: &noble::vt100::Screen) -> String {
    let (_, cols) = noble::term::screen_size(screen);
    screen.rows(0, cols).collect::<Vec<_>>().join("\n")
}

/// The first place `needle` occurs in `haystack` at or after `from`.
fn find_bytes(haystack: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    haystack.get(from..)?.windows(needle.len()).position(|w| w == needle).map(|at| at + from)
}

/// Whether `word` is a whole word of some line. Text stuck to it, such as a title's `├──word`, does not count.
fn has_word(text: &str, word: &str) -> bool {
    text.lines().any(|line| line.split_whitespace().any(|w| w == word))
}

struct Harness {
    parser: Arc<Mutex<noble::vt100::Parser<Callbacks>>>,
    /// Every byte NOBLE wrote to the terminal, in order: for the sequences the screen does not show.
    raw: Arc<Mutex<Vec<u8>>>,
    /// One entry per read of NOBLE's output: the length of `raw` after it and when the read came (`arrived`).
    arrivals: Arc<Mutex<Vec<(usize, Instant)>>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    child: Box<dyn noble::pty::Child + Send + Sync>,
    _master: Box<dyn noble::pty::MasterPty + Send>,
}

impl Harness {
    fn start(home: &PathBuf, rows: u16, cols: u16) -> Harness {
        let pty = native_pty_system();
        let pair = pty.openpty(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }).unwrap();
        let mut cmd = CommandBuilder::new(env!("CARGO_BIN_EXE_noble"));
        cmd.arg("--no-boot");
        cmd.env("NOBLE_HOME", home);
        cmd.env("NOBLE_NO_UPDATE_CHECK", "1");
        // `NOBLE_HOME` does not move the real home: without this the binary would read the developer's AI
        // credentials, call the providers and upgrade the hooks in the real ~/.claude/settings.json.
        cmd.env(noble::ai::ISOLATED_ENV, "1");
        // The runner's own TERM is not inherited as is: `TERM=dumb` (GitHub Actions and many CI shells) makes NOBLE
        // skip the keyboard query, so the tests that expect the push would fail there. The vendored pty
        // (`noble::pty`) does not set it.
        cmd.env("TERM", "xterm-256color");
        cmd.cwd(home);
        let child = pair.slave.spawn_command(cmd).unwrap();
        drop(pair.slave);
        let mut reader = pair.master.try_clone_reader().unwrap();
        let writer: Arc<Mutex<Box<dyn Write + Send>>> = Arc::new(Mutex::new(pair.master.take_writer().unwrap()));
        let parser = Arc::new(Mutex::new(noble::vt100::Parser::new_with_callbacks(
            noble::term::vt_size(rows),
            noble::term::vt_size(cols),
            0,
            Callbacks::default(),
        )));
        let raw = Arc::new(Mutex::new(Vec::new()));
        let arrivals = Arc::new(Mutex::new(Vec::new()));
        {
            let parser = parser.clone();
            let writer = writer.clone();
            let raw = raw.clone();
            let arrivals = arrivals.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 65536];
                while let Ok(n) = reader.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    // The arrival is logged while the bytes are still locked, so `arrived` finds it once it finds them.
                    let at = Instant::now();
                    let mut log = raw.lock().unwrap();
                    log.extend_from_slice(&buf[..n]);
                    arrivals.lock().unwrap().push((log.len(), at));
                    drop(log);
                    let resp = {
                        let mut p = parser.lock().unwrap();
                        p.process(&buf[..n]);
                        std::mem::take(&mut p.callbacks_mut().responses)
                    };
                    if !resp.is_empty() {
                        let mut w = writer.lock().unwrap();
                        let _ = w.write_all(&resp);
                        let _ = w.flush();
                    }
                }
            });
        }
        Harness { parser, raw, arrivals, writer, child, _master: pair.master }
    }

    fn screen(&self) -> String {
        screen_text(self.parser.lock().unwrap().screen())
    }

    /// Resizes the terminal NOBLE runs in, as dragging the window edge does: the PTY (NOBLE gets the resize) and
    /// the emulator that reads its output.
    fn resize(&self, rows: u16, cols: u16) {
        self._master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }).unwrap();
        self.parser.lock().unwrap().screen_mut().set_size(noble::term::vt_size(rows), noble::term::vt_size(cols));
    }

    fn send(&self, bytes: &[u8]) {
        let mut w = self.writer.lock().unwrap();
        w.write_all(bytes).unwrap();
        w.flush().unwrap();
        drop(w);
        std::thread::sleep(Duration::from_millis(150));
    }

    /// Waits until `bytes` appear in NOBLE's output and returns their position in it.
    fn wait_raw(&self, bytes: &[u8], secs: u64) -> usize {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            if let Some(at) = find_bytes(&self.raw.lock().unwrap(), bytes, 0) {
                return at;
            }
            assert!(Instant::now() < deadline, "timed out waiting for {bytes:02x?} in the output");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// When the read that completed the first `bytes` in NOBLE's output came in, if it has come in yet.
    fn arrived(&self, bytes: &[u8]) -> Option<Instant> {
        let end = find_bytes(&self.raw.lock().unwrap(), bytes, 0)? + bytes.len();
        self.arrivals.lock().unwrap().iter().find(|(len, _)| *len >= end).map(|(_, at)| *at)
    }

    fn wait_for(&self, what: &str, secs: u64) -> String {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            let s = self.screen();
            if s.contains(what) {
                return s;
            }
            if Instant::now() > deadline {
                panic!("timed out waiting for {what:?}; screen:\n{s}");
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Waits until the focused pane's shell runs what is typed: the word `echo` prints shows up as a word of its own
    /// (the title and the typed line do not count). Input typed while the shell is still starting can be lost, so the
    /// command is typed again every half second until it runs.
    fn wait_shell_ready(&self, secs: u64) {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            let s = self.screen();
            if has_word(&s, READY_WORD) {
                return;
            }
            assert!(Instant::now() < deadline, "the shell never ran a command; screen:\n{s}");
            self.send(READY_COMMAND);
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    /// Home's `t`, then ⏎ in the project picker: a shell in the folder of its first row.
    fn new_terminal(&self) {
        self.send(b"t");
        self.wait_for("NEW TAB", 10);
        self.send(b"\r");
        self.wait_for("ctrl+a menu", 10);
    }

    /// Prefix + v, then ⏎ in the project picker: a split in the focused pane's folder.
    fn split_right(&self) {
        self.send(b"\x01");
        self.send(b"v");
        self.wait_for("SPLIT RIGHT", 10);
        self.send(b"\r");
    }

    fn wait_exit(&mut self, secs: u64) -> bool {
        let deadline = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

/// A folder for one test's NOBLE home: emptied first, removed when the test ends (also on a panic). Declared
/// before the harness, so the app is killed before its folder is removed.
struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Home {
        let path = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Home(path)
    }
}

impl std::ops::Deref for Home {
    type Target = PathBuf;
    fn deref(&self) -> &PathBuf {
        &self.0
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The screen reading behind `wait_shell_ready`, checked without a shell: a row that wrapped onto the next one is
/// still read as its own line, and neither the title nor the typed command counts as the output.
#[test]
fn ready_word_is_read_from_its_own_row() {
    let read = |bytes: &[u8]| {
        let mut parser = noble::vt100::Parser::new(noble::term::vt_size(6), noble::term::vt_size(20), 0);
        parser.process(bytes);
        (parser.screen().contents(), has_word(&screen_text(parser.screen()), READY_WORD))
    };
    // The first row fills all 20 columns and wraps: `contents()` glues the output to it on one line.
    let (joined, found) = read(b"0123456789ABCDEFGHIJe2e-ready-42\r\n$ ");
    assert!(!joined.lines().any(|l| l.trim() == READY_WORD), "the wrapped row was not joined: {joined:?}");
    assert!(found, "the output on a wrapped row was not found");
    let (_, found) = read(b"PS C:\\> echo e2e-ready-42\r\ne2e-ready-42\r\nPS C:\\> ");
    assert!(found, "the output after the typed command was not found");
    let (_, found) = read(b"PS C:\\> echo e2e-ready-$((6*7))\r\nPS C:\\> ");
    assert!(!found, "the typed command counted as the output");
    let (_, found) = read("├──e2e-ready-42\r\n".as_bytes());
    assert!(!found, "the title counted as the output");
}

/// Writes an `e2e-*.txt` dump into `target/audit`. The first call of the run removes the earlier `e2e-*` dumps (once,
/// before any is written); the render binary clears the other files there and leaves these alone.
fn save(name: &str, text: &str) {
    static CLEARED: Once = Once::new();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target").join("audit");
    CLEARED.call_once(|| {
        let _ = std::fs::create_dir_all(&dir);
        let Ok(entries) = std::fs::read_dir(&dir) else { return };
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().starts_with("e2e-") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    });
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join(format!("e2e-{name}.txt")), text);
}

#[test]
fn full_session_lifecycle() {
    let home = Home::new("noble-e2e");

    let mut h = Harness::start(&home, 34, 120);
    // First launch: welcome card; esc dismisses it for good.
    let s = h.wait_for("WELCOME TO NOBLE", 20);
    save("welcome", &s);
    h.send(b"");
    let deadline = Instant::now() + Duration::from_secs(5);
    while h.screen().contains("WELCOME TO NOBLE") {
        assert!(Instant::now() < deadline, "welcome did not close");
        std::thread::sleep(Duration::from_millis(100));
    }
    let state = std::fs::read_to_string(home.join("state.json")).unwrap_or_default();
    assert!(state.contains("\"welcomed\": true"), "welcome not remembered: {state}");
    let s = h.wait_for("Projects", 20);
    save("bridge", &s);
    assert!(s.contains("Settings"));
    // The config template is written on the first run.
    assert!(home.join("config.toml").exists());

    // New tab + command.
    h.new_terminal();
    h.wait_shell_ready(20);
    // One command, then wait for its output: a second line sent right after the first can arrive in the same input
    // burst, and Windows then reads the two as a paste (a confirmation dialog, nothing runs). The typed line spells
    // the result as `$((6*7))`, so only the output matches.
    h.send(b"echo e2e-marker-$((6*7))\r");
    let s = h.wait_for("e2e-marker-42", 20);
    save("terminal", &s);

    // Split: prefix + v, then the picker's first row.
    h.split_right();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let s = h.screen();
        // Two panes side by side share a joined line; the focused one shows the zoom button.
        if s.contains('┬') && s.contains('⤢') {
            save("split", &s);
            break;
        }
        assert!(Instant::now() < deadline, "split never showed:\n{s}");
        std::thread::sleep(Duration::from_millis(100));
    }

    // Back to the bridge: the SESSIONS panel must show the tab.
    h.send(b"\x1b0");
    let s = h.wait_for("2 terminals open", 10);
    save("bridge-with-session", &s);

    // The palette opens and closes.
    h.send(b"\x1bp");
    h.wait_for("COMMAND", 5);
    h.send(b"\x1b");
    std::thread::sleep(Duration::from_millis(300));

    // Quit: confirmation window, then the session is saved.
    h.send(b"q");
    let s = h.wait_for("QUIT NOBLE", 5);
    save("quit", &s);
    h.send(b"y");
    assert!(h.wait_exit(15), "noble did not exit");
    let session = home.join("session.json");
    assert!(session.exists(), "session.json not written");
    let text = std::fs::read_to_string(&session).unwrap();
    assert!(text.contains("\"split\""), "split layout not saved: {text}");
    drop(h);

    // Restart: the tab comes back.
    let mut h = Harness::start(&home, 34, 120);
    let s = h.wait_for("2 terminals open", 25);
    save("restored", &s);
    assert!(
        !s.contains("WELCOME TO NOBLE"),
        "welcome shown again:
{s}"
    );
    h.send(b"q");
    h.wait_for("QUIT NOBLE", 5);
    h.send(b"y");
    assert!(h.wait_exit(15));
    drop(h);
}

/// Idle resource use: with the bridge open the average CPU must stay low.
/// `cargo test --release --test e2e idle -- --ignored --nocapture`
/// How much CPU the process used over `secs` seconds: (ms per minute, memory).
/// The total CPU time difference is used; far less noisy than instant percentages.
/// The duration can be extended with `NOBLE_IDLE_SECS` (≥100 to catch periodic work).
fn measure(h: &Harness, secs: u64) -> (f64, u64) {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
    let secs = std::env::var("NOBLE_IDLE_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(secs);
    let pid = Pid::from_u32(h.child.process_id().unwrap());
    let mut sys = System::new().expect("sysinfo starts");
    let kind = ProcessRefreshKind::nothing().with_cpu().with_memory();
    let read = |sys: &mut System| {
        sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, kind);
        sys.process(pid).map(|p| (p.accumulated_cpu_time(), p.memory())).unwrap_or((0, 0))
    };
    let (start, _) = read(&mut sys);
    let t0 = Instant::now();
    std::thread::sleep(Duration::from_secs(secs));
    let (end, mem) = read(&mut sys);
    let per_min = end.saturating_sub(start) as f64 * 60.0 / t0.elapsed().as_secs_f64();
    (per_min, mem)
}

fn idle_home(tag: &str) -> Home {
    let home = Home::new(&format!("noble-idle-{tag}"));
    // A typical idle state is measured: the welcome card was already dismissed.
    std::fs::write(home.join("state.json"), r#"{"welcomed": true}"#).unwrap();
    home
}

/// Idle resource use: with Home open the average CPU must stay low.
#[test]
#[ignore]
fn idle_cpu_is_low() {
    let home = idle_home("home");
    let h = Harness::start(&home, 34, 120);
    h.wait_for("Projects", 20);
    std::thread::sleep(Duration::from_secs(3));
    let (ms, mem) = measure(&h, 20);
    println!("idle home: {ms:.0} ms CPU per minute ({:.2}% of one core) · rss {} MB", ms / 600.0, mem / 1024 / 1024);
    assert!(ms < 15_000.0, "idle CPU too high: {ms} ms/min");
    drop(h);
}

/// Idle terminal tab: the shell is waiting, NOBLE must do almost no work.
#[test]
#[ignore]
fn idle_terminal_cpu_is_low() {
    let home = idle_home("term");
    let h = Harness::start(&home, 34, 120);
    h.wait_for("Projects", 20);
    h.new_terminal();
    std::thread::sleep(Duration::from_secs(4));
    let (ms, mem) = measure(&h, 20);
    println!(
        "idle terminal: {ms:.0} ms CPU per minute ({:.2}% of one core) · rss {} MB",
        ms / 600.0,
        mem / 1024 / 1024
    );
    assert!(ms < 15_000.0, "idle CPU too high: {ms} ms/min");
    drop(h);
}

/// `noble <dir>` needs an existing folder: anything else prints an error and exits non-zero before the
/// terminal is touched. A second folder and unknown options are refused too; `--help` describes the argument.
#[test]
fn folder_argument_is_validated() {
    // Its own NOBLE home, and the isolation every e2e test uses (no AI credentials, no hooks, no update check).
    let home = Home::new("noble-e2e-args");
    let run = |args: &[&str]| {
        std::process::Command::new(env!("CARGO_BIN_EXE_noble"))
            .args(args)
            .env("NOBLE_HOME", &*home)
            .env(noble::ai::ISOLATED_ENV, "1")
            .env("NOBLE_NO_UPDATE_CHECK", "1")
            .output()
            .unwrap()
    };
    let missing = std::env::temp_dir().join("noble-no-such-folder-xyz");
    let out = run(&[missing.to_str().unwrap()]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("is not a directory"));
    // A mistyped subcommand reads as a folder name, so the error points at the help.
    let out = run(&["updat"]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && err.contains("is not a directory (try --help)"), "{err}");

    let file = std::env::temp_dir().join(format!("noble-arg-file-{}", std::process::id()));
    std::fs::write(&file, "x").unwrap();
    assert!(!run(&[file.to_str().unwrap()]).status.success(), "a file is not a folder");
    let _ = std::fs::remove_file(&file);

    let out = run(&["--nonsense"]);
    assert!(!out.status.success());
    let dir = std::env::temp_dir();
    let out = run(&[dir.to_str().unwrap(), dir.to_str().unwrap()]);
    assert!(!out.status.success(), "only one folder");

    let help = String::from_utf8_lossy(&run(&["--help"]).stdout).into_owned();
    assert!(help.contains("<dir>"), "{help}");
}

/// `noble doctor` prints its report without a terminal: it exits 0, shows every section, marks the machine-wide
/// probes as skipped under the isolation every e2e test uses, and writes nothing into NOBLE's folder.
#[test]
fn doctor_prints_its_report() {
    let home = Home::new("noble-e2e-doctor");
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_noble"))
        .arg("doctor")
        .env("NOBLE_HOME", &*home)
        .env(noble::ai::ISOLATED_ENV, "1")
        .env("NOBLE_NO_UPDATE_CHECK", "1")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(out.status.success(), "stderr: {}\n{text}", String::from_utf8_lossy(&out.stderr));
    for section in
        ["[NOBLE]", "[System]", "[Terminal]", "[Shells]", "[Agent hooks]", "[AI providers]", "[Paths]", "[GitHub CLI]"]
    {
        assert!(text.lines().any(|l| l == section), "missing {section}:\n{text}");
    }
    assert!(text.lines().any(|l| l == format!("version: {}", env!("CARGO_PKG_VERSION"))), "{text}");
    assert!(text.contains("system integrations: skipped (NOBLE_NO_SYSTEM_INTEGRATIONS is set)"), "{text}");
    assert!(text.contains("gh auth: skipped"), "{text}");
    assert!(!home.join("config.toml").exists(), "the report must not create the config file");
}

/// `kill` (SIGTERM) and a closing terminal window (SIGHUP) run the normal shutdown path, which saves the
/// open tabs (`termination.rs`). Unix only: Windows' console close event cannot be sent to another
/// process from a test (`GenerateConsoleCtrlEvent` only sends Ctrl+C / Ctrl+Break); there the same
/// shutdown path runs from the console handler and the session-end window.
#[test]
fn termination_signals_save_the_session() {
    if cfg!(windows) {
        return;
    }
    for signal in ["TERM", "HUP"] {
        let home = Home::new(&format!("noble-e2e-sig{signal}"));
        let mut h = Harness::start(&home, 34, 120);
        h.wait_for("WELCOME TO NOBLE", 20);
        h.send(b"\x1b");
        h.wait_for("Projects", 20);
        h.new_terminal();
        let pid = h.child.process_id().expect("pid");
        let ok = std::process::Command::new("kill").arg(format!("-{signal}")).arg(pid.to_string()).status().unwrap();
        assert!(ok.success(), "kill -{signal}");
        assert!(h.wait_exit(15), "SIG{signal}: noble did not exit");
        // The one tab opened above is in the saved session (parsed, not matched as text).
        let saved = noble::store::load_session(&home.join("session.json"))
            .unwrap_or_else(|| panic!("SIG{signal}: no session file was saved"));
        assert_eq!(saved.tabs.len(), 1, "SIG{signal}: the open tab is not in the session: {:?}", saved.tabs);
        let single = matches!(saved.tabs[0].tab.layout, noble::term::layout::SavedNode::Leaf { .. });
        assert!(single, "SIG{signal}: the tab is not one pane as it was opened: {:?}", saved.tabs[0].tab.layout);
        drop(h);
    }
}

/// A window that is killed with SIGKILL (no shutdown, no save) leaves its split tab in the session file and
/// its lock behind; the next launch restores the tab and releases the lock. Unix only: `kill -KILL` is how a
/// test kills without a shutdown here. Windows has no such signal, and the same recovery (a crashed window and
/// a stale lock) is checked in the render tests on every platform.
#[test]
fn a_killed_window_is_restored_on_the_next_launch() {
    if cfg!(windows) {
        return;
    }
    let home = Home::new("noble-e2e-kill");
    let session = home.join("session.json");
    let lock = home.join("session.json.lock");

    let mut h = Harness::start(&home, 34, 120);
    h.wait_for("WELCOME TO NOBLE", 20);
    h.send(b"\x1b");
    h.wait_for("Projects", 20);
    h.new_terminal();
    h.wait_shell_ready(20);
    h.split_right();
    h.wait_for("⤢", 10);
    // The split is autosaved a couple of seconds after it happens; the kill must come after that.
    let pid = h.child.process_id().expect("pid");
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let text = std::fs::read_to_string(&session).unwrap_or_default();
        if text.contains("\"split\"") && text.contains(&format!("\"{pid}-")) {
            break;
        }
        assert!(Instant::now() < deadline, "the split was never autosaved: {text}");
        std::thread::sleep(Duration::from_millis(100));
    }

    let killed = std::process::Command::new("kill").arg("-KILL").arg(pid.to_string()).status().unwrap();
    assert!(killed.success(), "kill -KILL");
    assert!(h.wait_exit(15), "noble survived SIGKILL");
    drop(h);
    // The dead window's lock, as a crash in the middle of a save would leave it.
    std::fs::write(&lock, format!("{pid}-1")).unwrap();

    let mut h = Harness::start(&home, 34, 120);
    let s = h.wait_for("2 terminals open", 25);
    save("killed-restored", &s);
    assert!(!s.contains("WELCOME TO NOBLE"), "welcome shown again:\n{s}");
    h.send(b"q");
    h.wait_for("QUIT NOBLE", 5);
    h.send(b"y");
    assert!(h.wait_exit(15), "noble did not exit after the restore");
    assert!(!lock.exists(), "the lock left by the killed window was not released");
    drop(h);
}

/// Settings → Key bindings in the real app: a new prefix key is written to `config.toml` under its table
/// (the rest of the file, its comments included, stays), the old key stops working at once, and the
/// editor's "saved" confirmation shows.
#[test]
fn key_bindings_are_saved_to_the_config() {
    let home = Home::new("noble-e2e-keys");

    let h = Harness::start(&home, 34, 120);
    h.wait_for("WELCOME TO NOBLE", 20);
    h.send(b"\x1b");
    let deadline = Instant::now() + Duration::from_secs(5);
    while h.screen().contains("WELCOME TO NOBLE") {
        assert!(Instant::now() < deadline, "welcome did not close");
        std::thread::sleep(Duration::from_millis(100));
    }
    let type_text = |text: &str| {
        for c in text.chars() {
            h.send(c.to_string().as_bytes());
        }
    };
    // ctrl+a S opens Settings; "/" filters its rows to Key bindings; ⏎ selects it and opens the editor.
    h.send(b"\x01S");
    h.send(b"/");
    type_text("key bindings");
    h.send(b"\r");
    h.send(b"\r");
    h.wait_for("KEY BINDINGS", 10);
    // The same filter idea picks Split Pane Right; ⏎ waits for its prefix key, and "%" is taken.
    h.send(b"/");
    type_text("split pane right");
    h.send(b"\r");
    h.send(b"\r");
    h.send(b"%");
    h.wait_for("saved · ctrl+a % is Split Pane Right", 10);

    let config = std::fs::read_to_string(home.join("config.toml")).unwrap();
    assert!(config.contains("\"%\" = \"split_right\""), "{config}");
    assert!(config.contains("\"v\" = \"none\"") && config.contains("\"|\" = \"none\""), "{config}");
    assert!(config.contains("prefix = \"ctrl+a\""), "the rest of the file is kept: {config}");
    assert!(config.contains("# \"%\" = \"split_right\""), "the template's example comment is kept: {config}");

    // Back out: esc clears the filter, closes the editor, clears the settings filter, leaves Settings.
    for _ in 0..4 {
        h.send(b"\x1b");
    }
    // The old key is unbound now; the new one is what Split Pane Right answers to.
    h.send(b"\x01v");
    h.wait_for("ctrl+a v is not bound", 10);
    // The app goes first: while it runs it can still write to the folder.
    drop(h);
}

/// A long line printed in a terminal tab stays whole while the window is made narrow and wide again: the real binary
/// in a real pseudo-terminal, resized from outside. The line is read from the rows it occupies, glued together.
#[test]
fn a_long_line_stays_whole_when_the_window_is_resized() {
    let home = Home::new("noble-e2e-resize");
    let h = Harness::start(&home, 34, 120);
    h.wait_for("WELCOME TO NOBLE", 20);
    h.send(b"\x1b");
    h.wait_for("Projects", 20);
    h.new_terminal();
    h.wait_shell_ready(20);
    // The typed line spells the end as `$((6*7))`, so only the output holds the whole line (like READY_COMMAND).
    let digits = "0123456789".repeat(20);
    let line = format!("ELONG{digits}42");
    h.send(format!("echo ELONG{digits}$((6*7))\r").as_bytes());
    // The rows the line occupies, glued: from the row that starts it for as long as the line is.
    let glued = |screen: &str| -> String {
        let rows: Vec<&str> = screen.lines().collect();
        let Some(first) = rows.iter().position(|r| r.trim_end().starts_with("ELONG")) else { return String::new() };
        let mut text = String::new();
        for row in &rows[first..] {
            text.push_str(row.trim_end());
            if text.len() >= line.len() {
                break;
            }
        }
        text
    };
    let wait_whole = |what: &str| {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let s = h.screen();
            if glued(&s) == line {
                save(&format!("resize-{what}"), &s);
                return;
            }
            assert!(Instant::now() < deadline, "{what}: the line is not whole:\n{s}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    wait_whole("120x34");
    for (rows, cols) in [(34u16, 70u16), (30, 45), (40, 160), (34, 120)] {
        h.resize(rows, cols);
        wait_whole(&format!("{cols}x{rows}"));
    }
    h.send(b"\x01");
    h.send(b"q");
    h.wait_for("QUIT NOBLE", 5);
    h.send(b"y");
}

/// Unix: NOBLE pushes the kitty flags at startup (`CSI > 5 u`: disambiguate escape codes, report alternate keys) and
/// pops them at exit (`CSI < 1 u`), and the pop comes before the alternate screen is left: the kitty stack is kept per
/// screen and NOBLE pushed on the alternate one. The harness answers the query as a terminal with the protocol does
/// (`CSI ? 0 u`), so crossterm reads the answer at once: the push follows the query within a second, where a wait out
/// of crossterm's two-second timeout would not.
#[test]
fn keyboard_flags_are_pushed_at_startup_and_popped_before_exit() {
    // Windows pushes nothing: the console API already reports Shift and Ctrl with Enter.
    if cfg!(windows) {
        return;
    }
    let home = Home::new("noble-e2e-kitty");
    let mut h = Harness::start(&home, 34, 120);
    h.wait_raw(b"\x1b[>5u", 20);
    let asked = h.arrived(b"\x1b[?u").expect("the flags were not queried");
    let pushed = h.arrived(b"\x1b[>5u").expect("the flags were not pushed");
    let gap = pushed.duration_since(asked);
    assert!(gap < Duration::from_secs(1), "the push came {gap:?} after the query: startup waited for the answer");
    h.wait_for("WELCOME TO NOBLE", 20);
    h.send(b"\x1b");
    h.wait_for("Projects", 20);
    // No pane is open, so q quits without the confirmation window (`request_quit`).
    h.send(b"q");
    assert!(h.wait_exit(15), "noble did not exit");
    let leave = h.wait_raw(b"\x1b[?1049l", 5);
    let popped = h.wait_raw(b"\x1b[<1u", 5);
    assert!(popped < leave, "the flags were popped after the alternate screen was left");
    let raw = h.raw.lock().unwrap();
    assert_eq!(raw.windows(5).filter(|w| *w == b"\x1b[<1u").count(), 1, "popped more than once");
    assert_eq!(raw.windows(5).filter(|w| *w == b"\x1b[>5u").count(), 1, "pushed more than once");
}

/// Unix: Shift+Enter reaches a shell pane as the bytes that pane asked for. The outer terminal sends the kitty form
/// (`CSI 13 ; 2 u`, once NOBLE has pushed its flag); a shell that pushed nothing gets the plain carriage return, and a
/// shell that pushed `CSI > 1 u` gets the seven bytes of the CSI u form. The shell reads the bytes back with `od`.
/// On Windows the console reports the key as a key record: `win32_input_keys_reach_a_console_reader` covers it.
#[test]
fn shift_enter_reaches_a_shell_pane_as_its_bytes() {
    if cfg!(windows) {
        return;
    }
    let home = Home::new("noble-e2e-shift-enter");
    // The test types POSIX shell syntax, so the pane runs `sh` whatever the runner's default shell is (fish has no
    // `$((...))`). The config is written before NOBLE starts, so it is read instead of the template.
    std::fs::write(home.join("config.toml"), "[terminal]\nshell = \"sh\"\n").unwrap();
    let h = Harness::start(&home, 34, 120);
    h.wait_for("WELCOME TO NOBLE", 20);
    h.send(b"\x1b");
    h.wait_for("Projects", 20);
    h.new_terminal();
    h.wait_shell_ready(20);
    // Raw mode is on before the marker prints, so `od` gets the key's bytes as they come. The last `stty sane` prints
    // a marker of its own: the next step waits for it, so the shell has left raw mode before the second command.
    h.send(
        b"stty raw -echo; printf 'A-%s\\r\\n' $((6*7)); echo \"SHIFT=$(od -An -tx1 -N1 | tr -d ' \\n')\"; stty sane; echo \"after-$((6*7))\"\r",
    );
    h.wait_for("A-42", 20);
    h.send(b"\x1b[13;2u");
    h.wait_for("SHIFT=0d", 10);
    h.wait_for("after-42", 10);
    // The same read after the shell pushed the flag: the CSI u form, `ESC [ 1 3 ; 2 u`.
    h.send(b"printf '\\033[>1u'; stty raw -echo; printf 'B-%s\\r\\n' $((6*7)); echo \"SHIFT=$(od -An -tx1 -N7 | tr -d ' \\n')\"; printf '\\033[<1u'; stty sane\r");
    h.wait_for("B-42", 20);
    h.send(b"\x1b[13;2u");
    h.wait_for("SHIFT=1b5b31333b3275", 10);
}
