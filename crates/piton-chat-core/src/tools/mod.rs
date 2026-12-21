//! The tools of the agent.
//!
//! A tool is a Rust type that implements [`Tool`]. A program that embeds
//! the harness can register its own tools next to the built-in ones.
//! Each tool tells whether it only reads. The agent runs the calls of
//! read-only tools in parallel, and the other calls one at a time.

pub mod files;
pub mod guidance;
pub mod overrides;
pub mod piton;
pub mod shell;
pub mod skills;
pub mod docs;
pub mod web;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::Value;

use crate::permissions::Action;
use crate::provider::{BoxFuture, ToolSpec};
use piton_source::process::{Cancel, Processes};

/// What a tool call gives back.
#[derive(Debug, Clone, Default)]
pub struct ToolOutput {
    /// The text that the model sees.
    pub content: String,
    pub is_error: bool,
    /// One line for the transcript and the activity list.
    pub summary: String,
    /// Files that the result shows, with their revisions.
    pub observed: Vec<(String, String)>,
    /// Files that the call changed, with diffs, for the UI.
    pub changes: Vec<piton_source::edit::FileChange>,
    /// The full text, when `content` holds only a part of it, for recall.
    pub full: Option<String>,
    /// Files, relative to the root, that changed outside the edit tool,
    /// such as by a command. Earlier results of them are out of date.
    pub invalidated: Vec<String>,
    /// An event of the harness that the result reports, such as
    /// `stale-edit`, with its subject. The agent adds the recovery.
    pub event: Option<(String, String)>,
    /// The exit status of each check of a command, by its order, where the
    /// shell gave it.
    pub statuses: Vec<(usize, i32)>,
    /// True when the user stopped the command.
    pub cancelled: bool,
}

impl ToolOutput {
    pub fn ok(summary: impl Into<String>, content: impl Into<String>) -> ToolOutput {
        ToolOutput { content: content.into(), summary: summary.into(), ..Default::default() }
    }

    pub fn error(summary: impl Into<String>, content: impl Into<String>) -> ToolOutput {
        ToolOutput { content: content.into(), summary: summary.into(), is_error: true, ..Default::default() }
    }
}

/// The revision of each file that the agent saw, by absolute path. `None`
/// means that the agent saw that there is no file.
pub type Seen = Arc<Mutex<BTreeMap<PathBuf, Option<String>>>>;

/// What all tools share in one session.
pub struct ToolContext {
    pub root: PathBuf,
    pub processes: Processes,
    pub seen: Seen,
    /// Files that the agent saw only in part.
    pub partial: Arc<Mutex<std::collections::BTreeSet<PathBuf>>>,
    pub index: piton_source::index::Index,
    /// Environment variables that commands do not get.
    pub env_remove: Vec<String>,
    /// Values to redact from tool output.
    pub secret_values: Vec<String>,
    pub output_limit: usize,
    pub command_timeout: u64,
    pub deny_read: Vec<String>,
    /// The checks that the project file names.
    pub checks: Vec<crate::checks::ProjectCheck>,
    /// The Piton tools, when the project has specifications.
    pub piton: Option<Arc<piton_dev::tools::Tools>>,
    pub skills: Vec<skills::Skill>,
    /// The full text of earlier results, for `recall`. The agent fills it.
    pub recall: Arc<Mutex<BTreeMap<String, Recalled>>>,
    /// The output lines of a command while it runs, for the display.
    pub progress: Mutex<Option<tokio::sync::mpsc::UnboundedSender<String>>>,
    /// The project instruction files.
    pub instructions: crate::instructions::Instructions,
    /// The facts of the project card. The first call finds them.
    pub facts: std::sync::OnceLock<crate::card::Facts>,
    /// Deliver scoped instruction files with tool results.
    pub scoped_instructions: bool,
    /// Show the changed source after an edit.
    pub edit_context: bool,
    /// Extract errors and a tail from command output.
    pub command_digest: bool,
    /// The confinement of commands now. The agent sets it for the
    /// implementation context.
    pub confine: Mutex<Option<shell::Confinement>>,
    /// The web research of the session, shared by both contexts.
    pub web: Arc<crate::web::Research>,
    /// The pages that web_fetch gave in the current context, to know a
    /// repeated read. A change of context empties it.
    pub web_seen: Arc<Mutex<std::collections::HashSet<String>>>,
    /// The role of the context whose tools run, for role-scoped guidance.
    pub role: Mutex<crate::guidance::Role>,
    /// The effective guidance library of the session: the library of the
    /// user and the profile, with the guidance of the project. See
    /// [`crate::guidance`].
    pub guidance: crate::guidance::Shared,
    /// The library of the user and the profile, without the project. A
    /// reload of the project guidance starts from it.
    pub guidance_base: Arc<crate::guidance::Library>,
    /// The fingerprint of the project guidance files at the last load.
    pub guidance_files: Mutex<String>,
    /// The knowledge tree of the session.
    pub tree: Arc<crate::tree::Keeper>,
    /// The guidance that guidance_query gave, in order, for inspection.
    pub retrieved: Arc<Mutex<Vec<String>>>,
    /// The import of existing software into the specification.
    pub import: Arc<crate::import::Shared>,
}

impl ToolContext {
    /// The facts of the project card.
    /// The effective guidance library now.
    pub fn library(&self) -> Arc<crate::guidance::Library> {
        self.guidance.get()
    }

    /// Loads the guidance of the project again when its files changed.
    /// Returns true when the library changed.
    // piton: ContextInspector.updates
    pub fn reload_guidance(&self) -> bool {
        let fingerprint = crate::guidance::project_files_fingerprint(&self.root);
        {
            let mut last = self.guidance_files.lock().unwrap();
            if *last == fingerprint {
                return false;
            }
            *last = fingerprint;
        }
        let mut library = self.guidance_base.with_project(&self.root);
        library.recommend(&crate::guidance::Signals::project(crate::guidance::Role::Implementer, self, ""));
        self.guidance.set(library);
        true
    }

    pub fn facts(&self) -> &crate::card::Facts {
        self.facts.get_or_init(|| crate::card::facts(&self.root))
    }

    pub fn new(root: &Path) -> ToolContext {
        let root = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
        let workspace = piton_dev::Workspace::open(&root);
        let piton = workspace.has_specifications().then(|| Arc::new(piton_dev::tools::Tools::new(&root)));
        ToolContext {
            index: piton_source::index::Index::new(&root),
            skills: skills::discover(&root),
            root,
            processes: Processes::default(),
            seen: Arc::new(Mutex::new(BTreeMap::new())),
            partial: Arc::new(Mutex::new(std::collections::BTreeSet::new())),
            env_remove: Vec::new(),
            secret_values: Vec::new(),
            output_limit: 30_000,
            command_timeout: 120,
            deny_read: Vec::new(),
            checks: Vec::new(),
            piton,
            recall: Arc::new(Mutex::new(BTreeMap::new())),
            progress: Mutex::new(None),
            instructions: crate::instructions::Instructions::default(),
            facts: std::sync::OnceLock::new(),
            scoped_instructions: true,
            edit_context: true,
            command_digest: true,
            confine: Mutex::new(None),
            web: Arc::new(crate::web::Research::default()),
            web_seen: Default::default(),
            role: Mutex::new(crate::guidance::Role::Author),
            guidance: crate::guidance::Shared::new(crate::guidance::Library::bundled().unwrap_or_else(crate::guidance::Library::empty)),
            guidance_base: Arc::new(crate::guidance::Library::bundled().unwrap_or_else(crate::guidance::Library::empty)),
            guidance_files: Mutex::new(String::new()),
            tree: Default::default(),
            retrieved: Default::default(),
            import: Default::default(),
        }
    }

    /// A path relative to the root, with forward slashes, or the absolute
    /// path when it is outside.
    pub fn display(&self, path: &Path) -> String {
        match path.strip_prefix(&self.root) {
            Ok(relative) if relative.as_os_str().is_empty() => ".".into(),
            Ok(relative) => relative.to_string_lossy().replace('\\', "/"),
            Err(_) => path.display().to_string(),
        }
    }

    pub fn resolve(&self, path: &str) -> Result<PathBuf, String> {
        let path = expand_home(path);
        piton_source::edit::resolve(&self.root, Path::new(&path), true)
    }

    /// True for a path outside the project. A path that a link inside the
    /// project leads out of the project is outside too.
    pub fn is_outside(&self, path: &Path) -> bool {
        !path.starts_with(&self.root) || !real_path(path).starts_with(&self.root)
    }

    /// True for a sensitive file, by its name or by the file that a link
    /// leads to.
    pub fn is_sensitive(&self, path: &Path) -> bool {
        crate::permissions::is_sensitive(&path.to_string_lossy()) || crate::permissions::is_sensitive(&real_path(path).to_string_lossy())
    }

    pub fn is_denied(&self, path: &Path) -> bool {
        let relative = self.display(path);
        self.deny_read.iter().any(|pattern| {
            globset::Glob::new(pattern).map(|glob| glob.compile_matcher().is_match(&relative)).unwrap_or(false)
        })
    }

    /// Clips and redacts text for the model. When the redaction changed
    /// the text, a note says so: an edit must not use redacted text.
    pub fn finish_text(&self, text: &str) -> String {
        let redacted = crate::secrets::redact(text, &self.secret_values);
        let text = if redacted != text {
            format!(
                "{redacted}\n[The harness replaced values that look like credentials with [REDACTED]. The file has the real values: an edit whose `old` text holds [REDACTED] does not match.]"
            )
        } else {
            redacted
        };
        if text.len() <= self.output_limit {
            return text;
        }
        let head = self.output_limit * 2 / 3;
        let tail = self.output_limit - head;
        let mut start = head;
        while !text.is_char_boundary(start) {
            start -= 1;
        }
        let mut end = text.len() - tail;
        while !text.is_char_boundary(end) {
            end += 1;
        }
        format!(
            "{}\n\n[{} bytes omitted from the middle. Ask for a narrower range or a search to see them.]\n\n{}",
            &text[..start],
            end - start,
            &text[end..]
        )
    }

    /// Records a full observation of a file.
    pub fn observe(&self, path: &Path, revision: Option<String>) {
        self.seen.lock().unwrap().insert(path.to_path_buf(), revision);
        self.partial.lock().unwrap().remove(path);
    }

    /// Records an observation of a part of a file, such as a range or a
    /// symbol. It permits a `replace`, whose `old` text must still match,
    /// but not a `write` of the whole file.
    pub fn observe_part(&self, path: &Path, revision: String) {
        let mut seen = self.seen.lock().unwrap();
        let full = seen.get(path).is_some_and(|known| known.as_ref() == Some(&revision)) && !self.partial.lock().unwrap().contains(path);
        if !full {
            seen.insert(path.to_path_buf(), Some(revision));
            self.partial.lock().unwrap().insert(path.to_path_buf());
        }
    }

    /// True for a file whose text a search must not show. deny_read or the
    /// sensitivity of the file hides it.
    // piton: Chat.tools
    pub fn hides(&self, relative: &str) -> bool {
        self.is_sensitive(&self.root.join(relative)) || self.denies(relative)
    }

    /// True for a file that a list must not show: deny_read covers it. A
    /// list shows the name of a sensitive file, not its text.
    pub fn denies(&self, relative: &str) -> bool {
        !self.deny_read.is_empty() && self.is_denied(&self.root.join(relative))
    }
}

/// The real path of a file that can be absent: the deepest ancestor that
/// exists, with its links resolved, and the rest of the path below it. A
/// link that leads to an absent file is followed as well.
pub fn real_path(path: &Path) -> PathBuf {
    let mut base = path.to_path_buf();
    let mut rest: Vec<std::ffi::OsString> = Vec::new();
    // A limit stops a loop of links.
    for _ in 0..40 {
        if let Ok(real) = base.canonicalize() {
            return rest.iter().rev().fold(real, |out, part| out.join(part));
        }
        if let Ok(target) = std::fs::read_link(&base) {
            base = match base.parent() {
                Some(parent) => parent.join(target),
                None => target,
            };
            continue;
        }
        match (base.file_name().map(|n| n.to_os_string()), base.parent()) {
            (Some(name), Some(parent)) => {
                rest.push(name);
                base = parent.to_path_buf();
            }
            _ => break,
        }
    }
    path.to_path_buf()
}

fn expand_home(path: &str) -> String {
    match (path.strip_prefix("~/"), std::env::var("HOME")) {
        (Some(rest), Ok(home)) => format!("{home}/{rest}"),
        _ => path.to_string(),
    }
}

pub trait Tool: Send + Sync {
    fn spec(&self) -> ToolSpec;

    /// True when the tool never changes a file or runs a command.
    fn read_only(&self) -> bool;

    /// The action that needs permission, if any. An error refuses the
    /// call before it runs.
    fn action(&self, _ctx: &ToolContext, _input: &Value) -> Result<Option<Action>, String> {
        Ok(None)
    }

    fn run<'a>(&'a self, ctx: &'a ToolContext, input: &'a Value, cancel: &'a Cancel) -> BoxFuture<'a, ToolOutput>;
}

/// The tools of a session, in a stable order. A stable order keeps the
/// cached prefix stable.
#[derive(Default)]
pub struct Registry {
    tools: Vec<Arc<dyn Tool>>,
}

impl Registry {
    /// The built-in tools. The Piton read tools are present only in a
    /// project with specifications. The agent selects the tools of each
    /// context.
    pub fn builtin(ctx: &ToolContext) -> Registry {
        let mut registry = Registry::default();
        registry.add(Arc::new(files::List));
        registry.add(Arc::new(files::Search));
        registry.add(Arc::new(files::Read));
        registry.add(Arc::new(files::Outline));
        registry.add(Arc::new(files::FindSymbol));
        registry.add(Arc::new(files::Edit));
        registry.add(Arc::new(shell::Run));
        registry.add(Arc::new(shell::Process));
        registry.add(Arc::new(Recall));
        registry.add(Arc::new(docs::Docs));
        registry.add(Arc::new(web::WebSearch));
        registry.add(Arc::new(web::WebFetch));
        registry.add(Arc::new(web::WebFind));
        registry.add(Arc::new(guidance::GuidanceSearch));
        registry.add(Arc::new(guidance::GuidanceQuery));
        if !ctx.skills.is_empty() {
            registry.add(Arc::new(skills::LoadSkill));
        }
        if ctx.piton.is_some() {
            for definition in piton_dev::tools::definitions() {
                registry.add(Arc::new(piton::PitonTool { definition }));
            }
        }
        // The agent offers these only when the workflow is on.
        registry.add(Arc::new(piton::Workflow::transition()));
        registry.add(Arc::new(piton::Workflow::repair()));
        registry.add(Arc::new(piton::Workflow::back()));
        registry.add(Arc::new(piton::Harnessed(crate::brief::Brief::tool_spec)));
        registry.add(Arc::new(piton::Harnessed(crate::review::tool_spec)));
        registry.add(Arc::new(piton::Harnessed(crate::memory::tool_spec)));
        registry.add(Arc::new(piton::Harnessed(crate::accounting::tool_spec)));
        registry.add(Arc::new(crate::import::Evidence));
        registry.add(Arc::new(piton::Harnessed(crate::import::update_spec)));
        registry.add(Arc::new(piton::Harnessed(crate::import::adopt_spec)));
        registry
    }

    pub fn add(&mut self, tool: Arc<dyn Tool>) {
        let name = tool.spec().name;
        self.tools.retain(|t| t.spec().name != name);
        self.tools.push(tool);
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools.iter().find(|tool| tool.spec().name == name).cloned()
    }

    pub fn specs(&self) -> Vec<ToolSpec> {
        self.tools.iter().map(|tool| tool.spec()).collect()
    }

    pub fn names(&self) -> Vec<(String, bool)> {
        self.tools.iter().map(|tool| (tool.spec().name, tool.read_only())).collect()
    }
}

/// The full text of an earlier result, and the files that it showed.
#[derive(Debug, Clone, Default)]
pub struct Recalled {
    pub text: String,
    pub paths: Vec<String>,
}

/// `recall`: the full text of an earlier result that a compaction stubbed.
pub struct Recall;

impl Tool for Recall {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "recall".into(),
            description: "Show the full output of an earlier tool result again, by its id. Use it when a stub replaced an output that you still need. The output is as it was when that call ran: for a file that changed since, read the file instead.".into(),
            schema: serde_json::json!({"type": "object", "properties": {"id": {"type": "string", "description": "The result id, such as r12."}}, "required": ["id"]}),
        }
    }

    fn read_only(&self) -> bool {
        true
    }

    fn run<'a>(&'a self, ctx: &'a ToolContext, input: &'a Value, _cancel: &'a Cancel) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let id = input.get("id").and_then(Value::as_str).unwrap_or("").trim().trim_matches(['[', ']']).to_string();
            let found = ctx.recall.lock().unwrap().get(&id).cloned();
            match found {
                Some(found) if found.paths.iter().any(|p| ctx.hides(p)) => {
                    ToolOutput::error(format!("recall {id}"), format!("{id} shows a sensitive file or a file that the deny_read list of the configuration now hides"))
                }
                Some(found) => ToolOutput::ok(
                    format!("recall {id}"),
                    format!("[The output of {id} as it was when that call ran.]\n{}", ctx.finish_text(&found.text)),
                ),
                None => ToolOutput::error(format!("recall {id}"), format!("no result with id `{id}` in this session")),
            }
        })
    }
}

/// Reads a string argument.
pub fn arg<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input.get(key).and_then(Value::as_str)
}

pub fn arg_u64(input: &Value, key: &str) -> Option<u64> {
    input.get(key).and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
}

pub fn arg_bool(input: &Value, key: &str) -> Option<bool> {
    input.get(key).and_then(|v| v.as_bool().or_else(|| v.as_str().map(|s| s == "true")))
}

#[cfg(all(test, unix))]
mod path_tests {
    use super::*;

    fn project(name: &str) -> (PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("piton-chat-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("project");
        let outside = base.join("outside");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        (root, outside)
    }

    // piton: Chat.permissions
    #[test]
    fn a_link_out_of_the_project_is_outside() {
        let (root, outside) = project("link");
        std::fs::write(outside.join("a.txt"), "x").unwrap();
        std::os::unix::fs::symlink(&outside, root.join("out")).unwrap();
        std::os::unix::fs::symlink(outside.join("absent.txt"), root.join("dangling")).unwrap();
        std::fs::create_dir_all(outside.join(".ssh")).unwrap();
        std::os::unix::fs::symlink(outside.join(".ssh"), root.join("keys")).unwrap();
        let ctx = ToolContext::new(&root);
        std::fs::create_dir_all(root.join("src")).unwrap();
        for inside in ["src", "src/new.rs", "new/dir/file.rs"] {
            assert!(!ctx.is_outside(&ctx.resolve(inside).unwrap()), "{inside}");
        }
        for path in ["out/a.txt", "out/new.txt", "out/new/dir/file.txt", "dangling"] {
            assert!(ctx.is_outside(&ctx.resolve(path).unwrap()), "{path}");
        }
        assert!(ctx.is_sensitive(&ctx.resolve("keys/config").unwrap()));
        assert!(!ctx.is_sensitive(&ctx.resolve("src/new.rs").unwrap()));
        let _ = std::fs::remove_dir_all(root.parent().unwrap());
    }

    #[tokio::test]
    async fn search_does_not_show_a_sensitive_file() {
        let (root, _) = project("sensitive");
        std::fs::write(root.join(".env"), "TOKEN=needle\n").unwrap();
        std::fs::write(root.join("server.pem"), "needle\n").unwrap();
        std::fs::write(root.join("main.rs"), "// needle\n").unwrap();
        let ctx = ToolContext::new(&root);
        assert!(ctx.hides(".env") && ctx.hides("server.pem") && !ctx.hides("main.rs"));
        let found = files::Search.run(&ctx, &serde_json::json!({"pattern": "needle"}), &Cancel::new()).await;
        assert!(found.content.contains("main.rs"), "{}", found.content);
        assert!(!found.content.contains(".env") && !found.content.contains("server.pem"), "{}", found.content);
        let _ = std::fs::remove_dir_all(root.parent().unwrap());
    }
}
