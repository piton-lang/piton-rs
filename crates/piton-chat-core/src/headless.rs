//! A run without the terminal interface: `piton chat -p "prompt"`. The
//! answer streams to stdout. Tool activity, questions and usage go to
//! stderr. A question gets the fixed answer of `--approve`, because no
//! person is there to answer it.

use std::io::Write;

use crate::agent::{Agent, AgentEvent, Approver, TurnEnd};
use crate::permissions::{Action, Answer};

// piton: Chat.permissions
/// The approver of a run without a person: a fixed answer. It keeps each
/// refused action for the list at the end of the run.
struct Unattended {
    answer: Answer,
    refused: std::sync::Mutex<Vec<String>>,
}

impl Approver for Unattended {
    fn ask<'a>(&'a self, action: &'a Action, reason: Option<&'a str>) -> crate::provider::BoxFuture<'a, Answer> {
        if self.answer == Answer::Deny {
            let why = reason.map(|r| format!(" ({r})")).unwrap_or_default();
            self.refused.lock().unwrap().push(format!("{}{why}", action.describe()));
        }
        Box::pin(async move { self.answer })
    }
}
use piton_source::process::Cancel;

pub struct Options {
    /// Permit the actions that would ask. Else they are refused.
    pub approve: bool,
    /// Print each event as one JSON line, not text.
    pub json: bool,
    /// The user ended the work: only the final accounting runs.
    pub report: bool,
}

pub async fn run(agent: &mut Agent, prompt: &str, options: &Options) -> i32 {
    // A denial must not tell the model to ask a person who is not there.
    agent.approval.interactive = options.approve;
    // piton: ImplementationLifecycle.completionBoundary
    if options.report {
        agent.end_work();
    }
    let cancel = Cancel::new();
    {
        let cancel = cancel.clone();
        tokio::spawn(async move {
            if tokio::signal::ctrl_c().await.is_ok() {
                cancel.cancel();
            }
        });
    }
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    let json = options.json;
    let printer = tokio::spawn(async move {
        let mut stdout = std::io::stdout();
        let mut stderr = std::io::stderr();
        let mut in_text = false;
        // The text of the implementation context is not the answer to the
        // user. It goes to stderr.
        let mut implementing = false;
        while let Some(event) = receiver.recv().await {
            if json {
                let _ = writeln!(stdout, "{}", event_json(&event));
                continue;
            }
            match event {
                AgentEvent::Text(text) if implementing => {
                    for line in text.lines() {
                        let _ = writeln!(stderr, "  │ {line}");
                    }
                }
                AgentEvent::Text(text) => {
                    let _ = write!(stdout, "{text}");
                    let _ = stdout.flush();
                    in_text = !text.ends_with('\n');
                }
                AgentEvent::ToolRunning { name, .. } => {
                    if in_text {
                        let _ = writeln!(stdout);
                        in_text = false;
                    }
                    let _ = writeln!(stderr, "• {name} …");
                }
                AgentEvent::ToolDone { output, .. } => {
                    let mark = if output.is_error { "✗" } else { "✓" };
                    let _ = writeln!(stderr, "  {mark} {}", output.summary);
                }
                AgentEvent::Retry { attempt, wait_ms, reason } => {
                    let _ = writeln!(stderr, "  retry {attempt} in {:.1}s: {reason}", wait_ms as f64 / 1000.0);
                }
                AgentEvent::Compacted(report) => {
                    let _ = writeln!(stderr, "  compacted the context: ~{} → ~{} tokens", report.before_tokens, report.after_tokens);
                }
                AgentEvent::Renewed(report) => {
                    let _ = writeln!(stderr, "  {}", report.describe().replace('\n', "\n  "));
                }
                AgentEvent::Notice(text) => {
                    let _ = writeln!(stderr, "{text}");
                }
                AgentEvent::Phase(phase) => {
                    implementing = phase != crate::workflow::Context::Specification.label();
                    let _ = writeln!(stderr, "◆ {phase}");
                }
                AgentEvent::Workflow(text) => {
                    let _ = writeln!(stderr, "◇ {text}");
                }
                AgentEvent::Status(text) => {
                    let _ = writeln!(stderr, "status: {text}");
                }
                _ => {}
            }
        }
        if in_text {
            let _ = writeln!(stdout);
        }
    });
    let approver = Unattended { answer: if options.approve { Answer::Once } else { Answer::Deny }, refused: Default::default() };
    let end = agent.run(prompt, &cancel, &sender, &approver).await;
    // piton: ExecutionReliability.processes
    // The session ends with the run. Its processes end too.
    agent.ctx.processes.stop_all();
    drop(sender);
    let _ = printer.await;
    let refused = approver.refused.into_inner().unwrap_or_default();
    if !refused.is_empty() {
        if options.json {
            println!("{}", serde_json::json!({"type": "refused", "actions": refused}));
        } else {
            eprintln!("Refused, because they need the approval of a person ({}):", refused.len());
            for action in &refused {
                eprintln!("  - {action}");
            }
        }
    }
    let totals = agent.ledger.totals();
    if !options.json {
        eprintln!("[{} · {}]", agent.model_name, totals.report().replace('\n', " · "));
        if let Some(web) = agent.ctx.web.usage().text() {
            eprintln!("[{web}]");
        }
    }
    match end {
        TurnEnd::Done => 0,
        TurnEnd::Cancelled => {
            eprintln!("cancelled");
            130
        }
        TurnEnd::Limit(why) => {
            eprintln!("stopped: {why}");
            2
        }
        TurnEnd::Refused => {
            eprintln!("the model declined the request");
            3
        }
        TurnEnd::Failed { error, .. } => {
            eprintln!("error: {error}");
            1
        }
    }
}

pub(crate) fn event_json(event: &AgentEvent) -> serde_json::Value {
    use serde_json::json;
    match event {
        AgentEvent::Text(text) => json!({"type": "text", "text": text}),
        AgentEvent::Thinking(text) => json!({"type": "thinking", "text": text}),
        AgentEvent::ToolStreaming { id, name } => json!({"type": "tool_streaming", "id": id, "name": name}),
        AgentEvent::ToolInputBytes { id, bytes } => json!({"type": "tool_input", "id": id, "bytes": bytes}),
        AgentEvent::ToolRunning { id, name, input } => json!({"type": "tool_running", "id": id, "name": name, "input": input}),
        AgentEvent::CommandLine(line) => json!({"type": "command_output", "line": line}),
        AgentEvent::ToolDone { id, name, output } => json!({
            "type": "tool_done", "id": id, "name": name, "summary": output.summary, "is_error": output.is_error,
            "changes": output.changes.iter().map(|c| json!({"path": c.path, "action": c.action, "added": c.added, "removed": c.removed})).collect::<Vec<_>>()
        }),
        AgentEvent::Retry { attempt, wait_ms, reason } => json!({"type": "retry", "attempt": attempt, "wait_ms": wait_ms, "reason": reason}),
        AgentEvent::Usage(record) => json!({"type": "usage", "record": record}),
        AgentEvent::Compacted(report) => json!({"type": "compacted", "report": report}),
        AgentEvent::Renewed(report) => json!({"type": "renewed", "report": report}),
        AgentEvent::Notice(text) => json!({"type": "notice", "text": text}),
        AgentEvent::Phase(phase) => json!({"type": "phase", "phase": phase}),
        AgentEvent::Workflow(text) => json!({"type": "workflow", "text": text}),
        AgentEvent::Status(text) => json!({"type": "status", "text": text}),
        AgentEvent::Handoff(scope) => json!({"type": "handoff", "scope": scope}),
        AgentEvent::HandoffDone(result) => json!({"type": "handoff_done", "result": result}),
        AgentEvent::Steered(messages) => json!({"type": "steered", "messages": messages}),
        AgentEvent::Formatted(files) => json!({"type": "formatted", "files": files.iter().map(|f| &f.path).collect::<Vec<_>>()}),
        AgentEvent::Context => json!({"type": "context"}),
    }
}
