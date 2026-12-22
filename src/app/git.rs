//! Git status requests: the repository of a project is asked again when a command in it finished or
//! when Home shows its projects; requests closer together than the caller's gap are dropped, except a refresh after
//! a command (`refresh_git`), which is sent once its gap is over.

use super::*;

/// The shortest time between two git status refreshes of one repository after its commands.
const REFRESH_GAP: Duration = Duration::from_secs(2);

/// The project whose git status is asked for when a pane's folder changes. None for a network folder
/// (`\\server\share`, `//server/share`): git run there connects to that server, and a pane that was opened in a
/// share keeps it as its folder (`Pane::cwd`). Otherwise the project containing `cwd`.
pub(super) fn git_project_path(projects: &[crate::projects::Project], cwd: &std::path::Path) -> Option<PathBuf> {
    if crate::term::pane::is_network_path(&cwd.to_string_lossy()) {
        return None;
    }
    crate::projects::repository_containing(projects, cwd).map(|p| p.path.clone())
}

impl App {
    /// Re-requests the git status of the project containing `cwd` (`refresh_git`).
    pub fn refresh_git_at(&mut self, cwd: &std::path::Path) {
        if let Some(path) = git_project_path(&self.projects, cwd) {
            self.refresh_git(path);
        }
    }

    /// Requests the git status of `path`, at most every `REFRESH_GAP`: a request inside the gap is sent when it is
    /// over (`send_due_git`), so the state the last command left is never lost. Requests inside one gap become one.
    pub(super) fn refresh_git(&mut self, path: PathBuf) {
        match self.git_requested.get(&path) {
            Some(t) if t.elapsed() < REFRESH_GAP => {
                let due = *t + REFRESH_GAP;
                self.git_due.insert(path, due);
            }
            _ => self.request_git(path, Duration::ZERO),
        }
    }

    /// Sends the refreshes whose gap is over (`App::tick`).
    pub(super) fn send_due_git(&mut self) {
        let now = Instant::now();
        let due: Vec<PathBuf> =
            self.git_due.iter().filter(|(_, at)| **at <= now).map(|(path, _)| path.clone()).collect();
        for path in due {
            self.git_due.remove(&path);
            self.request_git(path, Duration::ZERO);
        }
    }

    /// When the next refresh held back by its gap is due (`redraw_after`).
    pub(super) fn git_wake(&self) -> Option<Duration> {
        let next = self.git_due.values().min()?;
        Some(next.saturating_duration_since(Instant::now()) + Duration::from_millis(1))
    }

    pub(super) fn request_git(&mut self, path: PathBuf, min_gap: Duration) {
        let Some(s) = &self.services else { return };
        if self.git_requested.get(&path).is_some_and(|t| t.elapsed() < min_gap) {
            return;
        }
        if s.rescan.send(ProjectReq::Refresh(path.clone())).is_ok() {
            // It reports the current state: a refresh still waiting would ask for the same.
            self.git_due.remove(&path);
            self.git_requested.insert(path, Instant::now());
        }
    }

    /// Requests git status for projects shown on Home that do not have one yet
    /// (the first scan only fetches the most recently used ones).
    pub(super) fn request_visible_git(&mut self) {
        if self.view != View::Bridge || self.services.is_none() {
            return;
        }
        let vis = self.visible_projects();
        let from = self.bridge.proj_sel.saturating_sub(20);
        let wanted: Vec<PathBuf> = vis
            .iter()
            .skip(from)
            .take(60)
            .map(|i| &self.projects[*i])
            .filter(|p| p.repo && p.git.is_none() && !self.git_requested.contains_key(&p.path))
            .take(8)
            .map(|p| p.path.clone())
            .collect();
        for path in wanted {
            // Do not keep re-requesting failed repos (no git etc.).
            self.request_git(path, Duration::MAX);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two commands right after each other refresh twice: the second once the gap is over, not never. One command,
    /// and any number inside one gap, send no extra request.
    #[test]
    fn a_refresh_inside_the_gap_is_sent_after_it() {
        let mut app = App::headless(Config::default(), (110, 30));
        let (services, git, _pr, _rest) = Services::stub();
        app.services = Some(services);
        let path = std::env::temp_dir().join("noble-git-gap");
        app.refresh_git(path.clone());
        app.refresh_git(path.clone());
        app.refresh_git(path.clone());
        assert_eq!(git.try_iter().count(), 1);
        assert!(app.redraw_after().is_some_and(|d| d <= REFRESH_GAP), "the loop wakes for it");
        app.send_due_git();
        assert_eq!(git.try_iter().count(), 0, "not before the gap is over");
        // The gap is over.
        app.git_due.values_mut().for_each(|at| *at = Instant::now());
        app.tick();
        assert_eq!(git.try_iter().count(), 1, "exactly one more");
        app.tick();
        assert_eq!(git.try_iter().count(), 0);
        assert!(app.git_due.is_empty());
    }

    /// A pane in a network folder asks for no git status, even when a project lists that folder; a local folder
    /// inside a project asks for that project.
    #[test]
    fn network_folders_never_ask_for_git() {
        let project = |path: &str| crate::projects::Project {
            name: "p".into(),
            path: PathBuf::from(path),
            branch: None,
            last_active: None,
            git: None,
            repo: true,
            tasks: Vec::new(),
            claude: None,
        };
        let mut plain = project("/home/me/repo/src");
        plain.repo = false;
        let projects = [project(r"\\attacker\share\repo"), project("/home/me/repo"), plain];
        assert_eq!(git_project_path(&projects, Path::new("/home/me/repo/src")), Some(PathBuf::from("/home/me/repo")));
        for share in [r"\\attacker\share\repo", r"\\attacker\share\repo\src", "//attacker/share/repo"] {
            assert_eq!(git_project_path(&projects, Path::new(share)), None, "{share}");
        }
    }
}
