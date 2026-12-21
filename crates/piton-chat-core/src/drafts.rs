//! The drafts of refused file writes.
//!
//! piton: ExecutionReliability.drafts
//!
//! A model can send the whole content of a file to a tool that does not
//! exist, or to edit in a wrong shape. The harness keeps that content, so
//! that the model can apply it with one explicit edit and does not write it
//! again. The harness never applies a draft itself.

use serde::{Deserialize, Serialize};
use serde_json::Value;

// piton: ChatLimits.drafts
/// The most drafts of a session.
const MOST: usize = crate::limits::DRAFTS_COUNT;
/// The most bytes of one draft.
const LARGEST: usize = crate::limits::DRAFTS_MEGABYTES << 20;
/// A draft must look like a file: this many bytes or lines at least.
const SMALLEST: usize = 120;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Draft {
    pub id: String,
    pub path: String,
    pub content: String,
    /// The name of the refused tool.
    pub tool: String,
    pub at: String,
}

impl Draft {
    pub fn lines(&self) -> usize {
        self.content.lines().count()
    }

    pub fn describe(&self) -> String {
        format!("{} for {} ({} lines, from a refused `{}` call)", self.id, self.path, self.lines(), self.tool)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Drafts {
    pub drafts: Vec<Draft>,
    pub next: usize,
}

/// The keys under which a model gives the path and the content of a file.
const PATH_KEYS: &[&str] = &["path", "file_path", "filepath", "file", "filename", "target", "target_file"];
const CONTENT_KEYS: &[&str] = &["content", "contents", "file_text", "text", "code", "source", "data", "body"];

/// The path and the content of a file in a refused call, when it carries
/// them: at the top level, or as the only change of an edit.
pub fn recognize(input: &Value) -> Option<(String, String)> {
    let pick = |object: &Value| -> Option<(String, String)> {
        let path = PATH_KEYS.iter().find_map(|k| object.get(*k).and_then(Value::as_str))?;
        let content = CONTENT_KEYS.iter().find_map(|k| object.get(*k).and_then(Value::as_str))?;
        (!path.trim().is_empty() && content.len() >= SMALLEST && content.len() <= LARGEST).then(|| (path.trim().to_string(), content.to_string()))
    };
    if let Some(found) = pick(input) {
        return Some(found);
    }
    // An edit whose change is a write without its operation, or with
    // another key for the content.
    let changes = input.get("changes").and_then(Value::as_array)?;
    if changes.len() != 1 {
        return None;
    }
    pick(&changes[0])
}

impl Drafts {
    /// Keeps the content of a refused call. The same path and content keep
    /// the draft that exists.
    pub fn keep(&mut self, tool: &str, path: &str, content: &str) -> Draft {
        if let Some(found) = self.drafts.iter().find(|d| d.path == path && d.content == content) {
            return found.clone();
        }
        self.next += 1;
        let draft = Draft { id: format!("d{}", self.next), path: path.to_string(), content: content.to_string(), tool: tool.to_string(), at: crate::session::now() };
        self.drafts.push(draft.clone());
        if self.drafts.len() > MOST {
            self.drafts.remove(0);
        }
        draft
    }

    pub fn get(&self, id: &str) -> Option<&Draft> {
        self.drafts.iter().find(|d| d.id == id.trim())
    }

    /// Removes the drafts that an edit applied.
    pub fn applied(&mut self, ids: &[String]) {
        self.drafts.retain(|d| !ids.contains(&d.id));
    }

    // piton: ExecutionReliability.drafts
    /// Puts the content of each named draft into the writes of an edit.
    /// Returns the new input and the ids, or why it cannot. An input that
    /// names no draft gives `Ok(None)`.
    pub fn expand(&self, input: &Value) -> Result<Option<(Value, Vec<String>)>, String> {
        let Some(changes) = input.get("changes").and_then(Value::as_array) else { return Ok(None) };
        if !changes.iter().any(|c| c.get("draft").is_some()) {
            return Ok(None);
        }
        let mut out = input.clone();
        let mut ids = Vec::new();
        for change in out["changes"].as_array_mut().into_iter().flatten() {
            let Some(id) = change.get("draft").and_then(Value::as_str).map(str::to_string) else { continue };
            if change.get("op").and_then(Value::as_str).is_some_and(|op| op != "write") {
                return Err(format!("draft {id} goes with the operation write"));
            }
            if change.get("content").is_some() {
                return Err(format!("give `content` or `draft`, not both (draft {id})"));
            }
            let Some(draft) = self.get(&id) else {
                let known: Vec<String> = self.drafts.iter().map(Draft::describe).collect();
                return Err(format!("there is no draft {id}; the drafts are: {}", if known.is_empty() { "none".into() } else { known.join("; ") }));
            };
            change["op"] = Value::String("write".into());
            if change.get("path").and_then(Value::as_str).is_none_or(|p| p.trim().is_empty()) {
                change["path"] = Value::String(draft.path.clone());
            }
            change["content"] = Value::String(draft.content.clone());
            change.as_object_mut().map(|o| o.remove("draft"));
            ids.push(id);
        }
        Ok(Some((out, ids)))
    }

    /// The refusal that names the correct call and the draft.
    pub fn correction(tool: &str, draft: &Draft) -> String {
        format!(
            "There is no `{tool}` call in this form: files are created and rewritten with edit, operation write. The {} lines that you sent for {} are kept as draft {}. To create the file from it without writing it again, call edit with {{\"changes\": [{{\"op\": \"write\", \"path\": \"{}\", \"draft\": \"{}\"}}]}}. The edit takes its usual checks. Do not write the file again with run.",
            draft.lines(),
            draft.path,
            draft.id,
            draft.path,
            draft.id
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn source(lines: usize) -> String {
        (0..lines).map(|i| format!("pub fn f{i}() {{}}\n")).collect()
    }

    #[test]
    fn a_refused_write_is_recognized_and_expanded() {
        let text = source(30);
        assert_eq!(recognize(&json!({"file_path": "src/glass.rs", "content": text})), Some(("src/glass.rs".into(), text.clone())));
        assert_eq!(recognize(&json!({"changes": [{"path": "src/a.rs", "contents": text}]})), Some(("src/a.rs".into(), text.clone())));
        assert_eq!(recognize(&json!({"path": "a", "content": "x"})), None, "a short text is no file");
        let mut drafts = Drafts::default();
        let draft = drafts.keep("write", "src/glass.rs", &text);
        assert_eq!(draft.id, "d1");
        assert_eq!(drafts.keep("write", "src/glass.rs", &text).id, "d1", "the same draft is kept once");
        let (input, ids) = drafts.expand(&json!({"changes": [{"op": "write", "path": "src/glass.rs", "draft": "d1"}]})).unwrap().unwrap();
        assert_eq!(ids, ["d1"]);
        assert_eq!(input["changes"][0]["content"], json!(text));
        assert!(input["changes"][0].get("draft").is_none());
        assert!(drafts.expand(&json!({"changes": [{"op": "write", "path": "x", "draft": "d9"}]})).unwrap_err().contains("no draft d9"));
        assert!(drafts.expand(&json!({"changes": [{"op": "replace", "path": "x", "draft": "d1"}]})).is_err());
        assert_eq!(drafts.expand(&json!({"changes": [{"op": "write", "path": "x", "content": "y"}]})).unwrap(), None);
        drafts.applied(&ids);
        assert!(drafts.drafts.is_empty());
    }

    #[test]
    fn drafts_stay_bounded() {
        let mut drafts = Drafts::default();
        for i in 0..12 {
            drafts.keep("write", &format!("src/f{i}.rs"), &source(20));
        }
        assert_eq!(drafts.drafts.len(), MOST);
        assert_eq!(drafts.drafts[0].id, "d5");
    }
}
