//! The project picker: asks which folder a new terminal tab or split pane opens in (`Overlay::Picker`). Nothing is
//! started until a row is chosen. Its rows are the folder the pane or tab would open in without it, the projects of
//! Home (same order), recent folders and the home folder; a typed folder path is offered as well. Turned off by
//! `terminal.project_picker`. Drawing is in `ui/picker.rs`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::ops::{dir_name, home};
use super::palette::{Quality, contiguous_match};
use super::{App, Overlay, ToastLevel, View};
use crate::term::layout::{Dir, PaneId};
use crate::term::pane::is_network_path;
use crate::util;

/// How many recent folders are looked at for the rows after the projects.
const RECENTS: usize = 20;
/// How long a chosen folder may take to answer when it is opened.
const PROBE_TIMEOUT: Duration = Duration::from_secs(1);

/// What the chosen folder is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickTarget {
    Tab,
    /// A split of this pane, whatever has the focus when the choice is made.
    Split {
        pane: PaneId,
        dir: Dir,
    },
}

/// Where a row comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickKind {
    /// The focused pane's folder: the first row, what the split or tab used before the picker.
    Here,
    /// The home folder.
    Home,
    Project,
    Recent,
    /// A folder path typed into the filter.
    Path,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PickRow {
    pub kind: PickKind,
    pub name: String,
    pub path: PathBuf,
    pub pinned: bool,
}

/// A row that matches the filter, with the chars of its name the query matched.
#[derive(Clone, Debug, PartialEq)]
pub struct PickMatch {
    pub row: usize,
    pub marks: Vec<usize>,
}

pub struct PickerState {
    pub target: PickTarget,
    /// The folder of the first row.
    here: PathBuf,
    pub query: String,
    /// Index into `matches`.
    pub selected: usize,
    pub scroll: super::ListScroll,
    pub rows: Vec<PickRow>,
    pub matches: Vec<PickMatch>,
    /// Why the chosen folder could not be opened, shown in the picker until the query changes.
    pub error: Option<(&'static str, PathBuf)>,
}

impl PickerState {
    /// Matches the rows against the query: names first (whole words, then pieces), then paths, then names with the
    /// letters scattered. A query that is a full folder path comes first, as its own row when none lists that folder.
    pub fn refilter(&mut self) {
        self.error = None;
        self.rows.retain(|r| r.kind != PickKind::Path);
        let query = self.query.trim();
        if query.is_empty() {
            self.matches = (0..self.rows.len()).map(|row| PickMatch { row, marks: Vec::new() }).collect();
        } else {
            // Either separator matches either.
            let slashed = |s: &str| s.replace('\\', "/");
            let wanted = slashed(query);
            let mut scored: Vec<(Quality, i32, PickMatch)> = self
                .rows
                .iter()
                .enumerate()
                .filter_map(|(row, r)| {
                    let fuzzy = util::fuzzy_match(query, &r.name);
                    let score = fuzzy.as_ref().map_or(0, |m| m.0);
                    let (quality, marks) = contiguous_match(query, &r.name)
                        .or_else(|| {
                            let path = slashed(&util::tilde(&r.path));
                            contiguous_match(&wanted, &path).map(|_| (Quality::Tag, Vec::new()))
                        })
                        .or_else(|| fuzzy.map(|(_, marks)| (Quality::Scattered, marks)))?;
                    Some((quality, score, PickMatch { row, marks }))
                })
                .collect();
            scored.sort_by_key(|(quality, score, m)| (*quality, std::cmp::Reverse(*score), m.row));
            self.matches = scored.into_iter().map(|s| s.2).collect();
            if let Some(path) = typed_folder(query) {
                let listed = self.rows.iter().position(|r| util::same_path(&r.path, &path));
                let first = match listed {
                    Some(row) => {
                        let at = self.matches.iter().position(|m| m.row == row);
                        at.map_or_else(|| PickMatch { row, marks: Vec::new() }, |at| self.matches.remove(at))
                    }
                    None => {
                        let name = dir_name(&path);
                        self.rows.push(PickRow { kind: PickKind::Path, name, path, pinned: false });
                        PickMatch { row: self.rows.len() - 1, marks: Vec::new() }
                    }
                };
                self.matches.insert(0, first);
            }
        }
        self.selected = self.selected.min(self.matches.len().saturating_sub(1));
    }

    pub fn current(&self) -> Option<&PickRow> {
        self.rows.get(self.matches.get(self.selected)?.row)
    }
}

/// The folder a query names as a full path (`~` for home); `None` for a search word, a relative path and a network
/// path. No file system is looked at: that happens when the row is opened.
fn typed_folder(query: &str) -> Option<PathBuf> {
    let raw = query.trim().trim_matches('"');
    let path = match raw.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            home().join(rest.trim_start_matches(['/', '\\']))
        }
        Some(_) => return None,
        None => PathBuf::from(raw),
    };
    if !path.is_absolute() || is_network_path(raw) || is_network_path(&path.to_string_lossy()) {
        return None;
    }
    // Rebuilt from its components: a trailing separator or "." parts do not make a new path.
    Some(path.components().collect())
}

impl App {
    /// The rows for a picker whose first row is `here`: each folder once.
    fn picker_rows(&self, here: &Path) -> Vec<PickRow> {
        let home = home();
        let home_row = |kind| PickRow { kind, name: "Home folder".into(), path: home.clone(), pinned: false };
        let first = if util::same_path(here, &home) {
            home_row(PickKind::Home)
        } else {
            PickRow { kind: PickKind::Here, name: dir_name(here), path: here.to_path_buf(), pinned: false }
        };
        let mut seen = HashSet::from([util::path_key(here)]);
        let mut rows = vec![first];
        // Home's list: pinned first, hidden projects already gone.
        for p in &self.projects {
            if seen.insert(util::path_key(&p.path)) {
                let pinned = self.ui_state.is_pinned(&p.path);
                rows.push(PickRow { kind: PickKind::Project, name: p.name.clone(), path: p.path.clone(), pinned });
            }
        }
        let manual = self.ui_state.manual_projects();
        for entry in self.recent.top(RECENTS) {
            let path = PathBuf::from(&entry.path);
            // A network folder is not offered: opening it would connect to another machine.
            if !is_network_path(&entry.path) && !manual.is_hidden(&path) && seen.insert(util::path_key(&path)) {
                rows.push(PickRow { kind: PickKind::Recent, name: dir_name(&path), path, pinned: false });
            }
        }
        if seen.insert(util::path_key(&home)) {
            rows.push(home_row(PickKind::Home));
        }
        rows
    }

    /// Opens the picker. The first row's folder is worked out now, as the action without the picker would
    /// (`Pane::spawn_cwd` of the pane to split, or of the focused pane; home outside a terminal).
    pub(super) fn open_picker(&mut self, target: PickTarget) {
        let here = match target {
            PickTarget::Tab => self.current_cwd(),
            PickTarget::Split { pane, .. } => self.panes.get(&pane).map(|p| p.spawn_cwd()),
        }
        .unwrap_or_else(home);
        let rows = self.picker_rows(&here);
        let mut st = PickerState {
            target,
            here,
            query: String::new(),
            selected: 0,
            scroll: crate::app::ListScroll::default(),
            rows,
            matches: Vec::new(),
            error: None,
        };
        st.refilter();
        self.overlay = Some(Overlay::Picker(st));
    }

    /// New projects arrived while the picker is open: its rows follow, the selection stays on its folder.
    pub(super) fn refresh_picker(&mut self) {
        let Some(Overlay::Picker(st)) = &self.overlay else { return };
        let selected = st.current().map(|r| r.path.clone());
        let rows = self.picker_rows(&st.here);
        let Some(Overlay::Picker(st)) = &mut self.overlay else { return };
        st.rows = rows;
        st.refilter();
        if let Some(path) = selected
            && let Some(at) = st.matches.iter().position(|m| util::same_path(&st.rows[m.row].path, &path))
        {
            st.selected = at;
        }
    }

    /// Closes a picker whose pane to split is gone (its shell exited).
    pub(super) fn check_picker(&mut self) {
        if let Some(Overlay::Picker(st)) = &self.overlay
            && let PickTarget::Split { pane, .. } = st.target
            && self.tab_of(pane).is_none()
        {
            self.overlay = None;
            self.toast(ToastLevel::Info, "the pane to split has closed");
        }
    }

    /// Opens the selected folder. `st` has been taken out of `overlay`; it comes back when the picker stays open (a
    /// folder that is gone or does not answer, or nothing selected).
    pub(super) fn picker_choose(&mut self, mut st: PickerState) {
        let Some(row) = st.current().cloned() else {
            self.overlay = Some(Overlay::Picker(st));
            return;
        };
        // The first row's folder is used as the action without the picker would use it. Any other may be gone since it
        // was listed (or never there, when typed), and a shell would then start in the home folder without a word.
        let stays = util::same_path(&row.path, &st.here);
        if !stays {
            let answers = util::dir_answers(std::slice::from_ref(&row.path), PROBE_TIMEOUT, |p| p.is_dir());
            let why = match answers.get(&row.path).copied().flatten() {
                Some(true) => None,
                Some(false) => Some("not a folder"),
                None => Some("no answer from"),
            };
            if let Some(why) = why {
                st.error = Some((why, row.path));
                self.overlay = Some(Overlay::Picker(st));
                return;
            }
        }
        match st.target {
            PickTarget::Tab => {
                self.new_tab(row.path, None, None);
            }
            PickTarget::Split { pane, dir } => {
                let Some(ti) = self.tab_of(pane) else {
                    return self.toast(ToastLevel::Info, "the pane to split has closed");
                };
                // The window may have shrunk since the picker opened.
                if !self.check_split_room(pane, dir) {
                    return;
                }
                self.view = View::Term(ti);
                self.tabs[ti].focus = pane;
                if self.split_with_in(dir, Some(row.path.clone()), None).is_some() && !stays {
                    self.recent.record(&row.path);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, path: &str) -> PickRow {
        PickRow { kind: PickKind::Project, name: name.into(), path: PathBuf::from(path), pinned: false }
    }

    fn state(rows: Vec<PickRow>, query: &str) -> PickerState {
        let mut st = PickerState {
            target: PickTarget::Tab,
            here: PathBuf::new(),
            query: query.into(),
            selected: 0,
            scroll: crate::app::ListScroll::default(),
            rows,
            matches: Vec::new(),
            error: None,
        };
        st.refilter();
        st
    }

    fn names(st: &PickerState) -> Vec<&str> {
        st.matches.iter().map(|m| st.rows[m.row].name.as_str()).collect()
    }

    /// An absolute folder of this platform.
    fn absolute(rest: &str) -> String {
        // Windows paths start with a drive, Unix ones with a slash.
        if cfg!(windows) { format!("C:\\{}", rest.replace('/', "\\")) } else { format!("/{rest}") }
    }

    #[test]
    fn names_match_before_paths_and_scattered_letters() {
        let rows = vec![
            row("notes", &absolute("work/api/notes")),
            row("a-p-i", &absolute("x/a-p-i")),
            row("rapid", &absolute("x/rapid")),
            row("api-server", &absolute("x/api-server")),
            row("zzz", &absolute("x/zzz")),
        ];
        let st = state(rows, "api");
        assert_eq!(names(&st), vec!["api-server", "rapid", "notes", "a-p-i"]);
        assert_eq!(st.matches[0].marks, vec![0, 1, 2]);
        assert!(st.matches[2].marks.is_empty(), "a path match marks nothing in the name");
        // Either separator finds a path.
        let st = state(st.rows, "work\\api");
        assert_eq!(names(&st), vec!["notes"]);
    }

    #[test]
    fn a_typed_folder_path_is_offered_first() {
        let rows = vec![row("deep", &absolute("data/code/deep")), row("code", &absolute("data/code"))];
        let st = state(rows.clone(), &absolute("data"));
        assert_eq!(
            st.current().map(|r| (r.kind, r.path.clone())),
            Some((PickKind::Path, PathBuf::from(absolute("data"))))
        );
        assert_eq!(st.matches.len(), 3);
        // A listed folder is not listed twice, and goes first.
        let st = state(rows.clone(), &format!("{}{}", absolute("data/code"), std::path::MAIN_SEPARATOR));
        assert_eq!(names(&st), vec!["code", "deep"]);
        assert!(st.rows.iter().all(|r| r.kind != PickKind::Path));
        // Editing the query drops the typed row again.
        let mut st = state(rows, &absolute("elsewhere"));
        assert_eq!(st.rows.len(), 3);
        st.query = "de".into();
        st.refilter();
        assert_eq!(st.rows.len(), 2);
    }

    #[test]
    fn search_words_relative_and_network_paths_are_not_folders() {
        for query in ["code", "./code", "code/deep", "~user", "\\\\server\\share", "//server/share", "\\\\?\\UNC\\s\\x"]
        {
            assert_eq!(typed_folder(query), None, "{query}");
        }
        assert_eq!(typed_folder("~"), Some(home()));
        assert_eq!(typed_folder("~/a"), Some(home().join("a")));
        let quoted = format!("\"{}\"", absolute("a b"));
        assert_eq!(typed_folder(&quoted), Some(PathBuf::from(absolute("a b"))));
    }
}
