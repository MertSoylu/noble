//! Agent status hooks in the app: which agents are installed on this machine and whether their hooks are on.
//! Settings, the "Agent status hooks" popup and the one-time offer all go through here. The agents' files are
//! read at startup and when the popup opens, and after each change; nothing is written unless the user asks.

use std::path::{Path, PathBuf};

use super::{App, Overlay, ToastLevel};
use crate::hooks::Agent;

impl App {
    /// Whether the agent's hooks are on (installed in its settings file).
    pub fn hooks_on(&self, agent: Agent) -> bool {
        self.hooks_on.contains(&agent)
    }

    /// The Settings row is shown when an agent is installed here (or has hooks on).
    pub fn agent_hooks_available(&self) -> bool {
        !self.agents_found.is_empty()
    }

    /// (agents with hooks on, agents installed here): the Settings row's "N of M on".
    pub fn agent_hooks_count(&self) -> (usize, usize) {
        let on = self.agents_found.iter().filter(|a| self.hooks_on(**a)).count();
        (on, self.agents_found.len())
    }

    /// Reads every agent's hook state and whether it is installed here (its command is on PATH, or its hooks are
    /// on). Writes nothing. Called at startup and when the popup opens.
    pub(crate) fn scan_agent_hooks(&mut self) {
        self.hooks_on.clear();
        self.agents_found.clear();
        for agent in Agent::ALL {
            let on = agent.settings_path().is_some_and(|p| agent.installed_state(&p).unwrap_or(false));
            if on {
                self.hooks_on.push(agent);
            }
            if on || agent.on_path() {
                self.agents_found.push(agent);
            }
        }
    }

    fn set_hook_on(&mut self, agent: Agent, on: bool) {
        self.hooks_on.retain(|a| *a != agent);
        if on {
            self.hooks_on.push(agent);
        }
    }

    /// Reads one agent's state back from its settings file after a change. An unreadable file is a toast.
    fn refresh_agent_hook(&mut self, agent: Agent, path: &Path) {
        match agent.installed_state(path) {
            Ok(on) => self.set_hook_on(agent, on),
            Err(e) => self.toast(ToastLevel::Error, e),
        }
    }

    /// The agent's settings file for a change. `None` (with a toast) when it is not available here: isolated
    /// (`NOBLE_NO_SYSTEM_INTEGRATIONS`), no home folder, or a headless app.
    fn agent_settings_file(&mut self, agent: Agent) -> Option<PathBuf> {
        let path = agent.settings_path().filter(|_| self.services.is_some());
        if path.is_none() {
            self.toast(ToastLevel::Warn, format!("{} settings are not available here", agent.name()));
        }
        path
    }

    /// Opens the "Agent status hooks" popup. The agents are read again first, so one installed since startup
    /// gets its row (a headless app keeps what it has).
    pub fn open_agent_hooks(&mut self) {
        if self.services.is_some() {
            self.scan_agent_hooks();
        }
        self.overlay = Some(Overlay::AgentHooks { selected: 0, scroll: super::ListScroll::default() });
    }

    /// Turns one agent's hooks on or off: on writes them into the agent's settings (only for an agent found here),
    /// off removes NOBLE's entries and nothing else.
    pub fn toggle_agent_hooks(&mut self, agent: Agent) {
        if self.hooks_on(agent) {
            let Some(path) = self.agent_settings_file(agent) else { return };
            match agent.uninstall(&path) {
                Ok(()) => {
                    self.refresh_agent_hook(agent, &path);
                    self.toast(ToastLevel::Ok, format!("{} hooks removed", agent.name()));
                }
                Err(e) => self.toast(ToastLevel::Error, e),
            }
        } else if !self.agents_found.contains(&agent) {
            self.toast(ToastLevel::Warn, format!("{} is not installed on this machine", agent.name()));
        } else if self.agent_settings_file(agent).is_some() {
            self.install_agent_hooks(&[agent], false);
        }
    }

    /// Installs the hooks of each agent given (the offer's accept when `offer`, else a popup row). One toast names
    /// the agents that got them, failures are toasts too, and Codex's trust notice follows its install (it runs user
    /// hooks only after `/hooks` trusts them).
    pub(super) fn install_agent_hooks(&mut self, agents: &[Agent], offer: bool) {
        let base = crate::hooks::command_base();
        let mut done = Vec::new();
        for &agent in agents {
            let Some(path) = agent.settings_path().filter(|_| self.services.is_some()) else { continue };
            match agent.install(&path, &base) {
                Ok(()) => {
                    self.refresh_agent_hook(agent, &path);
                    done.push(agent);
                }
                Err(e) => self.toast(ToastLevel::Error, e),
            }
        }
        if let Some(note) = installed_note(&done, offer) {
            self.toast(ToastLevel::Ok, note);
        }
        if done.contains(&Agent::Codex) {
            self.announce_hook_install(Agent::Codex);
        }
    }

    /// Whether NOBLE should poll hook record files on disk: global hooks are on for some agent, a hook record is
    /// still active, or an open pane was started with Claude's session-only hooks (`--settings`).
    pub(super) fn hooks_live(&self) -> bool {
        !self.hooks_on.is_empty() || !self.agent_hooks.is_empty() || self.panes.values().any(|p| p.session_hooks)
    }

    /// Passes NOBLE's session-only hooks file (`claude --settings <file>`) when NOBLE itself starts Claude and global
    /// Claude hooks are not installed. Returns the command line to invoke and whether session hooks were attached.
    /// Does nothing when global Claude hooks are on, under `ai::isolated()`, for wrappers / subcommands / commands
    /// that already pass `--settings`, `--bare` or `--safe-mode`, or when the shell cannot quote the file path safely.
    pub(super) fn claude_session_command(&self, command: &str) -> (String, bool) {
        if self.hooks_on(Agent::Claude)
            || crate::ai::isolated()
            || !crate::hooks::claude::eligible_for_session_hooks(command)
        {
            return (command.to_string(), false);
        }
        let base = crate::hooks::command_base();
        let Ok(file) = crate::hooks::claude::write_session_hooks(&self.paths.data, &base) else {
            return (command.to_string(), false);
        };
        match crate::hooks::claude::with_session_hooks(command, &file, &self.shell) {
            Some(augmented) => (augmented, true),
            None => (command.to_string(), false),
        }
    }

    /// Agents installed here whose hooks are off and can be written: what the one-time offer installs. Claude Code
    /// is excluded because NOBLE passes session hooks on launch and hand-typed `claude` reports state via OSC 7501.
    pub(super) fn missing_hooks(&self) -> Vec<Agent> {
        if self.services.is_none() {
            return Vec::new();
        }
        Agent::ALL
            .into_iter()
            .filter(|a| {
                *a != Agent::Claude
                    && self.agents_found.contains(a)
                    && !self.hooks_on(*a)
                    && a.settings_path().is_some()
            })
            .collect()
    }
}

/// The toast after an install. The one-time offer writes into several agents' settings at one click, so it names
/// them all and says where to turn them off; a popup row names its own agent (Codex's trust notice speaks for Codex).
fn installed_note(done: &[Agent], offer: bool) -> Option<String> {
    let names: Vec<&str> = done.iter().filter(|a| offer || **a != Agent::Codex).map(|a| a.name()).collect();
    let after = if offer { "change in Settings" } else { "applies to new sessions" };
    let added = if offer { "status hooks added for" } else { "hooks installed for" };
    (!names.is_empty()).then(|| format!("{added} {} · {after}", names.join(", ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn the_install_toast_names_what_happened() {
        let both = [Agent::Claude, Agent::Codex];
        assert_eq!(
            installed_note(&both, true).as_deref(),
            Some("status hooks added for Claude Code, Codex · change in Settings")
        );
        assert_eq!(
            installed_note(&both, false).as_deref(),
            Some("hooks installed for Claude Code · applies to new sessions")
        );
        assert_eq!(installed_note(&[Agent::Codex], false), None, "Codex's trust notice says it");
        assert_eq!(installed_note(&[], true), None);
    }

    #[test]
    fn counts_only_the_agents_installed_here() {
        let mut app = App::headless(Config::default(), (100, 30));
        assert_eq!(app.agent_hooks_count(), (0, 0));
        app.agents_found = vec![Agent::Claude, Agent::Codex];
        app.hooks_on = vec![Agent::Claude, Agent::Copilot];
        assert_eq!(app.agent_hooks_count(), (1, 2), "Copilot is not installed here");
        assert!(app.hooks_on(Agent::Claude) && !app.hooks_on(Agent::Codex));
    }

    #[test]
    fn toggling_an_agent_not_found_here_only_toasts() {
        let mut app = App::headless(Config::default(), (100, 30));
        app.toggle_agent_hooks(Agent::OpenCode);
        assert!(!app.hooks_on(Agent::OpenCode), "nothing is written for an agent that is not here");
        assert!(app.agents_found.is_empty());
    }

    #[test]
    fn headless_install_never_writes_an_agent_file() {
        let mut app = App::headless(Config::default(), (100, 30));
        app.agents_found = Agent::ALL.to_vec();
        app.install_agent_hooks(&Agent::ALL, true);
        assert!(app.hooks_on.is_empty(), "headless apps have no services and touch no settings");
        assert!(app.missing_hooks().is_empty());
    }

    /// Session hooks are added when global Claude hooks are off, skipped when global Claude hooks are on, and keep
    /// `hooks_live` true so hook records are polled for that pane.
    #[test]
    fn claude_session_hooks_and_hooks_live() {
        let mut app = App::headless(Config::default(), (100, 30));
        let real_shell = app.shell.clone();
        app.shell = crate::term::pane::ShellSpec::new("bash", vec![]);
        let _ = std::fs::create_dir_all(&app.paths.data);
        if !crate::ai::isolated() {
            let (cmd, hooked) = app.claude_session_command("claude --model opus");
            assert!(hooked, "global hooks off: session hooks added");
            assert!(cmd.starts_with("claude --settings '") && cmd.ends_with("' --model opus"), "{cmd}");
            assert!(crate::hooks::claude::session_hooks_path(&app.paths.data).is_file());
        }
        // Global Claude hooks installed: no `--settings` added so events are not recorded twice.
        app.hooks_on = vec![Agent::Claude];
        let (cmd, hooked) = app.claude_session_command("claude --model opus");
        assert!(!hooked);
        assert_eq!(cmd, "claude --model opus");

        // `hooks_live` turns on when a pane has `session_hooks`, even with `hooks_on` and `agent_hooks` empty.
        app.shell = real_shell;
        app.hooks_on.clear();
        app.open_project_shell(std::env::temp_dir());
        let pane = app.tabs.last().unwrap().focus;
        assert!(!app.hooks_live());
        app.panes.get_mut(&pane).unwrap().session_hooks = true;
        assert!(app.hooks_live());
    }
}
