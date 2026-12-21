//! The MCP server: the Piton tools over JSON-RPC on stdin and stdout.
//!
//! The server is an adapter. It has no logic of its own. Each tool call
//! goes to [`crate::tools::Tools`]. The CLI and Piton Chat also use it.
//! By default the server offers only the read-only tools. The tool that
//! changes the baseline is available only with `allow_writes`.

use std::io::{BufRead, Write};
use std::path::Path;

use serde_json::{json, Value};

use crate::tools::{definitions, Tools};

/// The protocol versions that the server supports, the latest first. The
/// server uses no feature that one of them does not have.
const PROTOCOLS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

pub struct Server {
    tools: Tools,
    allow_writes: bool,
    version: String,
}

impl Server {
    /// A server for the project at `root`. `version` is the version of the
    /// program that serves, which the server gives in `initialize`.
    pub fn new(root: &Path, allow_writes: bool, version: &str) -> Server {
        Server { tools: Tools::new(root), allow_writes, version: version.to_string() }
    }

    fn offered(&self) -> Vec<crate::tools::ToolDef> {
        definitions().into_iter().filter(|tool| tool.read_only || self.allow_writes).collect()
    }

    /// The answer to one message. `None` for a notification.
    pub fn handle(&self, message: &Value) -> Option<Value> {
        let id = message.get("id").cloned();
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        let id = id?;
        let result = match method {
            "initialize" => {
                // The server gives the version that the client asks for when it
                // supports it. Else it gives its latest version, and the client
                // decides if it can continue.
                let requested = params.get("protocolVersion").and_then(Value::as_str);
                let protocol = PROTOCOLS
                    .into_iter()
                    .find(|supported| Some(*supported) == requested)
                    .unwrap_or(PROTOCOLS[0]);
                Ok(json!({
                    "protocolVersion": protocol,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "piton", "version": self.version},
                    "instructions": "Piton specification tools. Search and read declarations with their resolved properties and provenance, follow relationships, compare revisions, see implementation associations and outstanding work. Each call reads the files as they are at the call."
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => {
                let tools: Vec<Value> = self
                    .offered()
                    .iter()
                    .map(|tool| {
                        json!({
                            "name": tool.name,
                            "description": tool.description,
                            "inputSchema": tool.schema,
                            "annotations": {"readOnlyHint": tool.read_only, "destructiveHint": false, "idempotentHint": tool.read_only}
                        })
                    })
                    .collect();
                Ok(json!({"tools": tools}))
            }
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let arguments = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
                if !self.offered().iter().any(|tool| tool.name == name) {
                    Err((-32602, format!("unknown tool `{name}`")))
                } else {
                    let (text, error) = match self.tools.call(name, &arguments) {
                        Ok(text) => (text, false),
                        Err(text) => (text, true),
                    };
                    Ok(json!({"content": [{"type": "text", "text": text}], "isError": error}))
                }
            }
            "resources/list" => Ok(json!({"resources": []})),
            "prompts/list" => Ok(json!({"prompts": []})),
            other => Err((-32601, format!("method `{other}` is not supported"))),
        };
        Some(match result {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
        })
    }

    /// Serves messages, one JSON object for each line, until stdin closes.
    pub fn serve(&self, input: impl BufRead, mut output: impl Write) -> std::io::Result<()> {
        for line in input.lines() {
            let line = line?;
            if line.trim().is_empty() {
                continue;
            }
            let answer = match serde_json::from_str::<Value>(&line) {
                Ok(Value::Array(batch)) => {
                    let answers: Vec<Value> = batch.iter().filter_map(|m| self.handle(m)).collect();
                    if answers.is_empty() {
                        None
                    } else {
                        Some(Value::Array(answers))
                    }
                }
                Ok(message) => self.handle(&message),
                Err(error) => Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": error.to_string()}})),
            };
            if let Some(answer) = answer {
                writeln!(output, "{answer}")?;
                output.flush()?;
            }
        }
        Ok(())
    }
}
