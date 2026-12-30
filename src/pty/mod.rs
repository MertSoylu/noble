//! Vendored copy of the `portable-pty` crate: version 0.9.0 with the changes made upstream since (wezterm's commit
//! e68a8ec27727fbbda15e07f0a0737cd5e16481f6, `pty` folder, <https://github.com/wezterm/wezterm>), (c) 2018-present
//! Wez Furlong, MIT license (see `LICENSE.md` in this folder). The crate has not been released since 0.9.0 (February
//! 2025). The commit has nix 0.29 (0.9.0 pins nix 0.28, which Rust reports as future-incompatible), windows-sys
//! instead of winapi, and the fix for the inverted `TerminateProcess` check (wezterm#7709). It is part of NOBLE so
//! the PTY layer can be changed here (see `CLAUDE.md`, "Vendored portable-pty"). Deliberate differences from the
//! commit:
//!
//! - Removed: the serial port support (`serial.rs`, serial2), the `serde_support` feature, the examples, and the
//!   `bitflags` dependency (declared upstream, not used by the code). NOBLE does not use them.
//! - `filedescriptor` is the submodule [`filedescriptor`] (a separate crate upstream); its error type is written out
//!   instead of derived with thiserror 2.
//! - `lazy_static` is `std::sync::LazyLock`. `shared_library` is `LoadLibraryExW` and `GetProcAddress` in
//!   `win/pseudocon.rs`, and the DLL search is limited to the folder of the executable and System32 (the default
//!   search also used the current folder and PATH; see there). `winreg` is windows-sys registry calls in
//!   `cmdbuilder.rs`, with the same reads, order and skipping.
//! - `nix` is 0.32.0 (the commit: 0.29); `access` and `tcgetattr` are the same calls.
//! - The ConPTY function pointers are `extern "system"` where `shared_library` used `extern "C"` (identical on x64
//!   and arm64, the Windows convention elsewhere).
//! - Edition 2024 and clippy: explicit `unsafe` blocks inside `unsafe fn`, a `Send` wrapper captured as a whole, a
//!   zeroed buffer in `ProcThreadAttributeList`, `ptr::eq` and `.cast()` for pointer casts. `HPCON` keeps the SDK
//!   name (`clippy::upper_case_acronyms` is allowed on that alias).
//! - The unit test `test_env` compares `CARGO_PKG_AUTHORS` with NOBLE's authors; the doc examples name
//!   `noble::pty`, and the pty example adds the `Write` import it needs.
//!
//! This crate provides a cross platform API for working with the
//! pseudo terminal (pty) interfaces provided by the system.
//! Unlike other crates in this space, this crate provides a set
//! of traits that allow selecting from different implementations
//! at runtime.
//! This crate is part of [wezterm](https://github.com/wezterm/wezterm).
//!
//! ```no_run
//! use noble::pty::{CommandBuilder, PtySize, native_pty_system, PtySystem};
//! use anyhow::Error;
//! use std::io::Write;
//!
//! // Use the native pty implementation for the system
//! let pty_system = native_pty_system();
//!
//! // Create a new pty
//! let mut pair = pty_system.openpty(PtySize {
//!     rows: 24,
//!     cols: 80,
//!     // Not all systems support pixel_width, pixel_height,
//!     // but it is good practice to set it to something
//!     // that matches the size of the selected font.  That
//!     // is more complex than can be shown here in this
//!     // brief example though!
//!     pixel_width: 0,
//!     pixel_height: 0,
//! })?;
//!
//! // Spawn a shell into the pty
//! let cmd = CommandBuilder::new("bash");
//! let child = pair.slave.spawn_command(cmd)?;
//!
//! // Read and parse output from the pty with reader
//! let mut reader = pair.master.try_clone_reader()?;
//!
//! // Send data to the pty by writing to the master
//! writeln!(pair.master.take_writer()?, "ls -l\r\n")?;
//! # Ok::<(), Error>(())
//! ```
//!
use anyhow::Error;
use downcast_rs::{Downcast, impl_downcast};
use std::io::Result as IoResult;
#[cfg(windows)]
use std::os::windows::prelude::{AsRawHandle, RawHandle};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::TerminateProcess;

pub mod cmdbuilder;
pub use cmdbuilder::CommandBuilder;

pub mod filedescriptor;

#[cfg(unix)]
pub mod unix;
#[cfg(windows)]
pub mod win;

/// Represents the size of the visible display area in the pty
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PtySize {
    /// The number of lines of text
    pub rows: u16,
    /// The number of columns of text
    pub cols: u16,
    /// The width of a cell in pixels.  Note that some systems never
    /// fill this value and ignore it.
    pub pixel_width: u16,
    /// The height of a cell in pixels.  Note that some systems never
    /// fill this value and ignore it.
    pub pixel_height: u16,
}

impl Default for PtySize {
    fn default() -> Self {
        PtySize { rows: 24, cols: 80, pixel_width: 0, pixel_height: 0 }
    }
}

/// Represents the master/control end of the pty
pub trait MasterPty: Downcast + Send {
    /// Inform the kernel and thus the child process that the window resized.
    /// It will update the winsize information maintained by the kernel,
    /// and generate a signal for the child to notice and update its state.
    fn resize(&self, size: PtySize) -> Result<(), Error>;
    /// Retrieves the size of the pty as known by the kernel
    fn get_size(&self) -> Result<PtySize, Error>;
    /// Obtain a readable handle; output from the slave(s) is readable
    /// via this stream.
    fn try_clone_reader(&self) -> Result<Box<dyn std::io::Read + Send>, Error>;
    /// Obtain a writable handle; writing to it will send data to the
    /// slave end.
    /// Dropping the writer will send EOF to the slave end.
    /// It is invalid to take the writer more than once.
    fn take_writer(&self) -> Result<Box<dyn std::io::Write + Send>, Error>;

    /// If applicable to the type of the tty, return the local process id
    /// of the process group or session leader
    #[cfg(unix)]
    fn process_group_leader(&self) -> Option<libc::pid_t>;

    /// If get_termios() and process_group_leader() are both implemented and
    /// return Some, then as_raw_fd() should return the same underlying fd
    /// associated with the stream. This is to enable applications that
    /// "know things" to query similar information for themselves.
    #[cfg(unix)]
    fn as_raw_fd(&self) -> Option<unix::RawFd>;

    #[cfg(unix)]
    fn tty_name(&self) -> Option<std::path::PathBuf>;

    /// If applicable to the type of the tty, return the termios
    /// associated with the stream
    #[cfg(unix)]
    fn get_termios(&self) -> Option<nix::sys::termios::Termios> {
        None
    }
}
impl_downcast!(MasterPty);

/// Represents a child process spawned into the pty.
/// This handle can be used to wait for or terminate that child process.
pub trait Child: std::fmt::Debug + ChildKiller + Downcast + Send {
    /// Poll the child to see if it has completed.
    /// Does not block.
    /// Returns None if the child has not yet terminated,
    /// else returns its exit status.
    fn try_wait(&mut self) -> IoResult<Option<ExitStatus>>;
    /// Blocks execution until the child process has completed,
    /// yielding its exit status.
    fn wait(&mut self) -> IoResult<ExitStatus>;
    /// Returns the process identifier of the child process,
    /// if applicable
    fn process_id(&self) -> Option<u32>;
    /// Returns the process handle of the child process, if applicable.
    /// Only available on Windows.
    #[cfg(windows)]
    fn as_raw_handle(&self) -> Option<std::os::windows::io::RawHandle>;
}
impl_downcast!(Child);

/// Represents the ability to signal a Child to terminate
pub trait ChildKiller: std::fmt::Debug + Downcast + Send {
    /// Terminate the child process
    fn kill(&mut self) -> IoResult<()>;

    /// Clone an object that can be split out from the Child in order
    /// to send it signals independently from a thread that may be
    /// blocked in `.wait`.
    fn clone_killer(&self) -> Box<dyn ChildKiller + Send + Sync>;
}
impl_downcast!(ChildKiller);

/// Represents the slave side of a pty.
/// Can be used to spawn processes into the pty.
pub trait SlavePty {
    /// Spawns the command specified by the provided CommandBuilder
    fn spawn_command(&self, cmd: CommandBuilder) -> Result<Box<dyn Child + Send + Sync>, Error>;
}

/// Represents the exit status of a child process.
#[derive(Debug, Clone)]
pub struct ExitStatus {
    code: u32,
    signal: Option<String>,
}

impl ExitStatus {
    /// Construct an ExitStatus from a process return code
    pub fn with_exit_code(code: u32) -> Self {
        Self { code, signal: None }
    }

    /// Construct an ExitStatus from a signal name
    pub fn with_signal(signal: &str) -> Self {
        Self { code: 1, signal: Some(signal.to_string()) }
    }

    /// Returns true if the status indicates successful completion
    pub fn success(&self) -> bool {
        match self.signal {
            None => self.code == 0,
            Some(_) => false,
        }
    }

    /// Returns the exit code that this ExitStatus was constructed with
    pub fn exit_code(&self) -> u32 {
        self.code
    }

    /// Returns the signal if present that this ExitStatus was constructed with
    pub fn signal(&self) -> Option<&str> {
        self.signal.as_deref()
    }
}

impl From<std::process::ExitStatus> for ExitStatus {
    fn from(status: std::process::ExitStatus) -> ExitStatus {
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;

            if let Some(signal) = status.signal() {
                let signame = unsafe { libc::strsignal(signal) };
                let signal = if signame.is_null() {
                    format!("Signal {}", signal)
                } else {
                    let signame = unsafe { std::ffi::CStr::from_ptr(signame) };
                    signame.to_string_lossy().to_string()
                };

                return ExitStatus { code: status.code().map(|c| c as u32).unwrap_or(1), signal: Some(signal) };
            }
        }

        let code = status.code().map(|c| c as u32).unwrap_or_else(|| if status.success() { 0 } else { 1 });

        ExitStatus { code, signal: None }
    }
}

impl std::fmt::Display for ExitStatus {
    fn fmt(&self, fmt: &mut std::fmt::Formatter) -> std::fmt::Result {
        if self.success() {
            write!(fmt, "Success")
        } else {
            match &self.signal {
                Some(sig) => write!(fmt, "Terminated by {}", sig),
                None => write!(fmt, "Exited with code {}", self.code),
            }
        }
    }
}

pub struct PtyPair {
    // slave is listed first so that it is dropped first.
    // The drop order is stable and specified by rust rfc 1857
    pub slave: Box<dyn SlavePty + Send>,
    pub master: Box<dyn MasterPty + Send>,
}

/// The `PtySystem` trait allows an application to work with multiple
/// possible Pty implementations at runtime.  This is important on
/// Windows systems which have a variety of implementations.
pub trait PtySystem: Downcast {
    /// Create a new Pty instance with the window size set to the specified
    /// dimensions.  Returns a (master, slave) Pty pair.  The master side
    /// is used to drive the slave side.
    fn openpty(&self, size: PtySize) -> anyhow::Result<PtyPair>;
}
impl_downcast!(PtySystem);

impl Child for std::process::Child {
    fn try_wait(&mut self) -> IoResult<Option<ExitStatus>> {
        std::process::Child::try_wait(self).map(|s| s.map(Into::into))
    }

    fn wait(&mut self) -> IoResult<ExitStatus> {
        std::process::Child::wait(self).map(Into::into)
    }

    fn process_id(&self) -> Option<u32> {
        Some(self.id())
    }

    #[cfg(windows)]
    fn as_raw_handle(&self) -> Option<std::os::windows::io::RawHandle> {
        Some(std::os::windows::io::AsRawHandle::as_raw_handle(self))
    }
}

#[derive(Debug)]
struct ProcessSignaller {
    pid: Option<u32>,

    #[cfg(windows)]
    handle: Option<filedescriptor::OwnedHandle>,
}

#[cfg(windows)]
impl ChildKiller for ProcessSignaller {
    fn kill(&mut self) -> IoResult<()> {
        if let Some(handle) = &self.handle {
            unsafe {
                if TerminateProcess(handle.as_raw_handle(), 127) == 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
        }
        Ok(())
    }
    fn clone_killer(&self) -> Box<dyn ChildKiller + Send + Sync> {
        Box::new(Self { pid: self.pid, handle: self.handle.as_ref().and_then(|h| h.try_clone().ok()) })
    }
}

#[cfg(unix)]
impl ChildKiller for ProcessSignaller {
    fn kill(&mut self) -> IoResult<()> {
        if let Some(pid) = self.pid {
            let result = unsafe { libc::kill(pid as i32, libc::SIGHUP) };
            if result != 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
        Ok(())
    }

    fn clone_killer(&self) -> Box<dyn ChildKiller + Send + Sync> {
        Box::new(Self { pid: self.pid })
    }
}

impl ChildKiller for std::process::Child {
    fn kill(&mut self) -> IoResult<()> {
        #[cfg(unix)]
        {
            // On unix, we send the SIGHUP signal instead of trying to kill
            // the process. The default behavior of a process receiving this
            // signal is to be killed unless it configured a signal handler.
            let result = unsafe { libc::kill(self.id() as i32, libc::SIGHUP) };
            if result != 0 {
                return Err(std::io::Error::last_os_error());
            }

            // We successfully delivered SIGHUP, but the semantics of Child::kill
            // are that on success the process is dead or shortly about to
            // terminate.  Since SIGUP doesn't guarantee termination, we
            // give the process a bit of a grace period to shutdown or do whatever
            // it is doing in its signal handler befre we proceed with the
            // full on kill.
            for attempt in 0..5 {
                if attempt > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }

                if let Ok(Some(_)) = self.try_wait() {
                    // It completed, so report success!
                    return Ok(());
                }
            }

            // it's still alive after a grace period, so proceed with a kill
        }

        std::process::Child::kill(self)
    }

    #[cfg(windows)]
    fn clone_killer(&self) -> Box<dyn ChildKiller + Send + Sync> {
        struct RawDup(RawHandle);
        impl AsRawHandle for RawDup {
            fn as_raw_handle(&self) -> RawHandle {
                self.0
            }
        }

        Box::new(ProcessSignaller {
            pid: self.process_id(),
            handle: Child::as_raw_handle(self)
                .as_ref()
                .and_then(|h| filedescriptor::OwnedHandle::dup(&RawDup(*h)).ok()),
        })
    }

    #[cfg(unix)]
    fn clone_killer(&self) -> Box<dyn ChildKiller + Send + Sync> {
        Box::new(ProcessSignaller { pid: self.process_id() })
    }
}

type PaneProcess = Box<dyn Child + Send + Sync>;
#[cfg(unix)]
type PaneWait = (std::sync::Mutex<Option<PaneProcess>>, std::sync::Condvar);

/// The pane's close handle. Only it and its waiter can signal or reap the direct child on Unix.
pub(crate) struct PaneChild {
    closed: bool,
    #[cfg(unix)]
    child: std::sync::Arc<PaneWait>,
    #[cfg(windows)]
    killer: Box<dyn ChildKiller + Send + Sync>,
}

impl PaneChild {
    pub(crate) fn watch(
        child: PaneProcess,
        thread_name: String,
        on_exit: impl FnOnce(Option<ExitStatus>) + Send + 'static,
    ) -> IoResult<Self> {
        let thread = std::thread::Builder::new().name(thread_name);
        #[cfg(unix)]
        {
            let pid = child.process_id();
            let child = std::sync::Arc::new((std::sync::Mutex::new(Some(child)), std::sync::Condvar::new()));
            let mut control = Self { closed: false, child: child.clone() };
            let waiter = thread.spawn(move || {
                let status = wait_for_pane_child(pid, &child);
                on_exit(status);
            });
            if let Err(err) = waiter {
                control.closed = true;
                if let Some(mut child) = control.child.0.lock().unwrap_or_else(|e| e.into_inner()).take()
                    && child.kill().is_ok()
                {
                    let _ = child.wait();
                }
                return Err(err);
            }
            Ok(control)
        }
        #[cfg(windows)]
        {
            let mut child = child;
            let control = Self { closed: false, killer: child.clone_killer() };
            thread.spawn(move || {
                let status = child.wait().ok();
                on_exit(status);
            })?;
            Ok(control)
        }
    }

    pub(crate) fn close(&mut self) -> IoResult<()> {
        if std::mem::replace(&mut self.closed, true) {
            return Ok(());
        }
        // Unix: SIGHUP now, and SIGKILL after `HANGUP_GRACE` from a thread of its own, so the caller (the main
        // thread, when a pane closes) never waits for the shell. Windows: TerminateProcess, which does not wait either.
        #[cfg(unix)]
        {
            let pid = {
                let slot = self.child.0.lock().unwrap_or_else(|e| e.into_inner());
                let Some(pid) = slot.as_ref().and_then(|child| child.process_id()) else { return Ok(()) };
                // SAFETY: the sole reaper needs this lock; the direct child's PID remains reserved.
                if unsafe { libc::kill(pid as libc::pid_t, libc::SIGHUP) } != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                pid
            };
            let child = self.child.clone();
            let thread = std::thread::Builder::new().name("pty-close".into());
            match thread.spawn(move || {
                let _ = kill_after_grace(pid, &child);
            }) {
                Ok(handle) => {
                    let mut closing = CLOSING.lock().unwrap_or_else(|e| e.into_inner());
                    closing.retain(|handle| !handle.is_finished());
                    closing.push(handle);
                    Ok(())
                }
                // No thread to spare: wait here, as the child must not outlive its pane.
                Err(_) => kill_after_grace(pid, &self.child),
            }
        }
        #[cfg(windows)]
        self.killer.kill()
    }
}

/// How long a pane's shell has after SIGHUP before it gets SIGKILL (Unix).
#[cfg(unix)]
const HANGUP_GRACE: std::time::Duration = std::time::Duration::from_millis(200);

/// The `pty-close` threads still waiting to escalate a closed pane's SIGHUP (Unix).
#[cfg(unix)]
static CLOSING: std::sync::Mutex<Vec<std::thread::JoinHandle<()>>> = std::sync::Mutex::new(Vec::new());

/// SIGKILL for a closed pane's child that is still running `HANGUP_GRACE` after its SIGHUP.
#[cfg(unix)]
fn kill_after_grace(pid: u32, child: &PaneWait) -> IoResult<()> {
    let (mutex, done) = child;
    let slot = mutex.lock().unwrap_or_else(|e| e.into_inner());
    let (slot, _) =
        done.wait_timeout_while(slot, HANGUP_GRACE, |child| child.is_some()).unwrap_or_else(|e| e.into_inner());
    // SAFETY: the lock is held and the waiter has not reaped this child, so the PID is still ours.
    if slot.is_some() && unsafe { libc::kill(pid as libc::pid_t, libc::SIGKILL) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Waits for the closed panes' children to be ended, at most about `HANGUP_GRACE` in all since the closes run side by
/// side. Called at shutdown, after the panes are dropped, so a shell that ignores SIGHUP does not outlive NOBLE.
/// Windows: nothing waits, `close` already called TerminateProcess.
pub fn finish_closing() {
    #[cfg(unix)]
    {
        let pending = std::mem::take(&mut *CLOSING.lock().unwrap_or_else(|e| e.into_inner()));
        for handle in pending {
            let _ = handle.join();
        }
    }
}

impl Drop for PaneChild {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

#[cfg(unix)]
fn wait_for_pane_child(pid: Option<u32>, child: &PaneWait) -> Option<ExitStatus> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    if let Some(pid) = pid {
        // Wait without reaping. Only the mutex-protected try_wait below can free the PID.
        loop {
            let mut info = std::mem::MaybeUninit::<libc::siginfo_t>::uninit();
            // SAFETY: pid is our child and info points to space for waitid's output.
            let res = unsafe {
                libc::waitid(libc::P_PID, pid as libc::id_t, info.as_mut_ptr(), libc::WEXITED | libc::WNOWAIT)
            };
            if res == 0 || std::io::Error::last_os_error().kind() != std::io::ErrorKind::Interrupted {
                break;
            }
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let _ = pid;
    loop {
        {
            let mut slot = child.0.lock().unwrap_or_else(|e| e.into_inner());
            match slot.as_mut().map(|child| child.try_wait()) {
                Some(Ok(None)) => {}
                Some(Err(err)) if err.kind() == std::io::ErrorKind::Interrupted => {}
                other => {
                    *slot = None;
                    child.1.notify_all();
                    return match other {
                        Some(Ok(Some(status))) => Some(status),
                        _ => None,
                    };
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

#[cfg(all(test, unix))]
#[test]
fn closing_pane_terminates_child_that_ignores_hangup() {
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    use std::time::Duration;
    let mut child = Command::new("/bin/sh")
        .args(["-c", "trap '' HUP; printf 'ready\\n'; read line"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("start a shell");
    let mut ready = String::new();
    BufReader::new(child.stdout.take().unwrap()).read_line(&mut ready).unwrap();
    assert_eq!(ready, "ready\n");
    let (tx, rx) = std::sync::mpsc::channel();
    let control = PaneChild::watch(Box::new(child), "test-pane-wait".into(), move |_| tx.send(()).unwrap()).unwrap();
    assert!(matches!(rx.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)));
    let start = std::time::Instant::now();
    drop(control);
    // The close does not wait for the shell (the main thread closes panes); SIGKILL follows on its own thread.
    assert!(start.elapsed() < HANGUP_GRACE / 2, "closing waited {:?}", start.elapsed());
    finish_closing();
    rx.recv_timeout(Duration::from_secs(3)).expect("the stubborn shell was reaped");
}

pub fn native_pty_system() -> Box<dyn PtySystem + Send> {
    Box::new(NativePtySystem::default())
}

#[cfg(unix)]
pub type NativePtySystem = unix::UnixPtySystem;
#[cfg(windows)]
pub type NativePtySystem = win::conpty::ConPtySystem;
