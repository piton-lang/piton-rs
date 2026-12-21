//! The Spec menu and `/spec`: the tools of Piton for the specification, and
//! `/build spec`. No model takes part in them.

// piton: SpecificationTools

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use piton_source::edit::FileChange;
use serde_json::{json, Value};

use super::overlay::{self, Entry, Extra, Outcome, Overlay, Picker, Purpose};
use super::{clipboard, markdown, panels, text, App, Background};

/// What a list of findings holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Errors,
    Unused,
}

/// An error, or a part that nothing reaches.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub file: String,
    pub line: Option<usize>,
    pub text: String,
}

/// What a tool found or did.
pub enum Report {
    Found(Kind, Result<Vec<Finding>, String>),
    Formatted(Vec<FileChange>),
    Built(Result<String, String>),
    /// A declaration in full, or its slice for the clipboard.
    Read(String, Result<String, String>),
    Copied(String, Result<String, String>),
}

const CHECKING: &str = "Check for errors";
const REACHING: &str = "Find unused parts";
const FORMATTING: &str = "Format every file";
const BUILDING: &str = "Build spec";

impl App {
    /// Whether the project has a specification for the tools.
    pub(super) fn specified(&self) -> bool {
        self.shared.ctx.piton.is_some() && self.shared.root.join("piton.config.pi").is_file()
    }

    /// Runs a tool in the background, behind a dialog that says so.
    fn work(&mut self, title: &str, doing: &str, work: impl FnOnce(&Path) -> Report + Send + 'static) {
        self.dialogs.overlay = Some(Overlay::Busy(overlay::Busy { title: title.into(), text: doing.into(), since: Instant::now() }));
        let (root, sender) = (self.shared.root.clone(), self.channels.background.clone());
        tokio::task::spawn_blocking(move || {
            let _ = sender.send(Background::Specification(work(&root)));
        });
    }

    fn author_works(&mut self) -> bool {
        if self.turn.busy.is_some() {
            self.info("The author still works on the specification. Do this when the turn ends, or press Esc to interrupt it.");
        }
        self.turn.busy.is_some()
    }

    /// The tools of `/spec`. False when the argument names none of them.
    // piton: SpecificationTools.commands
    pub(super) fn spec_tool(&mut self, name: &str) -> bool {
        if !matches!(name, "browse" | "check" | "unused" | "format" | "build") {
            return false;
        }
        let Some(tools) = self.shared.ctx.piton.clone().filter(|_| self.specified()) else {
            self.info("This project has no Piton specification yet. Describe what you want first.");
            return true;
        };
        match name {
            "browse" => self.toggle_panel(panels::Kind::Specification, true),
            "check" => self.work(CHECKING, "Reading the specification", move |root| Report::Found(Kind::Errors, Ok(errors(tools.all_errors(), root)))),
            "unused" => self.work(REACHING, "Following the specification from its entry", |root| Report::Found(Kind::Unused, unused(root))),
            "format" if !self.author_works() => self.work(FORMATTING, "Formatting", |root| Report::Formatted(format(root))),
            "build" if !self.author_works() => self.work(BUILDING, "Compiling the specification", move |root| {
                let errors = errors(tools.all_errors(), root);
                if errors.is_empty() {
                    Report::Built(build(root))
                } else {
                    Report::Found(Kind::Errors, Ok(errors))
                }
            }),
            _ => {}
        }
        true
    }

    pub(super) fn spec_report(&mut self, report: Report) {
        // The user can close the dialog before the end. A list then stays
        // away, but the result of a change still shows.
        let waited = matches!(&self.dialogs.overlay, Some(Overlay::Busy(b)) if [CHECKING, REACHING, FORMATTING, BUILDING].contains(&b.title.as_str()));
        if waited {
            self.dialogs.overlay = None;
        }
        match report {
            Report::Found(kind, Ok(found)) if waited => self.show_findings(kind, found),
            Report::Found(_, Err(why)) if waited => self.error(why),
            Report::Found(..) => {}
            Report::Formatted(changes) if changes.is_empty() => self.info("Every file has the standard format already."),
            Report::Formatted(changes) => {
                let files: Vec<String> = changes.iter().map(|c| c.path.clone()).collect();
                let note = format!("Session note: the user ran piton format, which changed {}. Read a file again before you change it.", files.join(", "));
                let agent = self.agent.clone();
                tokio::spawn(async move { agent.lock().await.add_note(note) });
                let count = text::plural(files.len(), "file");
                self.record_edit("Format every file of the specification".into(), "format", count, changes);
            }
            Report::Built(Ok(said)) => self.info(said),
            Report::Built(Err(why)) => self.error(format!("The specification was not built. {why}")),
            Report::Read(name, Ok(full)) if self.dialogs.overlay.is_none() => {
                let width = (self.layout.areas.transcript.width as usize).clamp(60, 120).saturating_sub(6);
                let mut viewer = overlay::Viewer::new(format!("Specification › {name}"), markdown::render(&full, width, &self.look.theme));
                viewer.back = self.sheet_open();
                viewer.wide = true;
                self.dialogs.overlay = Some(Overlay::Viewer(viewer));
            }
            Report::Read(_, Ok(_)) => {}
            Report::Copied(name, Ok(slice)) => {
                clipboard::copy(&slice);
                self.info(format!("Copied {name} with all that it uses: {}.", text::plural(slice.lines().count(), "line")));
            }
            Report::Read(_, Err(why)) | Report::Copied(_, Err(why)) => self.error(why),
        }
    }

    /// Shows the findings by file, or says that there are none.
    // piton: SpecificationTools.findings
    fn show_findings(&mut self, kind: Kind, found: Vec<Finding>) {
        if found.is_empty() {
            return self.info(match kind {
                Kind::Errors => "The specification has no errors.",
                Kind::Unused => "Nothing is unused: the entry reaches every part of the specification.",
            });
        }
        let entries = found
            .iter()
            .enumerate()
            .map(|(n, f)| Entry { key: n.to_string(), label: f.text.clone(), detail: f.line.map(|l| format!("line {l}")).unwrap_or_default(), group: f.file.clone(), ..Entry::default() })
            .collect();
        let (title, hint, give) = match kind {
            Kind::Errors => ("Errors", "Enter opens the file.", "have the author correct all"),
            Kind::Unused => ("Unused parts", "The entry does not reach these, so no build has them. Enter opens the file.", "ask the author what to do"),
        };
        let mut picker = Picker::new(format!("{title} · {}", found.len()), Purpose::SpecFindings(kind), entries);
        picker.hint = hint.into();
        picker.extras = vec![Extra { key: 'f', name: give }];
        self.screens.spec_findings = found;
        self.dialogs.overlay = Some(Overlay::Picker(picker));
    }

    pub(super) fn spec_outcome(&mut self, outcome: Outcome) -> Option<Outcome> {
        match outcome {
            Outcome::Chosen(Purpose::SpecFindings(_), key) => {
                self.dialogs.overlay = None;
                let finding = key.parse().ok().and_then(|n: usize| self.screens.spec_findings.get(n).cloned())?;
                self.open_at(&finding.file, finding.line);
            }
            Outcome::Extra(Purpose::SpecFindings(kind), _, _) => {
                self.dialogs.overlay = None;
                if !self.author_works() {
                    self.start_turn(request(kind, &self.screens.spec_findings));
                }
            }
            other => return Some(other),
        }
        None
    }

    fn open_at(&mut self, file: &str, line: Option<usize>) {
        self.requests.edit = Some(self.shared.root.join(file));
        self.requests.edit_line = line;
    }

    /// The keys of the browser on a declaration. False for another key.
    // piton: SpecificationTools.browser
    pub(super) fn declaration_key(&mut self, pressed: char, key: &str) -> bool {
        let Some(tools) = self.shared.ctx.piton.clone() else { return false };
        let (file, name) = key.split_once('#').unwrap_or((key, key));
        let (target, name) = (key.to_string(), name.to_string());
        let (root, sender) = (self.shared.root.clone(), self.channels.background.clone());
        match pressed {
            'e' => {
                let line = line_of(&root, file, &name);
                self.open_at(file, line);
            }
            'r' => {
                tokio::task::spawn_blocking(move || {
                    let full = tools.call("piton_query", &json!({"target": target, "resolved": true}));
                    let _ = sender.send(Background::Specification(Report::Read(name, full)));
                });
            }
            'c' => {
                tokio::task::spawn_blocking(move || {
                    let _ = sender.send(Background::Specification(Report::Copied(name, piton(&root, &["slice", &target]))));
                });
            }
            _ => return false,
        }
        true
    }
}

/// The message that gives the findings to the author.
fn request(kind: Kind, found: &[Finding]) -> String {
    /// More than these do not help the author, which has the tools.
    const SHOWN: usize = 60;
    let mut list: Vec<String> = found.iter().take(SHOWN).map(|f| format!("- {}{}: {}", f.file, f.line.map(|l| format!(":{l}")).unwrap_or_default(), f.text)).collect();
    if found.len() > SHOWN {
        list.push(format!("- and {} more", found.len() - SHOWN));
    }
    let list = list.join("\n");
    match kind {
        Kind::Errors => format!("The specification does not build. Correct every error.\n\n{list}"),
        Kind::Unused => format!("The entry of the specification does not reach these parts. Which should we connect, and where, and which should we delete? Change nothing until I answer.\n\n{list}"),
    }
}

/// The errors as findings. An error starts with its file and its line.
fn errors(found: Vec<String>, root: &Path) -> Vec<Finding> {
    found
        .into_iter()
        .map(|error| {
            let mut parts = error.splitn(3, ':');
            let at = (parts.next(), parts.next().and_then(|l| l.trim().parse::<usize>().ok()), parts.next());
            match at {
                (Some(file), Some(line), Some(said)) if root.join(file).is_file() => Finding { file: file.into(), line: (line > 0).then_some(line), text: said.trim().into() },
                _ => Finding { file: "piton.config.pi".into(), line: None, text: error },
            }
        })
        .collect()
}

/// What the entry does not reach. `piton reach` also asks the plugins.
fn unused(root: &Path) -> Result<Vec<Finding>, String> {
    let said = piton(root, &["reach", "--json"])?;
    let found: Value = serde_json::from_str(said.trim()).map_err(|e| format!("cannot read the report of piton reach: {e}"))?;
    let list = |key: &str| found[key].as_array().cloned().unwrap_or_default();
    let file = |entry: &Value| entry["file"].as_str().unwrap_or_default().to_string();
    let mut out: Vec<Finding> = list("unreachable")
        .iter()
        .map(|e| {
            let name = e["name"].as_str().unwrap_or_default().to_string();
            Finding { line: line_of(root, &file(e), &name), file: file(e), text: name }
        })
        .collect();
    out.sort_by(|a, b| a.file.cmp(&b.file));
    out.extend(list("neverImported").iter().map(|e| Finding {
        file: file(e),
        line: None,
        text: format!("The whole file: nothing imports it. {}", text::plural(e["anchors"].as_u64().unwrap_or(0) as usize, "anchor")),
    }));
    Ok(out)
}

/// The line that declares a name at the top level of a file.
fn line_of(root: &Path, file: &str, name: &str) -> Option<usize> {
    let source = std::fs::read_to_string(root.join(file)).ok()?;
    let declares = |line: &str| !line.starts_with([' ', '/']) && line.split([' ', ':', '=']).any(|word| word == name) && !line.starts_with("from ") && !line.starts_with("use ");
    source.lines().position(declares).map(|n| n + 1)
}

fn format(root: &Path) -> Vec<FileChange> {
    let (project, _) = piton_dev::Workspace::open(root).project();
    let files = piton_compile::module::sources(&project.source_root);
    let files = files.iter().filter_map(|f| f.strip_prefix(root).ok()).map(|f| f.to_string_lossy().into_owned()).collect();
    piton_chat_core::workflow::format_files(root, &files)
}

fn build(root: &Path) -> Result<String, String> {
    let said = piton(root, &["build"])?;
    let line = said.lines().rev().find(|l| l.contains("wrote") || l.starts_with('✓')).unwrap_or("").trim_start_matches('✓').trim().to_string();
    Ok(if line.is_empty() { "The specification is built.".into() } else { format!("The specification is built: {line}.") })
}

/// Runs a command of this piton in the project, and gives what it printed.
/// A build says what it did on stderr.
fn piton(root: &Path, args: &[&str]) -> Result<String, String> {
    let program: PathBuf = std::env::current_exe().map_err(|e| format!("cannot find piton: {e}"))?;
    let output = Command::new(program).args(args).current_dir(root).env("NO_COLOR", "1").stdin(Stdio::null()).output().map_err(|e| format!("cannot run piton {}: {e}", args[0]))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(if args[0] == "build" { &output.stderr } else { &output.stdout }).into_owned())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn findings_name_their_file_and_line() {
        let root = std::env::temp_dir().join(format!("piton-chat-findings-{}", std::process::id()));
        std::fs::create_dir_all(root.join("spec")).unwrap();
        std::fs::write(root.join("spec/a.pi"), "from ./b import Total\n\n// Total is here.\nexport anchor Total:\n    of: Total\n").unwrap();
        assert_eq!(line_of(&root, "spec/a.pi", "Total"), Some(4));
        assert_eq!(line_of(&root, "spec/a.pi", "Sum"), None);
        let found = errors(vec!["spec/a.pi:5: cannot read `x`: no such key".into(), "the entry is missing".into()], &root);
        assert_eq!(found[0], Finding { file: "spec/a.pi".into(), line: Some(5), text: "cannot read `x`: no such key".into() });
        assert_eq!((found[1].file.as_str(), found[1].text.as_str()), ("piton.config.pi", "the entry is missing"));
        assert!(request(Kind::Errors, &found).contains("- spec/a.pi:5: cannot read"));
        assert!(request(Kind::Unused, &found).contains("Change nothing until I answer."));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
