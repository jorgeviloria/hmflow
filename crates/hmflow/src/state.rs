//! Estado de ventana de la Fase 0.

use crate::catalogue::{Tab, Workspace};

pub(crate) struct State {
    pub workspace: Workspace,
    pub tab: Tab,
    pub browser_open: bool,
    pub start: bool,
    pub command: String,
    pub status: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            workspace: Workspace::Diseno,
            tab: Tab::Punto,
            browser_open: true,
            start: true,
            command: String::new(),
            status: None,
        }
    }
}

impl State {
    pub(crate) fn select_workspace(&mut self, workspace: Workspace) {
        self.workspace = workspace;
        self.tab = workspace.first_tab();
    }

    pub(crate) fn select_tab(&mut self, tab: Tab) {
        self.tab = tab;
    }

    pub(crate) fn say(&mut self, text: impl Into<String>) {
        self.status = Some(text.into());
    }
}
