//! Commands and background processes.
//!
//! A command runs with `sh -c` in the project directory, in its own
//! process group. Its environment does not have the credential variables. A
//! cancel or a timeout stops the whole group. In the specification phase
//! of a Piton project, a [`Confinement`] makes the project read-only to the
//! command, except the specification. Else the commands are not in a
//! sandbox.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{json, Value};

use super::{arg, arg_bool, arg_u64, Tool, ToolContext, ToolOutput};
use crate::permissions::Action;
use crate::provider::{BoxFuture, ToolSpec};
use piton_source::process::{self, Cancel, Spec};

pub struct Run;

impl Run {
    fn spec_for(ctx: &ToolContext, input: &Value) -> Result<Spec, String> {
        let command = arg(input, "command").ok_or("`command` is required")?.to_string();
        let cwd = match arg(input, "cwd") {
            Some(dir) => ctx.resolve(dir)?,
            None => ctx.root.clone(),
        };
        if ctx.is_outside(&cwd) {
            return Err(format!("the working directory {} is outside the project", cwd.display()));
        }
        let timeout = arg_u64(input, "timeout").unwrap_or(ctx.command_timeout).clamp(1, 3600);
        // piton: ExecutionReliability.checks
        let background = arg_bool(input, "background").unwrap_or(false);
        let command = match (crate::checks::instrumented(&command, &ctx.checks).filter(|_| !background), bash()) {
            (Some(script), Some(bash)) => format!("exec {bash} -c '{}'", script.replace('\'', "'\\''")),
            _ => command,
        };
        let command = match ctx.confine.lock().unwrap().as_ref() {
            Some(confinement) => confinement.wrap(&command, &cwd),
            None => command,
        };
        Ok(Spec {
            command,
            cwd,
            timeout: Some(Duration::from_secs(timeout)),
            env_remove: ctx.env_remove.clone(),
            // The model sees a digest; recall shows up to this much.
            max_output: (ctx.output_limit * 8).max(400_000),
        })
    }
}

impl Tool for Run {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "run".into(),
            description: "Run a command with `sh -c` in the project directory and wait for it to end. It runs as the user. In a Piton project the specification, piton.config.pi and .piton/ are read-only to it when bubblewrap is available; otherwise there is no sandbox. Credential variables are removed from its environment. The result gives the exit status and the output (stdout and stderr together). Long output is shortened: on a failure you get the error lines and the end, else the start and the end; recall with the result id shows all of it. Use `tail` instead of a pipe to shorten a build or a test: a pipe can hide its exit status. Create and change files with edit, not with run. Set `background` for servers and watchers: it returns at once with an id for the process tool. Do not use it to read or search files; read, search and list are faster and show more.".into(),
            schema: json!({"type": "object", "properties": {
                "command": {"type": "string", "description": "The command line, such as `cargo test -p core parser`."},
                "timeout": {"type": "integer", "description": "Seconds before the command is stopped. Default: 120."},
                "cwd": {"type": "string", "description": "A directory inside the project. Default: the project root."},
                "tail": {"type": "integer", "description": "Show only the last N lines of the output."},
                "background": {"type": "boolean", "default": false, "description": "Start the command and return at once."}},
                "required": ["command"]}),
        }
    }

    fn read_only(&self) -> bool {
        false
    }

    fn action(&self, _ctx: &ToolContext, input: &Value) -> Result<Option<Action>, String> {
        let command = arg(input, "command").ok_or("`command` is required")?;
        Ok(Some(Action::Run { command: command.to_string() }))
    }

    fn run<'a>(&'a self, ctx: &'a ToolContext, input: &'a Value, cancel: &'a Cancel) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let spec = match Run::spec_for(ctx, input) {
                Ok(spec) => spec,
                Err(error) => return ToolOutput::error("run", error),
            };
            let short: String = arg(input, "command").unwrap_or("").chars().take(80).collect();
            let (confined, system) = ctx.confine.lock().unwrap().as_ref().map_or((false, false), |c| (true, c.system_read_only));
            if arg_bool(input, "background").unwrap_or(false) {
                let mut spec = spec;
                spec.timeout = None;
                let id = ctx.processes.start(spec);
                // A short wait shows an early failure at once.
                tokio::time::sleep(Duration::from_millis(400)).await;
                let (lines, _, outcome) = ctx.processes.read_new(id, 40).unwrap_or_default();
                let mut text = format!("Started background process {id}.\n");
                if !lines.is_empty() {
                    text.push_str(&format!("First output:\n{}\n", lines.join("\n")));
                }
                if let Some(outcome) = outcome {
                    text.push_str(&format!("It already ended: {}\n", outcome.status_line()));
                }
                return ToolOutput::ok(format!("run in background [{id}]: {short}"), ctx.finish_text(&text));
            }
            let before = snapshot(ctx);
            let progress = ctx_progress(ctx);
            let result = process::run(&spec, cancel, |line| {
                if let Some(sender) = &progress {
                    let _ = sender.send(line.to_string());
                }
            })
            .await;
            match result {
                Ok(mut outcome) => {
                    // piton: ExecutionReliability.checks
                    // The status of a check is the status of its first
                    // process, not of the filter after it.
                    let command = arg(input, "command").unwrap_or("");
                    let statuses = crate::checks::take_statuses(&mut outcome.output);
                    let mut note = None;
                    if !outcome.timed_out && !outcome.cancelled {
                        let checks: Vec<_> = crate::checks::parts_with(command, &ctx.checks).into_iter().filter(|p| p.purpose.is_check()).collect();
                        let guarded = |order: usize| checks.get(order).is_some_and(|p| p.after == crate::checks::After::Or);
                        if let Some((order, own, whole)) = statuses.iter().find(|(order, own, whole)| *own != 0 && *own != *whole && !guarded(*order)) {
                            let name = checks.get(*order).map(|p| p.text()).unwrap_or_default();
                            note = Some(format!("[The pipeline hid the failure of the check: `{name}` exited {own}, and the filter exited {whole}. The check failed. Run it without a pipe, and use `tail` to shorten the output.]"));
                            outcome.code = Some(*own);
                        } else if let Some((order, own, _)) = statuses.iter().find(|(order, own, _)| *own != 0 && !guarded(*order)).filter(|_| outcome.success()) {
                            let name = checks.get(*order).map(|p| p.text()).unwrap_or_default();
                            note = Some(format!("[A check in this command failed: `{name}` exited {own}. The commands after it exited 0.]"));
                            outcome.code = Some(*own);
                        } else if let Some((_, _, whole)) = statuses.last().filter(|(_, own, whole)| *own == 0 && *whole != 0 && outcome.code == Some(*whole)) {
                            // A filter that finds nothing does not fail a check.
                            note = Some(format!("[The check passed: it exited 0. The filter after it exited {whole}.]"));
                            outcome.code = Some(0);
                        }
                    }
                    let ambiguous = statuses.is_empty() && outcome.success() && crate::checks::is_check_in(command, &ctx.checks) && shows_compiler_error(&outcome.output);
                    if ambiguous {
                        note = Some("[Ambiguous: the command exited 0, but its output shows a compiler error, and a filter may hide the real status. It counts as failed. Run the check without a pipe.]".into());
                    }
                    let tail = arg_u64(input, "tail").map(|n| n.clamp(1, 2000) as usize);
                    let (mut text, full) = digest(ctx, &outcome, tail);
                    if system && outcome.output.contains("Read-only file system") {
                        text.push_str("\n[Auto mode ran this command confined, because its check did not know it: the file system is read-only outside the project and the temporary directory. If the command must write elsewhere, ask the user to run it, or to permit it in ask or full mode.]");
                    } else if confined && outcome.output.contains("Read-only file system") {
                        text.push_str(&format!("\n[{} the specification, piton.config.pi and .piton/ are read-only to the implementation. If the specification must change, call {}.]", crate::workflow::REFUSAL, crate::workflow::RETURN));
                    }
                    if let Some(note) = &note {
                        text.push('\n');
                        text.push_str(note);
                    }
                    let summary = if ambiguous { format!("run `{short}`: ambiguous, exit code 0 with a compiler error") } else { format!("run `{short}`: {}", outcome.status_line()) };
                    let mut output = ToolOutput::ok(summary, text);
                    output.is_error = !outcome.success() || ambiguous;
                    output.full = full;
                    output.statuses = statuses.iter().map(|(order, own, _)| (*order, *own)).collect();
                    output.cancelled = outcome.cancelled;
                    output.invalidated = changed_since(ctx, before);
                    output
                }
                Err(error) => ToolOutput::error(format!("run `{short}`"), error),
            }
        })
    }
}

/// The confinement of commands in the implementation context: bubblewrap
/// mounts the specification root, `piton.config.pi` and `.piton/`
/// read-only. The rest of the file system does not change. This is
/// prevention, not a later check.
#[derive(Debug, Clone)]
pub struct Confinement {
    pub root: PathBuf,
    pub read_only: Vec<PathBuf>,
    /// Directories that commands see empty.
    pub hidden: Vec<PathBuf>,
    /// Directories below a read-only path that stay writable, such as the
    /// build output of a review.
    pub writable: Vec<PathBuf>,
    /// The file system outside the root and the temporary directory is
    /// read-only. Auto mode uses this for a command that its check does not
    /// know.
    pub system_read_only: bool,
}

impl Confinement {
    /// The confinement of a project. `None` when bubblewrap does not work
    /// here.
    pub fn of(protected: &crate::workflow::Protected) -> Option<Confinement> {
        if !sandbox_works() {
            return None;
        }
        let root = &protected.root;
        // A mount needs a path that exists.
        let _ = std::fs::create_dir_all(root.join(".piton"));
        let mut read_only = vec![root.join(".piton")];
        if protected.specification != *root && protected.specification.starts_with(root) && protected.specification.is_dir() {
            read_only.push(protected.specification.clone());
        }
        if protected.config().exists() {
            read_only.push(protected.config());
        }
        let hidden = protected.hidden.iter().filter(|dir| dir.is_dir()).cloned().collect();
        Some(Confinement { root: root.clone(), read_only, hidden, writable: Vec::new(), system_read_only: false })
    }

    // piton: Chat.permissions
    /// The confinement of auto mode for a command that the check does not
    /// know: only the project and the temporary directory are writable.
    /// The paths of `base` keep their protection. `None` when bubblewrap
    /// does not work here.
    pub fn auto(root: &Path, base: Option<Confinement>) -> Option<Confinement> {
        if !sandbox_works() {
            return None;
        }
        let mut confinement = base.unwrap_or_else(|| Confinement { root: root.to_path_buf(), read_only: Vec::new(), hidden: Vec::new(), writable: Vec::new(), system_read_only: false });
        confinement.system_read_only = true;
        Some(confinement)
    }

    /// The command line that runs `command` in the confinement.
    pub fn wrap(&self, command: &str, cwd: &Path) -> String {
        let mut line = if self.system_read_only {
            let root = quote(&self.root.to_string_lossy());
            format!("exec bwrap --ro-bind / / --dev /dev --proc /proc --bind /tmp /tmp --bind {root} {root}")
        } else {
            String::from("exec bwrap --dev-bind / /")
        };
        for path in &self.read_only {
            line.push_str(&format!(" --ro-bind {0} {0}", quote(&path.to_string_lossy())));
        }
        for path in &self.writable {
            line.push_str(&format!(" --bind {0} {0}", quote(&path.to_string_lossy())));
        }
        for path in &self.hidden {
            line.push_str(&format!(" --tmpfs {}", quote(&path.to_string_lossy())));
        }
        line.push_str(&format!(" --die-with-parent --chdir {} -- sh -c {}", quote(&cwd.to_string_lossy()), quote(command)));
        line
    }

    /// The read-only paths relative to the root, for the display.
    pub fn describe(&self) -> String {
        self.read_only.iter().map(|d| d.strip_prefix(&self.root).map(|p| p.display().to_string()).unwrap_or_else(|_| d.display().to_string())).collect::<Vec<_>>().join(", ")
    }
}

/// A word for `sh` in single quotes.
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// True when bubblewrap is on the path and can make a mount namespace.
pub fn sandbox_works() -> bool {
    static WORKS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *WORKS.get_or_init(|| {
        std::process::Command::new("bwrap")
            .args(["--dev-bind", "/", "/", "--", "true"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    })
}

/// The most lines of a digest that the model sees.
const DIGEST_LINES: usize = 120;

/// True for a line that reports an error in the usual tools: compilers,
/// test runners, linters and interpreters.
pub fn is_error_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("error")
        || lower.starts_with("fatal")
        || lower.starts_with("failed")
        || lower.starts_with("fail ")
        || lower.starts_with("traceback")
        || lower.starts_with("panic")
        || lower.starts_with("e   ")
        || lower.starts_with("✗")
        || lower.starts_with("×")
        || lower.contains("panicked at")
        || lower.contains(": error")
        || lower.contains("error:")
        || lower.contains("error[")
        || lower.contains("exception")
        || lower.contains("assertionerror")
        || lower.contains("... failed")
        || lower.contains("test result: failed")
        || lower.contains("command not found")
        || lower.contains("no such file or directory")
}

/// The text that the model sees for a finished command. When the text
/// holds only a part of the output, the full output is for recall. The harness
/// does not summarize with a model: it selects lines.
/// The path of bash, which reports the status of each part of a pipeline.
fn bash() -> Option<&'static str> {
    ["/bin/bash", "/usr/bin/bash"].into_iter().find(|p| Path::new(p).exists())
}

/// True when the output shows an error of a compiler.
fn shows_compiler_error(output: &str) -> bool {
    output.lines().map(str::trim_start).any(|l| l.starts_with("error[") || l.starts_with("error: could not compile") || l.starts_with("error: aborting") || l.starts_with("error: linking"))
}

fn digest(ctx: &ToolContext, outcome: &process::Outcome, tail: Option<usize>) -> (String, Option<String>) {
    let output = crate::secrets::redact(&outcome.output, &ctx.secret_values);
    let lines: Vec<&str> = output.lines().collect();
    let status = format!("[{}]", outcome.status_line());
    let omitted = if outcome.omitted > 0 { format!("[{} bytes in the middle of the output were not kept]\n", outcome.omitted) } else { String::new() };
    let full_text = || format!("{output}\n{omitted}{status}");
    if let Some(tail) = tail {
        let start = lines.len().saturating_sub(tail);
        let mut text = String::new();
        if start > 0 {
            text.push_str(&format!("[the last {} of {} lines]\n", lines.len() - start, lines.len()));
        }
        text.push_str(&lines[start..].join("\n"));
        text.push_str(&format!("\n{status}"));
        return (ctx.finish_text(&text), (start > 0).then(full_text));
    }
    let fits = output.len() + 200 <= ctx.output_limit && lines.len() <= DIGEST_LINES * 3;
    if fits || !ctx.command_digest {
        let mut text = output.clone();
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&omitted);
        text.push_str(&status);
        return (ctx.finish_text(&text), None);
    }
    let mut text = format!("[{} lines of output; shortened. Recall this result id for all of it.]\n", lines.len());
    let tail_lines = 40.min(lines.len());
    let tail_start = lines.len() - tail_lines;
    if !outcome.success() {
        // The error lines with a little context, before the end.
        let mut keep = vec![false; tail_start];
        let mut count = 0;
        for (index, line) in lines[..tail_start].iter().enumerate() {
            if is_error_line(line) && count < 12 {
                count += 1;
                for k in index.saturating_sub(1)..(index + 6).min(tail_start) {
                    keep[k] = true;
                }
            }
        }
        if keep.iter().any(|k| *k) {
            text.push_str("Error lines:\n");
            let mut last = None;
            let mut shown = 0;
            for (index, line) in lines[..tail_start].iter().enumerate() {
                if !keep[index] || shown >= DIGEST_LINES - tail_lines {
                    continue;
                }
                if last.is_some_and(|l: usize| index > l + 1) {
                    text.push_str("  …\n");
                }
                text.push_str(&format!("{:>5}| {line}\n", index + 1));
                last = Some(index);
                shown += 1;
            }
            text.push_str("End of the output:\n");
        }
    } else {
        let head = 20.min(tail_start);
        text.push_str(&lines[..head].join("\n"));
        text.push_str(&format!("\n  … [{} lines] …\n", tail_start - head));
    }
    for (index, line) in lines[tail_start..].iter().enumerate() {
        text.push_str(&format!("{:>5}| {line}\n", tail_start + index + 1));
    }
    text.push_str(&omitted);
    text.push_str(&status);
    (ctx.finish_text(&text), Some(full_text()))
}

/// The revisions of the files that the agent saw, before a command.
fn snapshot(ctx: &ToolContext) -> Vec<(std::path::PathBuf, Option<String>)> {
    let seen = ctx.seen.lock().unwrap();
    seen.iter().take(500).map(|(path, revision)| (path.clone(), revision.clone())).collect()
}

/// The files that the agent saw and that differ now. A formatter, a code
/// generator or `git checkout` can change files that the model read. The
/// earlier results of those files are then out of date.
fn changed_since(ctx: &ToolContext, before: Vec<(std::path::PathBuf, Option<String>)>) -> Vec<String> {
    let mut out = Vec::new();
    for (path, revision) in before {
        let now = std::fs::read(&path).ok().map(|bytes| piton_source::revision(&bytes));
        if now != revision {
            out.push(ctx.display(&path));
        }
    }
    out
}

fn ctx_progress(ctx: &ToolContext) -> Option<tokio::sync::mpsc::UnboundedSender<String>> {
    ctx.progress.lock().unwrap().clone()
}

pub struct Process;

impl Tool for Process {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "process".into(),
            description: "Manage the background processes that run started: `list` them, `read` the output that came since the last read, or `stop` one with its process group.".into(),
            schema: json!({"type": "object", "properties": {
                "action": {"type": "string", "enum": ["list", "read", "stop"]},
                "id": {"type": "integer", "description": "The process id that run gave. Needed for read and stop."}},
                "required": ["action"]}),
        }
    }

    fn read_only(&self) -> bool {
        // A stop changes state. A list or a read does not, but one tool has
        // one class.
        false
    }

    fn run<'a>(&'a self, ctx: &'a ToolContext, input: &'a Value, _cancel: &'a Cancel) -> BoxFuture<'a, ToolOutput> {
        Box::pin(async move {
            let id = arg_u64(input, "id").map(|id| id as usize);
            match (arg(input, "action").unwrap_or("list"), id) {
                ("list", _) => {
                    let mut text = String::new();
                    for background in ctx.processes.list() {
                        let state = match background.outcome.lock().unwrap().as_ref() {
                            Some(outcome) => outcome.status_line(),
                            None => format!("running for {:.0}s", background.started.elapsed().as_secs_f64()),
                        };
                        text.push_str(&format!("[{}] {} — {state}\n", background.id, background.command));
                    }
                    if text.is_empty() {
                        text = "No background processes.".into();
                    }
                    ToolOutput::ok("process list", text)
                }
                ("read", Some(id)) => match ctx.processes.read_new(id, 400) {
                    Some((lines, skipped, outcome)) => {
                        let mut text = String::new();
                        if skipped > 0 {
                            text.push_str(&format!("[{skipped} earlier new lines skipped]\n"));
                        }
                        text.push_str(&lines.join("\n"));
                        text.push_str(&match outcome {
                            Some(outcome) => format!("\n[ended: {}]", outcome.status_line()),
                            None => "\n[still running]".into(),
                        });
                        ToolOutput::ok(format!("process read [{id}]"), ctx.finish_text(&text))
                    }
                    None => ToolOutput::error("process read", format!("no process {id}")),
                },
                ("stop", Some(id)) => {
                    if ctx.processes.stop(id) {
                        ToolOutput::ok(format!("process stop [{id}]"), format!("Stopped process {id} and its process group."))
                    } else {
                        ToolOutput::error("process stop", format!("no running process {id}"))
                    }
                }
                (action, _) => ToolOutput::error("process", format!("`{action}` needs an `id`, or is not list, read or stop")),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digest_of_a_failed_build() {
        let root = std::env::temp_dir().join(format!("piton-chat-digest-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut ctx = ToolContext::new(&root);
        ctx.output_limit = 2000;
        let mut output = String::new();
        for i in 0..400 {
            output.push_str(&format!("   Compiling crate{i} v0.1.0\n"));
        }
        output.push_str("error[E0308]: mismatched types\n --> src/a.rs:3:5\n");
        for i in 0..100 {
            output.push_str(&format!("note {i}\n"));
        }
        let outcome = process::Outcome { command: "cargo build".into(), code: Some(101), output, omitted: 0, elapsed_ms: 10, timed_out: false, cancelled: false };
        let (text, full) = digest(&ctx, &outcome, None);
        assert!(text.contains("error[E0308]: mismatched types"), "{text}");
        assert!(text.contains("note 99"), "the end is shown");
        assert!(!text.contains("crate5 "), "the noise is not shown");
        assert!(full.unwrap().contains("crate5 "), "recall has all of it");
        let (tail, _) = digest(&ctx, &outcome, Some(3));
        assert!(tail.contains("note 97") && !tail.contains("note 96"), "{tail}");
    }
    async fn run_in(root: &Path, command: &str) -> ToolOutput {
        let ctx = ToolContext::new(root);
        Run.run(&ctx, &json!({"command": command}), &Cancel::new()).await
    }

    // piton: ExecutionReliability.checks
    #[tokio::test]
    async fn a_pipeline_does_not_hide_the_status_of_a_check() {
        let root = std::env::temp_dir().join(format!("piton-chat-pipe-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("build.sh"), "echo 'error[E0583]: file not found for module `glass`'\nexit 101\n").unwrap();
        std::fs::write(root.join("fine.sh"), "echo '   Compiling app v0.1.0'\nexit 0\n").unwrap();
        if bash().is_none() {
            return;
        }
        let masked = run_in(&root, "sh build.sh build 2>&1 | tail -5").await;
        assert!(masked.is_error, "the failure of the build counts: {}", masked.content);
        assert!(masked.content.contains("E0583") && masked.content.contains("hid the failure"), "{}", masked.content);
        assert!(!masked.content.contains(crate::checks::STATUS_MARK), "the status line is removed");
        let filtered = run_in(&root, "sh fine.sh build 2>&1 | grep error").await;
        assert!(!filtered.is_error, "a filter that finds nothing does not fail the build: {}", filtered.content);
        let hidden = run_in(&root, "sh build.sh build | head -2; sh fine.sh build | tail -1").await;
        assert!(hidden.is_error && hidden.statuses == [(0, 101), (1, 0)], "{}", hidden.content);
        let plain = run_in(&root, "sh build.sh build").await;
        assert!(plain.is_error && !plain.content.contains("hid the failure"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_successful_check_with_a_compiler_error_is_ambiguous() {
        assert!(shows_compiler_error("   Compiling x\nerror[E0583]: file not found for module `glass`\n"));
        assert!(!shows_compiler_error("warning: unused\n    Finished dev"));
    }
}

#[cfg(test)]
mod confinement_tests {
    use super::*;

    // piton: Chat.permissions
    #[test]
    fn auto_confinement_keeps_the_system_read_only() {
        let root = std::env::temp_dir().join(format!("piton-auto-confine-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let Some(confinement) = Confinement::auto(&root, None) else { return };
        let outside = std::env::current_dir().unwrap().join(format!(".piton-auto-probe-{}", std::process::id()));
        let command = format!("touch inside.txt && touch {}", quote(&outside.to_string_lossy()));
        let line = confinement.wrap(&command, &root);
        let output = std::process::Command::new("sh").arg("-c").arg(&line).output().unwrap();
        let text = String::from_utf8_lossy(&output.stderr);
        assert!(root.join("inside.txt").exists(), "the project stays writable: {text}");
        assert!(!outside.exists(), "a write outside the project fails");
        assert!(text.contains("Read-only file system"), "{text}");
        let _ = std::fs::remove_dir_all(&root);
    }
}
