//! Links in terminal output: URLs and paths like `file.rs:42:7`.
//! Opened with ctrl+click; while ctrl is held the link under the mouse is underlined.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Url(String),
    File { path: PathBuf, line: Option<u32>, col: Option<u32> },
}

/// The "word" at column `col` of a line: the text between delimiters and the
/// column span it covers (exclusive end).
pub fn token_at(line: &str, col: u16) -> Option<(String, u16, u16)> {
    // One entry per terminal cell: first character, start column, width and byte range in `line`.
    // Wide characters take two columns; zero-width characters (combining marks) belong to the
    // previous cell, as in the terminal grid.
    struct Cell {
        ch: char,
        x: u16,
        w: u16,
        bytes: std::ops::Range<usize>,
    }
    let mut cells: Vec<Cell> = Vec::new();
    let mut x = 0u16;
    for (i, ch) in line.char_indices() {
        let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0) as u16;
        if w == 0 {
            if let Some(last) = cells.last_mut() {
                last.bytes.end = i + ch.len_utf8();
            }
            continue;
        }
        cells.push(Cell { ch, x, w, bytes: i..i + ch.len_utf8() });
        x += w;
    }
    let idx = cells.iter().position(|c| col >= c.x && col < c.x + c.w)?;
    let is_delim = |c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '`' | '<' | '>' | '|' | '│' | '{' | '}');
    if is_delim(cells[idx].ch) {
        return None;
    }
    let mut start = idx;
    while start > 0 && !is_delim(cells[start - 1].ch) {
        start -= 1;
    }
    let mut end = idx + 1;
    while end < cells.len() && !is_delim(cells[end].ch) {
        end += 1;
    }
    let text = |start: usize, end: usize| &line[cells[start].bytes.start..cells[end - 1].bytes.end];
    // A URL glued to other text (`[docs](https://…)`, `url=https://…`) starts at its scheme.
    let lower = text(start, end).to_ascii_lowercase();
    if let Some(off) = ["https://", "http://", "file://"].iter().filter_map(|s| lower.find(s)).min() {
        let at =
            start + cells[start..end].iter().take_while(|c| c.bytes.start - cells[start].bytes.start < off).count();
        let lead = cells[start..at].iter().all(|c| matches!(c.ch, '(' | '['));
        if !lead {
            if idx >= at { start = at } else { end = at }
        }
    }
    // Opening brackets around the link, then end-of-sentence punctuation and unmatched
    // closing brackets, are not part of it; balanced ones inside (`…/Foo_(bar)`) are.
    while start < end && matches!(cells[start].ch, '(' | '[') {
        start += 1;
    }
    while end > start {
        let t = text(start, end);
        let last = cells[end - 1].ch;
        let unbalanced = |open: char, close: char| last == close && t.matches(open).count() < t.matches(close).count();
        // `*` and `~` close Markdown emphasis and strikethrough (`**url**`, `~~url~~`); `_` stays (legal in URLs).
        if matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | '(' | '[' | '*' | '~')
            || unbalanced('(', ')')
            || unbalanced('[', ']')
        {
            end -= 1;
        } else {
            break;
        }
    }
    if start >= end {
        return None;
    }
    let (c0, c1) = (cells[start].x, cells[end - 1].x + cells[end - 1].w);
    (col >= c0 && col < c1).then(|| (text(start, end).to_string(), c0, c1))
}

/// Decides whether text is a link; paths are resolved against `cwd` and are
/// only accepted when they actually exist.
pub fn classify(token: &str, cwd: &Path) -> Option<Link> {
    let lower = token.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        let rest = &token[lower.find("://").unwrap_or(0) + 3..];
        return (!rest.is_empty()).then(|| Link::Url(token.to_string()));
    }
    if let Some(rest) = lower.strip_prefix("file://") {
        let path = crate::term::pane::parse_cwd_url(&format!("file://{}", &token[token.len() - rest.len()..]));
        return classify(&path, cwd);
    }
    // Strip the trailing ":line", ":line:col" or "(line,col)" suffixes.
    let (mut path_part, mut nums) = (token, Vec::new());
    for _ in 0..2 {
        match path_part.rsplit_once(':') {
            Some((head, n)) if !n.is_empty() && n.len() <= 7 && n.bytes().all(|b| b.is_ascii_digit()) => {
                nums.insert(0, n.parse::<u32>().ok()?);
                path_part = head;
            }
            _ => break,
        }
    }
    if nums.is_empty()
        && let Some(open) = path_part.rfind('(')
        && path_part.ends_with(')')
    {
        let inner = &path_part[open + 1..path_part.len() - 1];
        let parsed: Vec<u32> = inner.split(',').filter_map(|n| n.trim().parse().ok()).collect();
        if !parsed.is_empty() && parsed.len() <= 2 {
            nums = parsed;
            path_part = &path_part[..open];
        }
    }
    if path_part.is_empty() || path_part.len() > 400 {
        return None;
    }
    // A network path from the screen is never looked at: on Windows a check connects to that server and sends
    // the user's credentials (`osc::is_network_path`). The check is on the text after the `~` or `./` prefix,
    // because joining a rooted path onto a base replaces the base (`~\\\server` would escape the home folder).
    let (base, rest) = match path_part.strip_prefix("~/").or_else(|| path_part.strip_prefix("~\\")) {
        Some(rest) => (dirs::home_dir()?, rest),
        None => (cwd.to_path_buf(), path_part.trim_start_matches("./").trim_start_matches(".\\")),
    };
    if crate::term::osc::is_network_path(rest) {
        return None;
    }
    // `.//a.rs` is `a.rs` in the folder, not the rooted `/a.rs` (a join would replace the base). Only after the
    // network check above, which looked at the text with its separators still in place.
    let rest = if path_part.starts_with('.') { rest.trim_start_matches(['/', '\\']) } else { rest };
    // A pane opened in a network folder keeps it as its folder (`Pane::cwd`): a relative name joined onto it would
    // be looked at on the share. Only an absolute name, which replaces the base, is checked then.
    if crate::term::osc::is_network_path(&base.to_string_lossy()) && !Path::new(rest).is_absolute() {
        return None;
    }
    let candidate = base.join(rest);
    // Single-word texts ("make", "done") are links only if they are real files.
    let looks_like_path = path_part.contains(['/', '\\', '.']) || !nums.is_empty();
    if !looks_like_path || !candidate.exists() {
        return None;
    }
    Some(Link::File { path: candidate, line: nums.first().copied(), col: nums.get(1).copied() })
}

/// Editors that can open a file at a line, in the order they are tried: VS Code and its
/// forks take `-g path:line:col`, Zed takes `path:line:col` as it is.
const LINE_EDITORS: [(&str, bool); 4] = [("code", true), ("cursor", true), ("windsurf", true), ("zed", false)];

/// The first installed editor that can jump to a line, with its arguments for `target`
/// (`path:line:col`). `find` looks a program up (`util::which`; tests pass a fake).
fn line_editor(target: &str, find: impl Fn(&str) -> Option<PathBuf>) -> Option<(PathBuf, Vec<String>)> {
    LINE_EDITORS.iter().find_map(|&(name, goto)| {
        let program = find(name)?;
        let args = if goto { vec!["-g".to_string(), target.to_string()] } else { vec![target.to_string()] };
        Some((program, args))
    })
}

/// macOS: an editor installed by dragging it to Applications has its command-line tool
/// inside the app bundle, often without a PATH entry ("Install 'code' command" is a
/// separate step). Windows and Linux installers put the command on PATH.
fn app_bundle_cli(name: &str) -> Option<PathBuf> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let inner = match name {
        "code" => "Visual Studio Code.app/Contents/Resources/app/bin/code",
        "cursor" => "Cursor.app/Contents/Resources/app/bin/cursor",
        "windsurf" => "Windsurf.app/Contents/Resources/app/bin/windsurf",
        "zed" => "Zed.app/Contents/MacOS/cli",
        _ => return None,
    };
    let user_apps = dirs::home_dir().map(|h| h.join("Applications"));
    [Some(PathBuf::from("/Applications")), user_apps].into_iter().flatten().map(|d| d.join(inner)).find(|p| p.is_file())
}

/// Schemes a URL may have to be handed to the OS: web pages and mail. Anything else (custom protocol
/// handlers, `ms-*:`, `javascript:` …) is only copied, never opened.
pub fn is_openable_url(url: &str) -> bool {
    let Some((scheme, _)) = url.trim().split_once(':') else { return false };
    ["http", "https", "mailto"].iter().any(|s| scheme.eq_ignore_ascii_case(s))
}

/// Would handing `path` to the system opener run it as a program? A link's visible text may differ
/// from its target (OSC 8), so a click must never run code: such a path is copied instead.
/// Windows (`FileProtocolHandler`): `.exe`, scripts, installers, shortcuts. macOS (`open`): app bundles,
/// `.command`/`.tool`/`.terminal` scripts, installer packages, and any file with an execute bit (opened in
/// Terminal and run). Linux (`xdg-open`): `.desktop` launchers, AppImages, and files with an execute bit.
/// The list is by type: a type it does not name is opened as before (a rare type that runs code is a gap).
/// The extensions (lower-case) a file name could be run by. Windows reads a name differently from its text in two
/// ways, so both readings are checked: trailing dots and spaces are not part of the name (`evil.exe.` and
/// `evil.exe ` are `evil.exe`), and `evil.py::$DATA` is the stream `$DATA` of `evil.py`, so the name is also read
/// up to its first ':' (a file name has no drive prefix to skip). Every system refuses the extra readings too.
fn launch_extensions(path: &Path) -> Vec<String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let whole = name.trim_end_matches(['.', ' ']);
    let before_stream = name.split(':').next().unwrap_or_default().trim_end_matches(['.', ' ']);
    [whole, before_stream]
        .into_iter()
        .filter_map(|n| n.rsplit_once('.'))
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .collect()
}

pub fn is_launchable(path: &Path) -> bool {
    const PROGRAM_EXTS: &[&str] = &[
        // Windows
        "exe",
        "com",
        "bat",
        "cmd",
        "ps1",
        "psm1",
        "vbs",
        "vbe",
        "js",
        "jse",
        "wsf",
        "wsh",
        "msi",
        "msp",
        "msix",
        "appx",
        "scr",
        "pif",
        "lnk",
        "url",
        "hta",
        "cpl",
        "reg",
        "application",
        "appref-ms",
        "inf",
        "sct",
        "py",
        "pyw",
        "pyc",
        "pyz",
        "pyzw",
        "msc",
        "jnlp",
        "scf",
        "gadget",
        "ws",
        "wsc",
        "library-ms",
        "settingcontent-ms",
        "msu",
        "diagcab",
        "xbap",
        "appinstaller",
        "msixbundle",
        "appxbundle",
        "msh",
        "msh1",
        "msh2",
        "mshxml",
        // macOS
        "app",
        "command",
        "tool",
        "terminal",
        "pkg",
        "mpkg",
        "workflow",
        "scpt",
        "scptd",
        "applescript",
        "osax",
        "prefpane",
        "saver",
        "wdgt",
        "action",
        "dylib",
        "kext",
        // Linux (and anywhere)
        "desktop",
        "appimage",
        "flatpakref",
        "snap",
        "run",
        "sh",
        "bash",
        "zsh",
        "fish",
        "csh",
        "ksh",
        "jar",
        "bin",
        "deb",
        "rpm",
        "pl",
        "rb",
        "php",
        "lua",
        "tcl",
    ];
    if launch_extensions(path).iter().any(|ext| PROGRAM_EXTS.contains(&ext.as_str())) {
        return true;
    }
    // Unix: an executable file (a directory's execute bit only means it can be entered). Windows has no
    // execute bit; the extension list above is what decides there.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(path)
            && meta.is_file()
            && meta.permissions().mode() & 0o111 != 0
        {
            return true;
        }
    }
    false
}

/// Why a link was not opened.
#[derive(Debug, PartialEq)]
pub enum OpenError {
    /// The target is a program (`is_launchable`): not run from a click.
    Program,
    Failed(String),
}

/// Opens a link in an external app: URLs in the browser, `file:line` in the first editor
/// found that can jump to a line (VS Code, Cursor, Windsurf, Zed), other files with the
/// system's default application — unless that would run them (`is_launchable`).
pub fn open(link: &Link) -> Result<(), OpenError> {
    use std::process::Command;
    let spawn = |mut c: Command| crate::util::spawn_detached(&mut c).map_err(|e| OpenError::Failed(e.to_string()));
    let system = |target: &std::ffi::OsStr| {
        let mut c = if cfg!(windows) {
            // `start` interprets '&' inside a URL; rundll32 takes the text as it is.
            let mut c = Command::new("rundll32");
            c.arg("url.dll,FileProtocolHandler");
            c
        } else if cfg!(target_os = "macos") {
            Command::new("open")
        } else {
            Command::new("xdg-open")
        };
        c.arg(target);
        c
    };
    match link {
        Link::Url(url) if !is_openable_url(url) => Err(OpenError::Failed("this kind of link is not opened".into())),
        Link::Url(url) => spawn(system(std::ffi::OsStr::new(url))),
        Link::File { path, line, col } => {
            if path.is_file()
                && let Some(line) = line
            {
                let target = format!("{}:{}:{}", path.display(), line, col.unwrap_or(1));
                if let Some((program, args)) =
                    line_editor(&target, |n| crate::util::which(n).or_else(|| app_bundle_cli(n)))
                {
                    let mut c = crate::util::command_for(&program);
                    c.args(args);
                    return spawn(c);
                }
            }
            if is_launchable(path) {
                return Err(OpenError::Program);
            }
            spawn(system(path.as_os_str()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_are_never_opened_from_a_link() {
        for p in ["setup.command", "x.EXE", "run.bat", "Evil.app", "a.desktop", "tool.AppImage", "i.pkg", "s.ps1"] {
            assert!(is_launchable(Path::new(p)), "{p}");
        }
        // Scripts, consoles, shortcuts and installers Windows runs or connects for; a link must copy them.
        for p in [
            "x.py",
            "x.PYW",
            "x.pyc",
            "x.pyz",
            "x.msc",
            "x.jnlp",
            "x.scf",
            "x.gadget",
            "x.ws",
            "x.wsc",
            "x.library-ms",
            "x.settingcontent-ms",
            "x.msu",
            "x.diagcab",
            "x.xbap",
            "x.appinstaller",
            "x.msixbundle",
            "x.hta",
            "x.cpl",
            "x.url",
            "x.lnk",
            "x.appref-ms",
            "x.msi",
        ] {
            assert!(is_launchable(Path::new(p)), "{p}");
        }
        for p in ["README.md", "photo.png", "notes.txt", "src/main.rs"] {
            assert!(!is_launchable(Path::new(p)), "{p}");
        }
        // Windows drops trailing dots and spaces from a name and reads `name::$DATA` as the file `name`: each
        // spelling of a program is refused, whatever the case. The check reads the name text, so every system runs it.
        for p in [
            "evil.py.",
            "evil.exe ",
            "evil.exe. .",
            "evil.EXE   ",
            "evil.py::$DATA",
            "evil.py:stream",
            "evil.exe:Zone.Identifier",
            "a:b.ps1",
        ] {
            assert!(is_launchable(&Path::new("dir").join(p)), "{p}");
        }
        // The same spellings of a document are still opened: the reading does not refuse a text file.
        for p in ["notes.txt.", "readme.md ", "data::$DATA", "x.txt:stream"] {
            assert!(!is_launchable(&Path::new("dir").join(p)), "{p}");
        }
        // Unix: an executable file without an extension (`open` would run it in Terminal on macOS).
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let f = std::env::temp_dir().join(format!("noble-link-exec-{}", std::process::id()));
            std::fs::write(&f, "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(is_launchable(&f));
            let link = Link::File { path: f.clone(), line: None, col: None };
            assert_eq!(open(&link), Err(OpenError::Program));
            let _ = std::fs::remove_file(&f);
        }
    }

    /// A token that is a network path is refused before the file system is asked anything: on Windows an
    /// `exists` on `\\server\share\…` would send the user's credentials to that server. The file below
    /// exists, so only the network rule can turn each spelling down.
    #[test]
    fn network_paths_are_never_looked_at() {
        let dir = std::env::temp_dir().join(format!("noble-link-net-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.rs");
        std::fs::write(&file, "fn a() {}\n").unwrap();
        let plain = file.to_string_lossy().into_owned();
        let found = classify(&plain, &dir).is_some();
        let refused = [
            format!("//{plain}"),
            format!("\\\\{plain}"),
            format!("file:////{}", plain.trim_start_matches(['/', '\\'])),
            r"\\attacker\share\a.rs:3".to_string(),
            r"\\?\UNC\attacker\share\a.rs".to_string(),
            r"~\\\attacker\share\a.rs".to_string(),
            r".\\\attacker\share\a.rs".to_string(),
        ];
        let got: Vec<_> = refused.iter().filter_map(|t| classify(t, &dir).map(|_| t.clone())).collect();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(found, "the control path must be a link");
        assert!(got.is_empty(), "network paths became links: {got:?}");
    }

    #[test]
    fn only_web_and_mail_urls_are_openable() {
        for ok in ["http://a.b", "HTTPS://a.b/x?y=1", "mailto:me@x.y"] {
            assert!(is_openable_url(ok), "{ok}");
        }
        for bad in ["ms-msdt:/id x", "vscode://x", "javascript:alert(1)", "ssh://h", "file:///etc/passwd", "nope", ""] {
            assert!(!is_openable_url(bad), "{bad}");
        }
    }

    #[test]
    fn tokens_are_cut_at_delimiters() {
        let line = "see https://example.com/a_(b). and \"src/main.rs:12:4\", ok";
        let at = |col| token_at(line, col).map(|t| t.0);
        assert_eq!(at(6).as_deref(), Some("https://example.com/a_(b)"));
        assert_eq!(at(40).as_deref(), Some("src/main.rs:12:4"));
        assert_eq!(at(3), None);
        let (_, c0, c1) = token_at(line, 6).unwrap();
        assert_eq!((c0, c1), (4, 29));
        // Wide characters do not shift the column count.
        let wide = "日本 x.rs";
        assert_eq!(token_at(wide, 5).map(|t| (t.0, t.1)), Some(("x.rs".into(), 5)));
        assert_eq!(token_at("(see foo.rs)", 6).map(|t| t.0).as_deref(), Some("foo.rs"));
    }

    /// Every row: line, clicked column, expected token and its column span (None = no token).
    #[test]
    fn token_table() {
        /// Token text, first column, end column.
        type Span<'a> = (&'a str, u16, u16);
        #[rustfmt::skip]
        let rows: &[(&str, u16, Option<Span>)] = &[
            // Plain paths with a location suffix.
            ("src/main.rs:12:3", 2, Some(("src/main.rs:12:3", 0, 16))),
            ("--> src/main.rs:12:3", 6, Some(("src/main.rs:12:3", 4, 20))),
            ("src/main.rs:12:3: error", 2, Some(("src/main.rs:12:3", 0, 16))),
            ("/home/x/y.rs:12", 3, Some(("/home/x/y.rs:12", 0, 15))),
            (r"C:\x\y.rs:12:3", 4, Some((r"C:\x\y.rs:12:3", 0, 14))),
            ("file:12:3 x", 0, Some(("file:12:3", 0, 9))),
            ("file(12,5)", 1, Some(("file(12,5)", 0, 10))),
            ("Foo.cs(12,5): error CS1002", 2, Some(("Foo.cs(12,5)", 0, 12))),
            ("(see foo.rs:12)", 6, Some(("foo.rs:12", 5, 14))),
            // Trailing punctuation.
            ("open src/main.rs.", 6, Some(("src/main.rs", 5, 16))),
            ("a src/main.rs, b", 3, Some(("src/main.rs", 2, 13))),
            ("at src/main.rs:", 4, Some(("src/main.rs", 3, 14))),
            ("see https://x.dev/a).", 5, Some(("https://x.dev/a", 4, 19))),
            ("go https://x.dev/a!?", 5, Some(("https://x.dev/a", 3, 18))),
            ("see https://x.dev/a.", 19, None),
            // URLs in brackets; balanced parentheses inside the URL stay.
            ("(https://x.dev/a)", 3, Some(("https://x.dev/a", 1, 16))),
            ("[https://x.dev/a]", 3, Some(("https://x.dev/a", 1, 16))),
            ("see https://en.wikipedia.org/wiki/Foo_(bar) ok", 6, Some(("https://en.wikipedia.org/wiki/Foo_(bar)", 4, 43))),
            ("(https://en.wikipedia.org/wiki/Foo_(bar))", 3, Some(("https://en.wikipedia.org/wiki/Foo_(bar)", 1, 40))),
            ("(see https://x.dev/a_(b)), next", 7, Some(("https://x.dev/a_(b)", 5, 24))),
            ("[https://x.dev/a_(b)].", 3, Some(("https://x.dev/a_(b)", 1, 20))),
            ("(", 0, None),
            // Markdown links and URLs glued to other text.
            ("[docs](https://x.dev/a) now", 9, Some(("https://x.dev/a", 7, 22))),
            ("see [docs](https://x.dev/a_(b)).", 12, Some(("https://x.dev/a_(b)", 11, 30))),
            ("url=https://x.dev/a", 6, Some(("https://x.dev/a", 4, 19))),
            ("https://a.dev/?u=https://b.dev", 20, Some(("https://a.dev/?u=https://b.dev", 0, 30))),
            // file:// URIs.
            ("open file:///tmp/a%20b.rs now", 8, Some(("file:///tmp/a%20b.rs", 5, 25))),
            ("<file:///C:/x/y.rs>", 3, Some(("file:///C:/x/y.rs", 1, 18))),
            // Unicode: wide characters take two cells, combining marks none.
            ("日本 x.rs", 5, Some(("x.rs", 5, 9))),
            ("エラー: 日本/ファイル.rs:3:1", 9, Some(("日本/ファイル.rs:3:1", 8, 28))),
            ("エラー: 日本/ファイル.rs:3:1", 27, Some(("日本/ファイル.rs:3:1", 8, 28))),
            ("日本/x.rs", 0, Some(("日本/x.rs", 0, 9))),
            ("日本/x.rs", 1, Some(("日本/x.rs", 0, 9))),
            ("dosyalar/çalışma.rs:3 ok", 10, Some(("dosyalar/çalışma.rs:3", 0, 21))),
            ("cafe\u{301}/x.rs:2", 1, Some(("cafe\u{301}/x.rs:2", 0, 11))),
            ("a cafe\u{301}.rs", 5, Some(("cafe\u{301}.rs", 2, 9))),
            ("→ src/ü.rs:1", 3, Some(("src/ü.rs:1", 2, 12))),
            ("x \u{1F600} y.rs", 5, Some(("y.rs", 5, 9))),
            ("x \u{1F600} y.rs", 4, None),
        ];
        let mut failed = Vec::new();
        for &(line, col, want) in rows {
            let got = token_at(line, col);
            let want = want.map(|(t, a, b)| (t.to_string(), a, b));
            if got != want {
                failed.push(format!("{line:?} @{col}: got {got:?}, want {want:?}"));
            }
        }
        assert!(failed.is_empty(), "misdetected tokens:\n{}", failed.join("\n"));
    }

    /// The column span of a token covers exactly the terminal cells that hold its text, as
    /// `vt100` lays the line out (the row text links are detected in comes from the same screen).
    #[test]
    fn token_spans_match_terminal_cells() {
        let lines = [
            "エラー: 日本/ファイル.rs:3:1 x",
            "a cafe\u{301}/ü.rs:2 (https://x.dev/Foo_(b)).",
            "\u{1F600} [d](https://x.dev) y",
        ];
        for line in lines {
            let mut parser = crate::vt100::Parser::new(crate::term::vt_size(2), crate::term::vt_size(80), 0);
            parser.process(line.as_bytes());
            let screen = parser.screen();
            let row = screen.rows(0, 80).next().unwrap();
            for col in 0..40u16 {
                let Some((token, c0, c1)) = token_at(&row, col) else { continue };
                let cells: String = (c0..c1).filter_map(|c| screen.cell(0, c)).map(|c| c.contents()).collect();
                assert_eq!(cells, token, "{line:?} @{col}");
            }
        }
    }

    /// A pane whose folder is a network path (opened in a share) resolves no relative name against it: the file
    /// below exists at the joined path (`//` plus the local folder is the same folder on Unix), so only the rule can
    /// refuse it. An absolute name names its own folder and is looked at as before, and a local folder still works.
    #[test]
    fn relative_links_are_not_resolved_against_a_network_folder() {
        let dir = std::env::temp_dir().join(format!("noble-link-share-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.rs"), "fn a() {}\n").unwrap();
        let share = PathBuf::from(format!("//{}", dir.display()));
        assert!(classify("a.rs", &dir).is_some());
        for token in ["a.rs", "a.rs:3", "./a.rs", "a.rs(2,1)"] {
            assert_eq!(classify(token, &share), None, "{token}");
        }
        let absolute = dir.join("a.rs").display().to_string();
        assert!(classify(&absolute, &share).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Every row: token, expected link (paths relative to a temporary directory).
    #[test]
    fn classify_table() {
        let dir = std::env::temp_dir().join(format!("noble-link-table-{}", std::process::id()));
        for f in ["src/main.rs", "ünï/日本.rs", "a b.rs", "cafe\u{301}.rs", "Makefile"] {
            let p = dir.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "").unwrap();
        }
        let file = |f: &str, line: Option<u32>, col: Option<u32>| Some(Link::File { path: dir.join(f), line, col });
        let url = |u: &str| Some(Link::Url(u.to_string()));
        let abs = dir.join("src/main.rs").display().to_string();
        let file_uri = format!("file://{}", dir.join("a%20b.rs").display().to_string().replace('\\', "/"));
        let file_uri = if cfg!(windows) { file_uri.replacen("file://", "file:///", 1) } else { file_uri };
        let rows: Vec<(String, Option<Link>)> = vec![
            ("https://x.dev/a?b=1&c".into(), url("https://x.dev/a?b=1&c")),
            ("HTTPS://X.dev".into(), url("HTTPS://X.dev")),
            ("http://a".into(), url("http://a")),
            ("https://".into(), None),
            ("http://".into(), None),
            ("src/main.rs".into(), file("src/main.rs", None, None)),
            ("src/main.rs:12".into(), file("src/main.rs", Some(12), None)),
            ("src/main.rs:12:3".into(), file("src/main.rs", Some(12), Some(3))),
            ("./src/main.rs(7,2)".into(), file("src/main.rs", Some(7), Some(2))),
            ("src/main.rs(7)".into(), file("src/main.rs", Some(7), None)),
            ("src/main.rs(7, 2)".into(), file("src/main.rs", Some(7), Some(2))),
            (format!("{abs}:12"), file("src/main.rs", Some(12), None)),
            (format!("{abs}:12:3"), file("src/main.rs", Some(12), Some(3))),
            ("Makefile:4".into(), file("Makefile", Some(4), None)),
            ("ünï/日本.rs:3:1".into(), file("ünï/日本.rs", Some(3), Some(1))),
            ("cafe\u{301}.rs:2".into(), file("cafe\u{301}.rs", Some(2), None)),
            (file_uri.clone(), file("a b.rs", None, None)),
            (format!("{file_uri}:9"), file("a b.rs", Some(9), None)),
            ("src/missing.rs:3".into(), None),
            ("src/main.rs:".into(), None),
            ("done".into(), None),
            ("Makefile".into(), None),
        ];
        let mut failed = Vec::new();
        for (token, want) in rows {
            let got = classify(&token, &dir);
            if got != want {
                failed.push(format!("{token:?}: got {got:?}, want {want:?}"));
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(failed.is_empty(), "misclassified tokens:\n{}", failed.join("\n"));
    }

    /// Windows paths with a drive letter; they cannot exist on other systems.
    #[test]
    fn classify_windows_drive_paths() {
        if !cfg!(windows) {
            // Linux/macOS: `C:\...` is not an absolute path there; covered by the Windows CI job.
            return;
        }
        let dir = std::env::temp_dir().join(format!("noble-link-win-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("x")).unwrap();
        std::fs::write(dir.join("x").join("y.rs"), "").unwrap();
        let p = dir.join("x").join("y.rs");
        let s = p.display().to_string();
        let want = |line, col| Some(Link::File { path: p.clone(), line, col });
        assert_eq!(classify(&format!("{s}:12:3"), &dir), want(Some(12), Some(3)));
        assert_eq!(classify(&format!("{s}(12,5)"), &dir), want(Some(12), Some(5)));
        let uri = format!("file:///{}", s.replace('\\', "/"));
        assert_eq!(classify(&uri, &dir), want(None, None));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn line_editor_order_and_arguments() {
        let t = "src/main.rs:3:7";
        let got = |names: &[&str]| {
            let find = |n: &str| names.contains(&n).then(|| PathBuf::from(format!("/bin/{n}")));
            line_editor(t, find).map(|(p, a)| (p.display().to_string(), a))
        };
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // VS Code stays first when several editors are installed.
        assert_eq!(got(&["zed", "cursor", "code"]), Some(("/bin/code".into(), args(&["-g", t]))));
        assert_eq!(got(&["windsurf", "cursor"]), Some(("/bin/cursor".into(), args(&["-g", t]))));
        assert_eq!(got(&["windsurf", "zed"]), Some(("/bin/windsurf".into(), args(&["-g", t]))));
        // Zed takes the position without a flag.
        assert_eq!(got(&["zed"]), Some(("/bin/zed".into(), args(&[t]))));
        // No editor: the caller falls back to the system's default app.
        assert_eq!(got(&[]), None);
    }

    #[test]
    fn markdown_emphasis_is_not_part_of_a_url() {
        let at = |line: &str, col| token_at(line, col).map(|t| t.0);
        assert_eq!(at("see **https://x.dev/a** ok", 10).as_deref(), Some("https://x.dev/a"));
        assert_eq!(at("see ~~https://x.dev/a~~ ok", 10).as_deref(), Some("https://x.dev/a"));
        assert_eq!(at("see *https://x.dev/a* ok", 10).as_deref(), Some("https://x.dev/a"));
        assert_eq!(at("see https://x.dev/a_b_ ok", 10).as_deref(), Some("https://x.dev/a_b_"));
    }

    #[test]
    fn dot_slash_with_extra_separators_stays_in_the_folder() {
        let dir = std::env::temp_dir().join(format!("noble-link-dots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.rs"), "fn a() {}\n").unwrap();
        let want = Some(Link::File { path: dir.join("a.rs"), line: Some(3), col: None });
        assert_eq!(classify(".//a.rs:3", &dir), want);
        // Three slashes leave `//a.rs` after the prefix: a network path, refused as before.
        assert_eq!(classify(".///a.rs:3", &dir), None);
        assert_eq!(classify(".//server/share", &dir), None);
        // A plain absolute path stays absolute.
        let abs = dir.join("a.rs").to_string_lossy().into_owned();
        assert_eq!(classify(&abs, &dir), Some(Link::File { path: dir.join("a.rs"), line: None, col: None }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn classify_urls_and_paths() {
        let dir = std::env::temp_dir().join(format!("noble-link-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/main.rs"), "fn main() {}").unwrap();
        assert_eq!(classify("https://x.dev/a?b=1&c", &dir), Some(Link::Url("https://x.dev/a?b=1&c".into())));
        assert_eq!(
            classify("src/main.rs:12:4", &dir),
            Some(Link::File { path: dir.join("src/main.rs"), line: Some(12), col: Some(4) })
        );
        assert_eq!(
            classify("./src/main.rs(7,2)", &dir),
            Some(Link::File { path: dir.join("src/main.rs"), line: Some(7), col: Some(2) })
        );
        assert!(matches!(classify("src", &dir), None | Some(Link::File { .. })));
        assert_eq!(classify("src/missing.rs:3", &dir), None);
        assert_eq!(classify("done", &dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
