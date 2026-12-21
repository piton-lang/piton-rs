//! The command registry of the workstation.
//!
//! piton: Workstation.commands
//!
//! Each command of the interface is here once: its menu, its title, its key
//! and its action. The action bar, the keys, the function key row and the
//! command palette all call [`App::run`] with the id of a command. A command
//! with a slash form runs through the slash dispatcher, so it has one
//! implementation.

use super::{panels::Kind, App};

/// What a command does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Runs a slash command line.
    Slash(&'static str),
    /// Puts text into the command area, for a command that needs an argument.
    Type(&'static str),
    /// Calls a function of the interface.
    Call(Call),
    /// A line between groups of a menu.
    Separator,
}

/// The commands that are functions of the interface, not slash commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Call {
    Panel(Kind),
    Palette,
    ActionBar,
    ExpandAll,
    Redraw,
    About,
}

#[derive(Clone, Copy, Debug)]
pub struct Command {
    pub id: &'static str,
    pub menu: &'static str,
    /// The submenu of the command, or "" for none.
    pub group: &'static str,
    pub title: &'static str,
    /// The key that the menu shows, or "".
    pub key: &'static str,
    pub action: Action,
}

const fn slash(id: &'static str, menu: &'static str, group: &'static str, title: &'static str, key: &'static str, line: &'static str) -> Command {
    Command { id, menu, group, title, key, action: Action::Slash(line) }
}

const fn call(id: &'static str, menu: &'static str, group: &'static str, title: &'static str, key: &'static str, call: Call) -> Command {
    Command { id, menu, group, title, key, action: Action::Call(call) }
}

const fn typed(id: &'static str, menu: &'static str, title: &'static str, text: &'static str) -> Command {
    Command { id, menu, group: "", title, key: "", action: Action::Type(text) }
}

const fn line(menu: &'static str, group: &'static str) -> Command {
    Command { id: "-", menu, group, title: "", key: "", action: Action::Separator }
}

/// The fixed letter of each item of a menu. One action has the same letter
/// in each menu.
// piton: Workstation.actionBar
pub const LETTERS: &[(&str, char)] = &[
    ("new", 'n'), ("sessions", 'r'), ("rename", 'e'), ("model", 'm'), ("reasoning", 'i'), ("providers", 'p'), ("mode", 'a'), ("spec.only", 's'),
    ("panel.changes", 'c'), ("panel.activity", 't'), ("inspector", 'g'), ("usage", 'u'), ("context", 'x'), ("compact", 'o'), ("clear", 'l'), ("quit", 'q'),
    ("import", 'i'), ("import.progress", 'p'),
    ("copy", 'c'), ("search", 's'), ("undo", 'u'), ("expand", 'e'),
    ("build.spec", 'b'), ("spec.browse", 'r'), ("spec.changes", 'c'), ("spec.check", 'k'), ("spec.unused", 'u'), ("spec.format", 'f'), ("before.writing", 'w'),
    ("build", 'b'), ("compare", 'c'),
    ("test.write", 'a'), ("test.list", 'l'), ("test", 'r'), ("test.failed", 'f'), ("test.stop", 's'), ("test.results", 'e'), ("test.fix", 'c'),
    ("settings", 's'), ("judge", 'd'),
    ("help", 'k'), ("palette", 'c'), ("about", 'a'),
];

/// The menus of the menu bar, each with its mnemonic letter.
pub const MENUS: &[(&str, char)] = &[("Session", 'n'), ("Project", 'p'), ("Edit", 'e'), ("Spec", 's'), ("Implementation", 'i'), ("Test", 't'), ("Options", 'o'), ("Help", 'h')];

/// The commands of the registry. The menus hold the routine commands. The
/// commands without a menu run from keys, slash commands and the palette.
pub const COMMANDS: &[Command] = &[
    // piton: Workstation.actionBar
    // piton: CodebaseImport.interface
    slash("import", "Project", "", "Import…", "Ctrl-Shift-I", "/import"),
    slash("import.progress", "Project", "", "Import progress…", "", "/import progress"),
    //
    slash("new", "Session", "", "New", "Ctrl-N", "/new"),
    slash("sessions", "Session", "", "Resume…", "Ctrl-R", "/sessions"),
    typed("rename", "Session", "Rename…", "/rename "),
    line("Session", ""),
    slash("model", "Session", "", "Choose model…", "", "/model"),
    slash("reasoning", "Session", "", "Reasoning…", "", "/reasoning"),
    slash("providers", "Session", "", "Providers…", "", "/providers"),
    slash("mode", "Session", "", "Access mode…", "Shift-Tab", "/mode"),
    // piton: SpecificationOnlyMode.control
    slash("spec.only", "Session", "", "Spec-only mode", "F6", "/spec-only"),
    line("Session", ""),
    call("panel.changes", "Session", "", "Changes…", "Alt-C", Call::Panel(Kind::Changes)),
    call("panel.activity", "Session", "", "Activity…", "Alt-A", Call::Panel(Kind::Activity)),
    slash("inspector", "Session", "", "Guidance…", "Alt-G", "/inspector"),
    slash("usage", "Session", "", "Usage…", "Alt-U", "/usage"),
    slash("context", "Session", "", "Context", "", "/context"),
    line("Session", ""),
    slash("compact", "Session", "", "Compact context", "", "/compact"),
    slash("clear", "Session", "", "Clear conversation", "", "/clear"),
    line("Session", ""),
    slash("quit", "Session", "", "Quit", "Ctrl-Q", "/quit"),
    //
    slash("copy", "Edit", "", "Copy answer", "", "/copy"),
    slash("search", "Edit", "", "Search…", "Ctrl-F", "/search"),
    slash("undo", "Edit", "", "Undo last request…", "", "/undo"),
    call("expand", "Edit", "", "Expand all output", "Ctrl-O", Call::ExpandAll),
    //
    // piton: SpecificationTools.commands
    slash("spec.browse", "Spec", "", "Browse…", "F3", "/spec browse"),
    slash("spec.changes", "Spec", "", "Changes since the last commit", "F4", "/spec changes"),
    line("Spec", ""),
    slash("spec.check", "Spec", "", "Check for errors…", "", "/spec check"),
    slash("spec.unused", "Spec", "", "Find unused parts…", "", "/spec unused"),
    slash("spec.format", "Spec", "", "Format every file", "", "/spec format"),
    line("Spec", ""),
    slash("build.spec", "Spec", "", "Build", "F5", "/build spec"),
    line("Spec", ""),
    // piton: RequestBrief.choice
    slash("before.writing", "Spec", "", "Before writing…", "", "/before-writing"),
    //
    // piton: BuildHandoff.command
    slash("build", "Implementation", "", "Build…", "Ctrl-F5", "/build"),
    // piton: CodeComparison.routes
    slash("compare", "Implementation", "", "Compare against spec", "", "/spec compare"),
    //
    // piton: ChatTesting.command
    slash("test.write", "Test", "", "Add a test…", "Ctrl-F7", "/test write"),
    slash("test.list", "Test", "", "All tests…", "", "/test list"),
    line("Test", ""),
    slash("test", "Test", "", "Run all tests…", "F7", "/test"),
    slash("test.failed", "Test", "", "Run failed tests again…", "", "/test failed"),
    slash("test.stop", "Test", "", "Stop the run", "", "/test stop"),
    line("Test", ""),
    slash("test.results", "Test", "", "Results…", "F8", "/test results"),
    slash("test.fix", "Test", "", "Correct failures…", "", "/test fix"),
    //
    slash("settings", "Options", "", "Settings…", "Ctrl-,", "/settings"),
    slash("judge", "Options", "", "Decision model…", "", "/judge"),
    slash("config", "", "", "Edit configuration", "", "/config"),
    slash("reload", "", "", "Reload configuration", "", "/reload"),
    //
    slash("help", "Help", "", "Keyboard shortcuts…", "F2", "/help"),
    call("palette", "Help", "", "Command palette…", "Alt-X", Call::Palette),
    line("Help", ""),
    call("about", "Help", "", "About Piton Chat", "", Call::About),
    // The commands without a menu.
    slash("status", "", "", "Status", "", "/status"),
    slash("models", "", "", "Models…", "", "/models"),
    slash("web", "", "", "Web research…", "", "/web"),
    slash("suspend", "", "", "Suspend", "", "/suspend"),
    slash("renew", "", "", "Renew working context", "", "/renew"),
    slash("continue", "", "", "Continue", "", "/continue"),
    slash("profile", "", "", "Profile…", "", "/profile"),
    slash("spec.outstanding", "", "", "Outstanding work", "", "/spec"),
    slash("diff", "", "", "Git diff", "", "/diff"),
    slash("review", "", "", "Review", "", "/review"),
    call("redraw", "", "", "Redraw", "Ctrl-L", Call::Redraw),
    call("actions", "", "", "Menu", "F10", Call::ActionBar),
];

/// Whether a command is available in this version.
pub fn available(command: &Command) -> bool {
    match command.action {
        Action::Slash(line) => super::views::available(line.split(' ').next().unwrap_or(line)),
        _ => true,
    }
}

pub fn get(id: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.id == id && available(c))
}

/// The commands of a menu, and the submenus as one entry each: the first
/// command of the submenu stands for it.
pub fn menu(name: &str) -> Vec<&'static Command> {
    let mut out: Vec<&'static Command> = Vec::new();
    for command in COMMANDS.iter().filter(|c| c.menu == name && available(c)) {
        if !command.group.is_empty() && out.iter().any(|c| c.group == command.group) {
            continue;
        }
        out.push(command);
    }
    out
}

/// The commands of a submenu.
pub fn submenu(menu: &str, group: &str) -> Vec<&'static Command> {
    COMMANDS.iter().filter(|c| c.menu == menu && c.group == group).collect()
}

/// Whether a command can run now, and whether it is on.
pub struct State {
    pub enabled: bool,
    pub checked: Option<bool>,
}

impl App {
    pub fn command_state(&self, command: &Command) -> State {
        let busy = self.turn.busy.is_some();
        let checked = match command.id {
            "mouse" => Some(self.layout.mouse),
            "spec.only" => Some(self.shared.snapshot.spec_only),
            "expand" => Some(self.transcript.expand_all),
            _ => None,
        };
        let enabled = match command.id {
            // These change the conversation or the session; a turn must end first.
            "new" | "clear" | "compact" | "continue" | "undo" | "reload" | "model" | "profile" | "sessions" | "rename" => !busy,
            "before.writing" | "spec.only" => self.shared.config.harness.spec_first,
            "import" => !busy || self.importing(),
            "import.progress" => self.shared.ctx.piton.is_some(),
            "spec.outstanding" => self.shared.ctx.piton.is_some(),
            "spec.browse" | "spec.changes" | "spec.check" | "spec.unused" => self.specified(),
            "spec.format" | "build.spec" | "compare" => self.specified() && !busy,
            _ => true,
        };
        State { enabled, checked }
    }

    /// Runs a command of the registry.
    pub fn run(&mut self, id: &str) {
        let Some(command) = get(id) else { return };
        if !self.command_state(command).enabled {
            let why = if self.turn.busy.is_some() { " while the agent works; Esc interrupts it" } else { " now" };
            self.info(format!("{} is not available{why}.", command.title.trim_end_matches('…')));
            return;
        }
        match command.action {
            Action::Separator => {}
            Action::Slash(line) => self.requests.command = Some(line.to_string()),
            Action::Type(text) => {
                self.close_sheet();
                self.composer.clear();
                self.composer.type_text(text);
                self.completion.update(&self.composer);
            }
            Action::Call(call) => match call {
                Call::Panel(kind) => self.toggle_panel(kind, true),
                Call::Palette => self.dialogs.overlay = Some(super::views::palette()),
                Call::ActionBar => {
                    let _ = self.dialogs.menu.open_bar(0);
                }
                Call::ExpandAll => self.transcript.expand_all = !self.transcript.expand_all,
                Call::Redraw => self.transcript.touch_all(),
                Call::About => self.info(format!("Piton Chat {} · theme {}", piton_chat_core::version(), self.look.theme.ws.title)),
            },
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_command_has_a_unique_id_and_a_known_menu() {
        let mut ids = std::collections::BTreeSet::new();
        for command in COMMANDS {
            if command.id != "-" {
                assert!(ids.insert(command.id), "{} is twice in the registry", command.id);
            }
            assert!(command.menu.is_empty() || MENUS.iter().any(|(m, _)| *m == command.menu), "{} has no menu {}", command.id, command.menu);
        }
    }

    #[test]
    fn each_menu_has_its_own_letter_from_its_title() {
        let letters: std::collections::BTreeSet<char> = MENUS.iter().map(|(_, letter)| *letter).collect();
        assert_eq!(letters.len(), MENUS.len());
        for (title, letter) in MENUS {
            assert!(title.to_lowercase().contains(*letter), "{title} has no {letter}");
        }
    }

    #[test]
    fn each_item_of_a_menu_has_its_own_fixed_letter_from_its_title() {
        for (menu, _) in MENUS {
            let mut used = std::collections::BTreeSet::new();
            for command in COMMANDS.iter().filter(|c| c.menu == *menu && c.action != Action::Separator) {
                let letter = LETTERS.iter().find(|(id, _)| *id == command.id).map(|(_, l)| *l).unwrap_or_else(|| panic!("{} has no letter", command.id));
                assert!(command.title.to_lowercase().contains(letter), "{} has no {letter}", command.title);
                assert!(used.insert(letter), "{letter} is twice in {menu}");
            }
        }
        let build = |id: &str| LETTERS.iter().find(|(i, _)| *i == id).unwrap().1;
        assert_eq!(build("build"), build("build.spec"));
    }

    #[test]
    fn each_slash_command_of_the_registry_exists() {
        for command in COMMANDS.iter().filter(|c| available(c)) {
            if let Action::Slash(line) | Action::Type(line) = command.action {
                let name = line.split_whitespace().next().unwrap_or("");
                if name.starts_with('/') {
                    assert!(super::super::views::commands().any(|(n, _, _)| *n == name), "{name} of {} is not a slash command", command.id);
                }
            }
        }
    }
}
