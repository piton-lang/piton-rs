//! Project, Import: the choice of a project, the preview, the run and its
//! progress.
//!
//! piton: CodebaseImport.interface

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use super::overlay::{Entry, Extra, Input, Outcome, Overlay, Picker, Purpose, Viewer};
use super::theme::Theme;
use super::{App, Background};
use piton_chat_core::import::evidence;
use piton_chat_core::import::state::{AreaState, State, Status};

/// The entry of the picker for a directory that the list does not have.
const OTHER: &str = "@other";

fn short_path(path: &Path) -> String {
    match std::env::var("HOME").ok().and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf)) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// What an earlier import left in a project, in a few words.
fn standing(root: &Path) -> String {
    match State::load(root) {
        Ok(Some(state)) => format!("{}: {}", if state.status == Status::Done { "imported" } else { "can resume" }, state.line()),
        Ok(None) if piton_chat_core::workflow::has_declarations(root) => "has a specification".into(),
        Ok(None) => "no specification".into(),
        Err(_) => "the state of its import cannot be used".into(),
    }
}

/// The open project, the recent ones, and another directory.
fn projects(current: &Path) -> Overlay {
    let mut roots: Vec<PathBuf> = vec![current.to_path_buf()];
    for root in piton_chat_core::session::projects() {
        if roots.len() < 12 && !roots.contains(&root) && piton_chat_core::import::refusal(&root).is_none() {
            roots.push(root);
        }
    }
    let mut entries: Vec<Entry> = roots
        .iter()
        .enumerate()
        .map(|(i, root)| Entry { key: root.to_string_lossy().into_owned(), label: short_path(root), detail: standing(root), group: if i == 0 { "Open project".into() } else { "Recent projects".into() }, disabled: piton_chat_core::import::refusal(root), current: i == 0 })
        .collect();
    entries.push(Entry { key: OTHER.into(), label: "Another directory…".into(), group: "Other".into(), ..Entry::default() });
    let mut picker = Picker::new("Import a project", Purpose::ImportProject, entries);
    picker.hint = "The application stays as it is. Only the specification is written.".into();
    Overlay::Picker(picker)
}

fn directory(value: String, error: Option<String>) -> Overlay {
    Overlay::Input(Input { title: "Import a project".into(), purpose: Purpose::ImportProject, help: "The directory of the project".into(), value, error })
}

fn lines(text: &str, theme: &Theme) -> Vec<Line<'static>> {
    text.lines()
        .map(|line| match line.split_once(": ") {
            Some((label, rest)) if label.len() < 24 && !label.starts_with('-') => Line::from(vec![Span::styled(format!("{label}: "), theme.heading), Span::raw(rest.to_string())]),
            _ => Line::from(line.to_string()),
        })
        .collect()
}

/// What an import would work on. One key starts it.
/// `judge` is the address of the decision model, if the user has one.
fn preview(root: &Path, found: piton_chat_core::import::Preview, judge: Option<&str>, theme: &Theme) -> Overlay {
    let mut out = vec![Line::from(Span::styled(short_path(root), theme.heading.add_modifier(Modifier::BOLD))), Line::default()];
    out.extend(lines(&found.text, theme));
    out.push(Line::default());
    let mut actions = Vec::new();
    match found.state {
        Err(why) => out.push(Line::from(Span::styled(why, theme.error))),
        Ok(state) => {
            let resumes = state.as_ref().is_some_and(|s| !s.areas.is_empty());
            if let Some(state) = state.filter(|_| resumes) {
                out.push(Line::from(format!("An earlier import is here: {}. The adopted areas stay.", state.line())));
            }
            out.push(Line::from("Piton Chat reads the project and writes .pi files. It runs nothing of the project, changes no other file and implements nothing. The evidence goes to the configured model."));
            // piton: ImportJudge
            if let Some(url) = judge {
                out.push(Line::from(format!("Texts of the source and of the specification also go to the decision model at {url}.")));
            }
            actions.push(Extra { key: 's', name: if resumes { "resume" } else { "start" } });
            if !found.indexers.is_empty() {
                out.push(Line::from(format!("{} can give exact callers. It runs on a copy, without the network.", found.indexers.join(" and "))));
                actions.push(Extra { key: 'i', name: "start with a compiler index" });
            }
            // piton: SourceGrammars.download
            if !found.grammars.is_empty() {
                let (languages, sites) = piton_chat_core::import::grammars::describe(&found.grammars);
                out.push(Line::from(format!("Piton has no parser for {languages} yet. It can download them from {sites} for all your projects.")));
                actions.push(Extra { key: 'g', name: "get the parsers" });
            }
            actions.push(Extra { key: 'j', name: if judge.is_some() { "change the decision model" } else { "set up a decision model" } });
        }
    }
    let mut viewer = Viewer::new("Import", out);
    viewer.purpose = Purpose::ImportStart(root.to_path_buf());
    viewer.actions = actions;
    Overlay::Viewer(viewer)
}

/// The areas with their states, the questions and the actions.
fn progress(state: &State, running: bool, coverage: Option<&str>, theme: &Theme) -> (Vec<Line<'static>>, Vec<Extra>) {
    let mut out = vec![Line::from(Span::styled(state.line(), theme.heading.add_modifier(Modifier::BOLD))), Line::default()];
    if state.areas.is_empty() {
        out.push(Line::from("The survey of the project finds the areas."));
    }
    for area in &state.areas {
        let style = match area.state {
            AreaState::Adopted => theme.added,
            AreaState::Failed | AreaState::Stale => theme.warning,
            AreaState::Later | AreaState::Excluded => theme.faint,
            _ => theme.dim,
        };
        let active = running && state.active.as_deref() == Some(&area.id);
        let names: Vec<&str> = area.adopted.keys().map(|k| piton_chat_core::ledger::short(k)).collect();
        out.push(Line::from(vec![
            Span::raw(if active { "> " } else { "  " }),
            Span::styled(area.title.clone(), if active { theme.accent } else { ratatui::style::Style::default() }),
            Span::styled(format!("  {}", area.shown()), style),
            Span::styled(if names.is_empty() { String::new() } else { format!("  {}", names.join(", ")) }, theme.specification),
        ]));
        if !area.note.is_empty() {
            out.push(Line::from(Span::styled(format!("    {}", area.note), theme.dim)));
        }
    }
    let questions = state.open_questions();
    if !questions.is_empty() {
        out.extend([Line::default(), Line::from(Span::styled("Questions for you", theme.heading))]);
        for q in questions {
            out.push(Line::from(format!("  {}  {}: {}", q.id, q.label(), q.text)));
            if !q.options.is_empty() {
                out.push(Line::from(Span::styled(format!("      {}", q.options.join(" · ")), theme.dim)));
            }
        }
    }
    if let Some(coverage) = coverage {
        out.push(Line::default());
        out.extend(coverage.lines().map(|l| Line::from(l.to_string())));
    }
    let actions = if running {
        vec![Extra { key: 'p', name: "pause after this area" }, Extra { key: 'x', name: "cancel now" }, Extra { key: 't', name: "continue in chat" }]
    } else if state.status == Status::Done {
        vec![Extra { key: 't', name: "ask in chat" }]
    } else {
        vec![Extra { key: 'r', name: "resume" }, Extra { key: 't', name: "continue in chat" }]
    };
    (out, actions)
}

impl App {
    /// `/import` and Project, Import.
    pub(super) fn import_command(&mut self, rest: &str) {
        match rest {
            "" if self.importing() => self.import_progress(),
            "" if self.turn.busy.is_some() => self.info("Import is not available while the agent works; Esc interrupts it."),
            "" => self.dialogs.overlay = Some(projects(&self.shared.root)),
            "progress" => self.import_progress(),
            "pause" => self.pause_import(),
            "resume" if self.turn.busy.is_none() => self.start_import(false),
            "cancel" => self.cancel_import(),
            _ => self.error("Use /import [progress|pause|resume|cancel]. A path needs Project, Import."),
        }
    }

    /// True while the menu runs an import.
    pub fn importing(&self) -> bool {
        self.turn.busy.is_some() && self.shared.ctx.import.driven.load(Ordering::SeqCst)
    }

    fn pause_import(&mut self) {
        if self.importing() {
            self.shared.ctx.import.pause.store(true, Ordering::SeqCst);
            self.info("The import pauses after the current area.");
        } else {
            self.info("No import runs now.");
        }
    }

    fn cancel_import(&mut self) {
        if self.importing() {
            self.interrupt();
            self.info("The import stops. Project, Import resumes it.");
        } else {
            self.info("No import runs now.");
        }
    }

    /// Opens the progress, and reads the coverage in the background.
    fn import_progress(&mut self) {
        let root = self.shared.root.clone();
        match self.shared.ctx.import.state(&root) {
            Err(why) => self.error(why),
            Ok(None) => self.info("No import is in this project. Project, Import starts one, or ask for a subject in the chat."),
            Ok(Some(state)) => {
                let (lines, actions) = progress(&state, self.importing(), self.screens.import_coverage.as_deref(), &self.look.theme);
                let mut viewer = Viewer::new("Import", lines);
                viewer.purpose = Purpose::ImportProgress;
                viewer.actions = actions;
                self.dialogs.overlay = Some(Overlay::Viewer(viewer));
                let (shared, sender) = (self.shared.ctx.import.clone(), self.channels.background.clone());
                tokio::task::spawn_blocking(move || {
                    shared.settle_differences(&root);
                    let analysis = shared.analysis(&root);
                    let c = evidence::coverage(&state, &analysis);
                    let mut text = format!("Adopted declarations cite {} of {} entry points and {} of {} functions with an observable outcome. No test of the import confirmed them.", c.entries.0, c.entries.1, c.behaviours.0, c.behaviours.1);
                    if !c.open.is_empty() {
                        text.push_str(&format!("\nNot cited yet: {}", c.open.iter().take(12).cloned().collect::<Vec<_>>().join("; ")));
                    }
                    let _ = sender.send(Background::ImportCoverage(text));
                });
            }
        }
    }

    /// Writes the open progress again from the state as it is now.
    pub(super) fn refresh_import(&mut self) {
        let running = self.importing();
        let Some(Overlay::Viewer(viewer)) = &mut self.dialogs.overlay else { return };
        if viewer.purpose != Purpose::ImportProgress {
            return;
        }
        if let Some(state) = self.shared.ctx.import.peek() {
            let (lines, actions) = progress(&state, running, self.screens.import_coverage.as_deref(), &self.look.theme);
            viewer.set_lines(lines);
            viewer.actions = actions;
        }
    }

    pub(super) fn import_read(&mut self, result: Background) {
        match result {
            Background::ImportCoverage(text) => {
                self.screens.import_coverage = Some(text);
                self.refresh_import();
            }
            Background::ImportPreview(root, found) => {
                // The user can close the dialog before the end of the read.
                if matches!(&self.dialogs.overlay, Some(Overlay::Busy(_))) {
                    self.dialogs.overlay = Some(preview(&root, found, self.shared.config.judge.url.as_deref(), &self.look.theme));
                }
            }
            _ => {}
        }
    }

    pub(super) fn preview_import(&mut self, root: PathBuf) {
        self.dialogs.overlay = Some(Overlay::Busy(super::overlay::Busy { title: "Import".into(), text: format!("Reading {}", short_path(&root)), since: std::time::Instant::now() }));
        let (sender, hidden) = (self.channels.background.clone(), self.shared.config.deny_read.clone());
        tokio::task::spawn_blocking(move || {
            let found = piton_chat_core::import::preview(&root, &hidden);
            let _ = sender.send(Background::ImportPreview(root, found));
        });
    }

    /// Downloads the grammars that the preview named, and reads the project
    /// again with them.
    fn get_grammars(&mut self, root: PathBuf) {
        if self.shared.config.web.mode == piton_chat_core::web::Mode::Off {
            self.dialogs.overlay = None;
            self.error("Web access is off in the settings, so no parser can come. The import works without it.");
            return;
        }
        self.dialogs.overlay = Some(Overlay::Busy(super::overlay::Busy { title: "Import".into(), text: "Getting the parsers".into(), since: std::time::Instant::now() }));
        let (sender, hidden) = (self.channels.background.clone(), self.shared.config.deny_read.clone());
        tokio::spawn(async move {
            let (place, denied) = (root.clone(), hidden.clone());
            let wanted = tokio::task::spawn_blocking(move || piton_chat_core::import::preview(&place, &denied).grammars).await.unwrap_or_default();
            let failed = piton_chat_core::import::grammars::fetch(&wanted).await;
            let _ = tokio::task::spawn_blocking(move || {
                let mut found = piton_chat_core::import::preview(&root, &hidden);
                found.text.extend(failed.iter().map(|why| format!("Not here: {why}\n")));
                let _ = sender.send(Background::ImportPreview(root, found));
            })
            .await;
        });
    }

    /// The outcomes of the dialogs of the import. Gives back the others.
    pub(super) async fn import_outcome(&mut self, outcome: Outcome) -> Option<Outcome> {
        match outcome {
            Outcome::Chosen(Purpose::ImportProject, key) if key == OTHER => self.dialogs.overlay = Some(directory(String::new(), None)),
            Outcome::Chosen(Purpose::ImportProject, key) => self.preview_import(PathBuf::from(key)),
            Outcome::Submitted(Purpose::ImportProject, value) => {
                let path = match value.trim().strip_prefix("~/").zip(std::env::var("HOME").ok()) {
                    Some((rest, home)) => PathBuf::from(home).join(rest),
                    None => self.shared.root.join(value.trim()),
                };
                match piton_compile::paths::canonicalize(&path).map_err(|e| e.to_string()).and_then(|p| piton_chat_core::import::refusal(&p).map_or(Ok(p), Err)) {
                    Ok(root) => self.preview_import(root),
                    Err(why) => self.dialogs.overlay = Some(directory(value, Some(why))),
                }
            }
            Outcome::Extra(Purpose::ImportStart(root), 'g', _) => self.get_grammars(root),
            Outcome::Extra(Purpose::ImportStart(root), 'j', _) => self.open_judge(Some(root)),
            Outcome::Extra(Purpose::ImportStart(root), key, _) => {
                self.dialogs.overlay = None;
                if self.turn.busy.is_some() {
                    self.info("The agent works now; Esc interrupts it.");
                    return None;
                }
                if root != self.shared.root {
                    // piton: CodebaseImport.routes
                    // The usual way to open a project. It writes a minimal
                    // specification where there is none.
                    let mut options = self.shared.options.clone();
                    options.root = root.clone();
                    options.resume = None;
                    self.shared.ctx.processes.stop_all();
                    self.replace_agent(options, false, false).await;
                    if self.shared.root != root {
                        return None;
                    }
                }
                self.start_import(key == 'i');
            }
            Outcome::Extra(Purpose::ImportProgress, key, _) => match key {
                'p' => self.pause_import(),
                'x' => {
                    self.dialogs.overlay = None;
                    self.cancel_import();
                }
                'r' => {
                    self.dialogs.overlay = None;
                    if self.turn.busy.is_none() {
                        self.start_import(false);
                    }
                }
                _ => {
                    self.dialogs.overlay = None;
                    self.pause_import_for_chat();
                }
            },
            other => return Some(other),
        }
        None
    }

    fn pause_import_for_chat(&mut self) {
        if self.importing() {
            self.shared.ctx.import.pause.store(true, Ordering::SeqCst);
            self.info("The import pauses after the current area. Your messages reach the author now, such as a correction, an answer to a question or a subject to go deeper into.");
        } else {
            self.info("Write what you want next, such as a correction, an answer to a question, a subject to go deeper into, or what is left to import.");
        }
    }

    fn start_import(&mut self, index: bool) {
        if self.shared.ctx.piton.is_none() {
            self.error("This directory has no Piton specification, and none can be written here.");
            return;
        }
        self.screens.import_coverage = None;
        self.launch(super::Work::Import { index, compare: false });
    }

    /// Implementation, Compare against spec.
    // piton: CodeComparison.routes
    pub(super) fn compare_command(&mut self) {
        if self.turn.busy.is_some() {
            self.info("The comparison waits for the agent; Esc interrupts it.");
            return;
        }
        if self.shared.ctx.piton.is_none() || !piton_chat_core::workflow::has_declarations(&self.shared.root) {
            self.error("This project has no specification to compare with. Project, Import writes one from the code.");
            return;
        }
        self.screens.import_coverage = None;
        self.launch(super::Work::Import { index: false, compare: true });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn press(overlay: &mut Overlay, code: KeyCode) -> Outcome {
        overlay.on_key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    /// A fresh copy of the fixture of piton-chat-core without a
    /// specification, as the import tests of that crate make it.
    fn takeaway(name: &str) -> std::path::PathBuf {
        fn copy(from: &std::path::Path, to: &std::path::Path) {
            std::fs::create_dir_all(to).unwrap();
            for entry in std::fs::read_dir(from).unwrap().flatten() {
                let target = to.join(entry.file_name());
                if entry.path().is_dir() {
                    if entry.file_name() != "target" {
                        copy(&entry.path(), &target);
                    }
                } else {
                    std::fs::copy(entry.path(), target).unwrap();
                }
            }
        }
        let root = std::env::temp_dir().join(format!("piton-import-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        copy(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../piton-chat-core/fixtures/takeaway"), &root);
        // A file that nobody committed is evidence, and a secret is not.
        std::fs::write(root.join("NOTES.txt"), "Ask Ida about the printer.\n").unwrap();
        std::fs::write(root.join(".env"), "COURIER_TOKEN=abc\n").unwrap();
        piton_compile::paths::canonicalize(&root).unwrap()
    }

    fn shown(overlay: &Overlay) -> String {
        match overlay {
            Overlay::Viewer(v) => v.lines.iter().map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect::<String>() + "\n").collect(),
            _ => panic!("not a viewer"),
        }
    }

    // piton: CodebaseImport.interface
    #[test]
    fn the_preview_shows_the_scope_and_one_key_starts() {
        let root = takeaway("preview");
        let read = || piton_chat_core::import::preview(&root, &[]);
        let mut overlay = preview(&root, read(), None, &Theme::named("plain"));
        assert!(shown(&overlay).contains("Languages: rust 8"), "{}", shown(&overlay));
        assert!(shown(&overlay).contains("Limit: "));
        for code in [KeyCode::Enter, KeyCode::Char('s')] {
            assert!(matches!(press(&mut overlay, code), Outcome::Extra(Purpose::ImportStart(r), 's', _) if r == root));
        }
        assert!(matches!(press(&mut overlay, KeyCode::Esc), Outcome::Close));
        assert!(!root.join(".piton").exists() && !root.join("spec").exists(), "the preview wrote into the project");
        // A state that cannot be read gives the reason and no start.
        let mut damaged = preview(&root, piton_chat_core::import::Preview { state: Err("the state is damaged".into()), ..read() }, None, &Theme::named("plain"));
        assert!(shown(&damaged).contains("the state is damaged"));
        assert!(matches!(press(&mut damaged, KeyCode::Enter), Outcome::Stay));
        // The preview names each site before something goes there or comes
        // from there.
        let mut offers = preview(&root, piton_chat_core::import::Preview { grammars: piton_source::grammars::CATALOGUE.iter().take(2).collect(), ..read() }, Some("http://localhost:8000"), &Theme::named("plain"));
        assert!(shown(&offers).contains("no parser for Java, Ruby yet. It can download them from github.com"), "{}", shown(&offers));
        assert!(shown(&offers).contains("decision model at http://localhost:8000"));
        assert!(matches!(press(&mut offers, KeyCode::Char('j')), Outcome::Extra(Purpose::ImportStart(_), 'j', _)));
        assert!(matches!(press(&mut offers, KeyCode::Char('g')), Outcome::Extra(Purpose::ImportStart(_), 'g', _)));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_progress_shows_areas_questions_and_the_controls_of_now() {
        let mut state = State::default();
        for (id, at) in [("orders", AreaState::Adopted), ("refunds", AreaState::Discovered)] {
            state.areas.push(piton_chat_core::import::state::Area { id: id.into(), title: id.into(), state: at, ..Default::default() });
        }
        state.questions.push(piton_chat_core::import::state::Question { id: "q1".into(), area: None, text: "Which rule?".into(), ..Default::default() });
        let theme = Theme::named("plain");
        let keys = |running| progress(&state, running, None, &theme).1.iter().map(|a| a.key).collect::<String>();
        assert_eq!((keys(true), keys(false)), ("pxt".into(), "rt".into()));
        let (lines, _) = progress(&state, false, None, &theme);
        let mut viewer = Viewer::new("Import", lines);
        viewer.purpose = Purpose::ImportProgress;
        let text = shown(&Overlay::Viewer(viewer));
        assert!(text.contains("1 of 2 areas adopted") && text.contains("defect: Which rule?"), "{text}");
    }
}
